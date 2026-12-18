import { useEffect, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  ArrowRight,
  Camera,
  Check,
  Eye,
  LoaderCircle,
  Pencil,
  RefreshCw,
  Save,
  ScanSearch,
  Send,
  Square,
  Sparkles,
  Star,
  Trash2,
  TriangleAlert,
  Upload,
} from "lucide-react";

import {
  Badge,
  Button,
  Card,
  Field,
  Input,
  Notice,
  Progress,
  SectionHeading,
  Select,
  Textarea,
} from "../components/ui";
import { cx } from "../lib/cx";
import { navigate } from "../lib/router";

interface Project {
  id: string;
  path: string;
  display_name: string;
}

interface FileEntry {
  path: string;
  language: string | null;
  size_bytes: number;
  excerpt: string | null;
  rank: number;
  included: boolean;
  blocked: boolean;
  reason: string | null;
}

interface Snapshot {
  id: string;
  project_id: string;
  hash: string;
  created_at: string;
  stack: string[];
  run_hints: string[];
  commits_json: string;
  files: FileEntry[];
}

interface LlmProfile {
  id: string;
  name: string;
  provider_kind: string;
  model: string;
}

interface Draft {
  id: string;
  generation_id: string;
  post: { hook: string; body: string; hashtags: string[]; warnings: string[] };
  status: string;
  updated_at: string;
}

interface MediaAsset {
  id: string;
  snapshot_id: string;
  draft_id: string | null;
  kind: "Screenshot" | "Upload";
  stored_path: string;
  sha256: string;
  width: number;
  height: number;
  bytes: number;
  alt_text: string;
  is_cover: boolean;
  order_index: number;
  approved: boolean;
}

interface LinkedInAccount {
  id: string;
  display_name: string;
  author_urn: string;
  token_alias: string;
  scopes: string[];
  status: string;
}

interface PublishJob {
  id: string;
  draft_id: string;
  mode: string;
  status: string;
  receipt: { id: string; url: string | null } | null;
  error: string | null;
  created_at: string;
}

type UsageMode = "guiado" | "livre";

const STEPS = ["Indexação", "Imagens", "Rascunho", "Publicação"];

export function Post({ projectId }: { projectId: string }) {
  const [project, setProject] = useState<Project | null>(null);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [media, setMedia] = useState<MediaAsset[]>([]);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [checklist, setChecklist] = useState<string[]>([]);

  const [profiles, setProfiles] = useState<LlmProfile[]>([]);
  const [profileId, setProfileId] = useState("");
  const [agentProfileId, setAgentProfileId] = useState(""); // provedor que conduz a captura com IA
  const [hook, setHook] = useState("");
  const [body, setBody] = useState("");
  const [hashtags, setHashtags] = useState("");

  const [runCommand, setRunCommand] = useState("");
  const [autoCommand, setAutoCommand] = useState(""); // comando detetado pela app (piloto automático)
  const [routes, setRoutes] = useState<string[]>([]); // páginas detetadas no projeto
  const [captureUrl, setCaptureUrl] = useState("http://localhost:5173");
  const [viewport, setViewport] = useState("desktop");

  const [accounts, setAccounts] = useState<LinkedInAccount[]>([]);
  const [accountId, setAccountId] = useState("");
  const [publishMode, setPublishMode] = useState("api");
  const [visibility, setVisibility] = useState("PUBLIC");
  const [consent, setConsent] = useState(false);
  const [preview, setPreview] = useState("");
  const [manualUrl, setManualUrl] = useState("");
  const [jobs, setJobs] = useState<PublishJob[]>([]);

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Progresso do agente de captura: passos decididos pela IA, em tempo real.
  interface AgentStepInfo {
    attempt: number;
    total: number;
    command: string;
    kind: string;
    why: string;
    status: "running" | "ok" | "failed";
    detail?: string;
  }
  const [agentSteps, setAgentSteps] = useState<AgentStepInfo[]>([]);
  const [agentPhase, setAgentPhase] = useState("");
  const [agentElapsed, setAgentElapsed] = useState(0);

  const [mode, setMode] = useState<UsageMode>(() =>
    localStorage.getItem("ui.mode") === "livre" ? "livre" : "guiado",
  );
  const [step, setStep] = useState(0);

  function switchMode(next: UsageMode) {
    setMode(next);
    localStorage.setItem("ui.mode", next);
  }

  async function run<T>(action: () => Promise<T>): Promise<T | null> {
    setBusy(true);
    setError(null);
    try {
      return await action();
    } catch (e) {
      setError(String(e));
      return null;
    } finally {
      setBusy(false);
    }
  }

  function showDraft(next: Draft | null) {
    setDraft(next);
    setHook(next?.post.hook ?? "");
    setBody(next?.post.body ?? "");
    setHashtags(next?.post.hashtags.join(", ") ?? "");
    setPreview("");
  }

  async function loadSnapshot(s: Snapshot) {
    setSnapshot(s);
    const detected = s.run_hints.find((hint) => !hint.startsWith("tag:")) ?? "";
    setRunCommand(detected);
    setAutoCommand(detected);
    const [found, latest] = await Promise.all([
      invoke<MediaAsset[]>("list_media", { snapshotId: s.id }),
      invoke<Draft | null>("latest_draft", { snapshotId: s.id }),
    ]);
    setMedia(found);
    showDraft(latest);
  }

  useEffect(() => {
    (async () => {
      try {
        const [plist, profs, accs, jobsList] = await Promise.all([
          invoke<Project[]>("list_projects"),
          invoke<LlmProfile[]>("list_llm_profiles"),
          invoke<LinkedInAccount[]>("list_accounts"),
          invoke<PublishJob[]>("list_publish_jobs"),
        ]);
        setProject(plist.find((p) => p.id === projectId) ?? null);
        invoke<string[]>("detect_routes", { projectId }).then(setRoutes).catch(() => setRoutes([]));
        setProfiles(profs);
        if (profs.length > 0) {
          setProfileId(profs[0].id);
          setAgentProfileId((prev) => prev || profs[0].id);
        }
        setAccounts(accs);
        if (accs.length > 0) setAccountId(accs[0].id);
        setJobs(jobsList);
        const snaps = await invoke<Snapshot[]>("list_snapshots", { projectId });
        if (snaps.length > 0) await loadSnapshot(snaps[0]);
      } catch (e) {
        setError(String(e));
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectId]);

  useEffect(() => {
    if (!draft) {
      setChecklist([]);
      return;
    }
    invoke<string[]>("check_draft", { draftId: draft.id })
      .then(setChecklist)
      .catch(() => setChecklist([]));
  }, [draft?.id, media]);

  // Progresso em tempo real do agente de captura (eventos do Rust).
  useEffect(() => {
    let alive = true;
    const unsubs: Array<() => void> = [];
    type StepEvent = AgentStepInfo & { total?: number };
    void (async () => {
      const stepEvent = await listen<StepEvent>("agent:step", (e) => {
        if (!alive) return;
        setAgentSteps((prev) => {
          const idx = prev.findIndex((s) => s.attempt === e.payload.attempt);
          const next = [...prev];
          const info: AgentStepInfo = {
            attempt: e.payload.attempt,
            total: e.payload.total ?? 8,
            command: e.payload.command,
            kind: e.payload.kind,
            why: e.payload.why,
            status: e.payload.status,
            detail: e.payload.detail,
          };
          if (idx >= 0 && e.payload.status !== "running") next[idx] = info;
          else next.push(info);
          return next;
        });
      });
      const capturing = await listen<{ url: string; pages: number }>("agent:capturing", (e) => {
        if (alive) setAgentPhase(`A tirar prints de ${e.payload.pages} página(s) em ${e.payload.url}…`);
      });
      const done = await listen<{ images: number }>("agent:done", () => {
        if (alive) setAgentPhase("Concluído");
      });
      const failed = await listen<{ message: string }>("agent:failed", (e) => {
        if (alive) setAgentPhase(e.payload.message);
      });
      if (!alive) {
        [stepEvent, capturing, done, failed].forEach((fn) => fn());
        return;
      }
      unsubs.push(stepEvent, capturing, done, failed);
    })();
    return () => {
      alive = false;
      unsubs.forEach((fn) => fn());
    };
  }, []);

  // Cronómetro do agente: corre enquanto houver trabalho a decorrer.
  useEffect(() => {
    if (!busy || agentPhase === "" || agentPhase === "Concluído") return;
    const id = setInterval(() => setAgentElapsed((s) => s + 1), 1000);
    return () => clearInterval(id);
  }, [busy, agentPhase]);

  // Gates por passo: só avançam com o requisito cumprido.
  const stepDone = [
    snapshot !== null,
    media.some((m) => m.approved),
    draft?.status === "Aprovado",
    false, // publicação é a ação final, não tem "seguinte"
  ];
  const firstOpen = stepDone.findIndex((done) => !done);
  const unlocked = mode === "livre" ? 3 : firstOpen === -1 ? 3 : firstOpen;

  useEffect(() => {
    if (step > unlocked) setStep(unlocked);
  }, [unlocked, step]);

  async function indexProject() {
    const result = await run(() => invoke<Snapshot>("index_project", { projectId }));
    if (result) await loadSnapshot(result);
  }

  async function toggle(filePath: string, included: boolean) {
    if (!snapshot) return;
    const updated = await run(() =>
      invoke<Snapshot>("set_file_inclusion", {
        snapshotId: snapshot.id,
        path: filePath,
        included,
      }),
    );
    if (updated) setSnapshot(updated);
  }

  async function capture(viewports: string[], url: string, commandStr: string, pages: string[]) {
    if (!snapshot || !commandStr.trim()) return;
    const command = commandStr.split(/\s+/).filter((part) => part.length > 0);
    const created = await run(() =>
      invoke<MediaAsset[]>("capture_screenshots", {
        snapshotId: snapshot.id,
        runCommand: command,
        url, // "" => o backend deteta a porta de dev automaticamente
        pages,
        viewports,
        timeoutSecs: 60,
      }),
    );
    if (created) setMedia((prev) => [...prev, ...created]);
  }

  // Piloto automático completo: a LLM analisa o projeto, corre o que for preciso
  // (instalar deps, comando de arranque), deteta a porta, tira os prints e guarda-os.
  async function captureWithAgent() {
    if (!snapshot) return;
    const provider = agentProfileId || profileId;
    if (!provider) return;
    setAgentSteps([]);
    setAgentPhase("A analisar o projeto…");
    setAgentElapsed(0);
    const created = await run(() =>
      invoke<MediaAsset[]>("capture_with_agent", {
        snapshotId: snapshot.id,
        profileId: provider,
      }),
    );
    if (created) setMedia((prev) => [...prev, ...created]);
  }

  async function importFiles() {
    if (!snapshot) return;
    const selected = await open({
      multiple: true,
      filters: [{ name: "Imagens", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    const created = await run(() =>
      invoke<MediaAsset[]>("import_media", { snapshotId: snapshot.id, paths }),
    );
    if (created) setMedia((prev) => [...prev, ...created]);
  }

  async function editMedia(
    asset: MediaAsset,
    changes: { altText?: string; approved?: boolean; isCover?: boolean },
  ) {
    const next = await run(() =>
      invoke<MediaAsset[]>("update_media", {
        mediaId: asset.id,
        altText: changes.altText ?? asset.alt_text,
        approved: changes.approved ?? asset.approved,
        isCover: changes.isCover ?? asset.is_cover,
        orderIndex: asset.order_index,
      }),
    );
    if (next) setMedia(next);
  }

  async function removeMedia(id: string) {
    const next = await run(() => invoke<MediaAsset[]>("delete_media", { mediaId: id }));
    if (next) setMedia(next);
  }

  async function generate() {
    if (!snapshot || !profileId) return;
    const result = await run(() =>
      invoke<Draft>("generate_draft", {
        snapshotId: snapshot.id,
        profileId,
        voice: "técnico, direto, sem hype",
        language: "pt-pt",
      }),
    );
    if (result) showDraft(result);
  }

  async function saveDraft() {
    if (!draft) return;
    const tags = hashtags
      .split(",")
      .map((tag) => tag.trim())
      .filter((tag) => tag.length > 0);
    const updated = await run(() =>
      invoke<Draft>("update_draft_text", { draftId: draft.id, hook, body, hashtags: tags }),
    );
    if (updated) showDraft(updated);
  }

  async function approveDraft() {
    if (!draft) return;
    const updated = await run(() => invoke<Draft>("approve_draft", { draftId: draft.id }));
    if (updated) showDraft(updated);
  }

  async function reopenDraft() {
    if (!draft) return;
    const updated = await run(() => invoke<Draft>("reopen_draft", { draftId: draft.id }));
    if (updated) showDraft(updated);
  }

  async function showPreview() {
    if (!draft) return;
    const text = await run(() => invoke<string>("dry_run", { draftId: draft.id }));
    if (text) setPreview(text);
  }

  async function publishNow() {
    if (!draft || !accountId) return;
    const job = await run(() =>
      invoke<PublishJob>("publish_draft", {
        draftId: draft.id,
        accountId,
        mode: publishMode,
        visibility,
        browserConsent: consent,
      }),
    );
    if (!job) return;
    if (job.mode === "browser" && job.status === "pending") {
      await openUrl("https://www.linkedin.com/feed/");
      setError("Modo manual: publica o texto no LinkedIn e regista o link abaixo.");
    } else if (job.mode === "dry_run" && job.status === "pending") {
      setError("Dry-run concluído: nada foi publicado.");
    }
    const next = await invoke<PublishJob[]>("list_publish_jobs");
    setJobs(next);
  }

  async function markManual() {
    const pending = jobs.find((job) => job.mode === "browser" && job.status === "pending");
    if (!pending || !manualUrl.trim()) return;
    const updated = await run(() =>
      invoke<PublishJob>("mark_manual_published", { jobId: pending.id, url: manualUrl }),
    );
    if (updated) {
      setManualUrl("");
      setJobs(await invoke<PublishJob[]>("list_publish_jobs"));
    }
  }

  if (!project) {
    return (
      <Card>
        <h2 className="display text-[26px]">Projeto não encontrado</h2>
        <p className="text-muted">
          O projeto <code>{projectId}</code> já não existe.
        </p>
        <Button variant="outline" onClick={() => navigate("#/")} icon={<ArrowLeft aria-hidden />}>
          Voltar aos projetos
        </Button>
      </Card>
    );
  }

  const approvedCount = media.filter((m) => m.approved).length;
  const manualPending = jobs.some((job) => job.mode === "browser" && job.status === "pending");

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          <a
            href="#/"
            onClick={(e) => {
              e.preventDefault();
              navigate("#/");
            }}
            className="inline-flex items-center gap-1 text-[14px] font-semibold text-ketchup-ink hover:underline"
          >
            <ArrowLeft className="size-4" aria-hidden /> Projetos
          </a>
          <h1 className="display mt-1 text-[clamp(28px,5vw,46px)]">{project.display_name}</h1>
          <p className="text-[14px] text-muted">
            {snapshot
              ? `Snapshot ${snapshot.hash.slice(0, 12)}… · ${snapshot.files.length} ficheiros · ${approvedCount} imagem(ns) aprovada(s)`
              : "Sem snapshot — indexa o projeto para começar."}
          </p>
        </div>
        <div
          className="inline-flex shrink-0 overflow-hidden rounded-[var(--radius-sm)] border-2 border-ink"
          role="group"
          aria-label="Modo de utilização"
        >
          <button
            type="button"
            className={cx(
              "px-4 py-2 text-[14px] font-bold transition-colors",
              mode === "guiado" ? "bg-ink text-cream" : "bg-white text-muted hov:bg-bun",
            )}
            onClick={() => switchMode("guiado")}
            title="Passos sequenciais: cada gate bloqueia o avanço"
          >
            Guiado
          </button>
          <button
            type="button"
            className={cx(
              "px-4 py-2 text-[14px] font-bold transition-colors",
              mode === "livre" ? "bg-ink text-cream" : "bg-white text-muted hov:bg-bun",
            )}
            onClick={() => switchMode("livre")}
            title="Navega livremente; os gates continuam ativos no backend"
          >
            Livre
          </button>
        </div>
      </div>

      {error && <Notice tone="error">{error}</Notice>}
      {busy && <p className="text-[14px] text-muted">A trabalhar…</p>}

      <div className="flex flex-wrap gap-2" role="tablist" aria-label="Etapas do post">
        {STEPS.map((label, i) => (
          <button
            key={label}
            type="button"
            role="tab"
            aria-selected={step === i}
            disabled={i > unlocked}
            onClick={() => setStep(i)}
            className={cx(
              "inline-flex items-center gap-2 rounded-[var(--radius-sm)] border-2 px-3.5 py-2.5 text-[14px] font-semibold transition-all",
              step === i
                ? "border-ink text-ink shadow-[var(--shadow-hard-sm)]"
                : "border-[var(--color-line)] text-muted",
              i > unlocked && "cursor-not-allowed opacity-45",
            )}
          >
            <span
              className={cx(
                "flex size-6 items-center justify-center rounded-full text-[13px] font-extrabold",
                stepDone[i]
                  ? "bg-pickle text-white"
                  : step === i
                    ? "bg-ketchup text-white"
                    : "bg-bun text-muted",
              )}
            >
              {stepDone[i] ? <Check className="size-3.5" aria-hidden /> : i + 1}
            </span>
            {label}
          </button>
        ))}
      </div>

      {step === 0 && (
        <Card>
          <SectionHeading kicker="Passo 1" title="Indexação do projeto" className="mb-4" />
          {!snapshot ? (
            <div className="flex flex-col gap-4">
              <p className="text-muted">
                A app varre a pasta, deteta a stack, sugere comandos de arranque e bloqueia
                ficheiros com segredos (gate G1: só confirmas tu o que entra no post).
              </p>
              <div>
                <Button onClick={indexProject} disabled={busy} loading={busy} icon={<ScanSearch aria-hidden />}>
                  Indexar projeto
                </Button>
              </div>
            </div>
          ) : (
            <div className="flex flex-col gap-4">
              <p className="text-[14px]">
                Hash <code>{snapshot.hash.slice(0, 16)}…</code> ·{" "}
                <strong>Stack:</strong> {snapshot.stack.join(", ") || "não detetada"} ·{" "}
                <strong>Comandos:</strong> {snapshot.run_hints.join(" · ") || "nenhum"}
              </p>
              <div className="overflow-x-auto rounded-[var(--radius-sm)] ring-1 ring-[var(--color-line)]">
                <table className="w-full border-collapse text-[13px]">
                  <thead>
                    <tr className="border-b-2 border-[var(--color-line)] bg-bun text-left">
                      <th className="px-2.5 py-2 font-semibold">Incluir</th>
                      <th className="px-2.5 py-2 font-semibold">Ficheiro</th>
                      <th className="px-2.5 py-2 font-semibold">Rank</th>
                      <th className="px-2.5 py-2 font-semibold">Bytes</th>
                      <th className="px-2.5 py-2 font-semibold">Aviso</th>
                    </tr>
                  </thead>
                  <tbody>
                    {snapshot.files.map((f) => (
                      <tr key={f.path} className="border-b border-[var(--color-line)] last:border-0">
                        <td className="px-2.5 py-1.5">
                          <input
                            type="checkbox"
                            className="size-4 accent-[var(--color-ketchup)]"
                            checked={f.included}
                            disabled={f.blocked || busy}
                            onChange={(e) => toggle(f.path, e.target.checked)}
                          />
                        </td>
                        <td className="px-2.5 py-1.5 font-mono">{f.path}</td>
                        <td className="px-2.5 py-1.5">{f.rank}</td>
                        <td className="px-2.5 py-1.5">{f.size_bytes}</td>
                        <td className={cx("px-2.5 py-1.5", f.blocked ? "text-ketchup-ink" : "text-muted")}>
                          {f.reason ?? ""}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div>
                <Button variant="outline" size="sm" onClick={indexProject} disabled={busy} icon={<RefreshCw aria-hidden />}>
                  Re-indexar
                </Button>
              </div>
            </div>
          )}
        </Card>
      )}

      {step === 1 && (
        <Card>
          <SectionHeading
            kicker="Passo 2"
            title="Imagens"
            body="A app analisa o projeto, corre-o e tira um print de cada página — automático."
            className="mb-4"
          />
          <div className="mb-4 rounded-[var(--radius-md)] border-2 border-[var(--color-line)] bg-[#fffaf0] p-4">
            <div className="mb-3 flex items-center gap-2">
              <Sparkles className="size-4 text-ketchup" aria-hidden />
              <span className="condensed text-[16px]">Agente de captura (IA)</span>
            </div>
            <p className="mb-3 text-[13px] text-muted">
              {routes.length > 0
                ? `A IA vai analisar o projeto, correr o que for preciso (instalar dependências, iniciar o servidor), detetar a porta e tirar um print de cada uma das ${routes.length} páginas. Máx. 8 passos; cada comando é registado.`
                : "Não detetei páginas no código deste projeto — usa a captura manual abaixo."}
            </p>
            {routes.length > 0 && (
              <div className="mb-3 flex flex-wrap gap-1.5">
                {routes.map((r) => (
                  <span key={r} className="rounded-[8px] bg-bun px-2 py-0.5 font-mono text-[12px] text-ink">{r}</span>
                ))}
              </div>
            )}
            <div className="mb-3 max-w-sm">
              <Field label="Provedor de IA que conduz a captura">
                <Select
                  value={agentProfileId}
                  onChange={(e) => setAgentProfileId(e.target.value)}
                  disabled={profiles.length === 0}
                >
                  {profiles.length === 0 && <option>Sem perfis — cria um em Primeiros passos</option>}
                  {profiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name} — {p.model}
                    </option>
                  ))}
                </Select>
              </Field>
            </div>
            {agentSteps.length > 0 && (
              <div className="mb-3 rounded-[var(--radius-sm)] border-2 border-[var(--color-line)] bg-white p-3">
                <div className="mb-2 flex items-center justify-between gap-2">
                  <span className="condensed text-[14px]">
                    Passo {agentSteps[agentSteps.length - 1].attempt} de {agentSteps[agentSteps.length - 1].total}
                  </span>
                  <span className="font-mono text-[12px] text-muted">
                    {Math.floor(agentElapsed / 60)}:{String(agentElapsed % 60).padStart(2, "0")}
                  </span>
                </div>
                <Progress
                  value={agentSteps[agentSteps.length - 1].attempt}
                  max={agentSteps[agentSteps.length - 1].total}
                  label="Progresso do agente de captura"
                  tone={agentPhase === "Concluído" ? "pickle" : "ketchup"}
                />
                <p className="mt-2 whitespace-pre-line text-[13px] font-semibold text-muted">{agentPhase}</p>
                <ol className="mt-2 flex flex-col gap-1">
                  {agentSteps.map((s, i) => (
                    <li key={`${s.attempt}-${i}`} className="flex items-start gap-2 text-[12px]">
                      {s.status === "running" ? (
                        <LoaderCircle className="mt-0.5 size-3.5 shrink-0 animate-spin text-ketchup" aria-hidden />
                      ) : s.status === "ok" ? (
                        <Check className="mt-0.5 size-3.5 shrink-0 text-pickle" aria-hidden />
                      ) : (
                        <TriangleAlert className="mt-0.5 size-3.5 shrink-0 text-ketchup" aria-hidden />
                      )}
                      <span className="font-mono">
                        {s.command}
                        {s.kind === "install"
                          ? " (instalar)"
                          : s.kind === "static"
                            ? " (servir estático)"
                            : s.kind === "give_up"
                              ? " (desistência)"
                              : " (servir)"}
                      </span>
                      {s.why && <span className="text-muted">— {s.why}</span>}
                      {s.detail && s.status !== "running" && (
                        <span className="truncate text-muted">· {s.detail}</span>
                      )}
                    </li>
                  ))}
                </ol>
              </div>
            )}
            <div className="flex flex-wrap gap-2">
              <Button
                onClick={captureWithAgent}
                loading={busy}
                disabled={!snapshot || !(agentProfileId || profileId) || routes.length === 0}
                icon={<Sparkles aria-hidden />}
                title="A IA analisa o projeto, corre-o (instalando o que faltar), deteta a porta e tira um print de cada página"
              >
                Capturar páginas com IA ({routes.length})
              </Button>
              <Button variant="outline" onClick={importFiles} disabled={busy} icon={<Upload aria-hidden />}>
                Importar fotos
              </Button>
              <Button variant="ghost" onClick={() => run(() => invoke<boolean>("stop_capture"))} disabled={busy} icon={<Square aria-hidden />}>
                Parar
              </Button>
            </div>
          </div>
          <details className="mb-4 rounded-[var(--radius-sm)] border border-[var(--color-line)]">
            <summary className="cursor-pointer px-4 py-2 text-[13px] font-semibold text-muted">Ajustes manuais</summary>
            <div className="grid gap-3 p-4 sm:grid-cols-3">
              <Field label="Comando de arranque (detetado pela app)">
                <Input value={runCommand} onChange={(e) => setRunCommand(e.target.value)} placeholder="npm run dev" />
              </Field>
              <Field label="URL (captura manual)">
                <Input value={captureUrl} onChange={(e) => setCaptureUrl(e.target.value)} placeholder="http://localhost:5173" />
              </Field>
              <Field label="Viewport">
                <Select value={viewport} onChange={(e) => setViewport(e.target.value)}>
                  <option value="desktop">Desktop 1440×900</option>
                  <option value="laptop">Laptop 1280×800</option>
                  <option value="mobile">Mobile 390×844</option>
                </Select>
              </Field>
            </div>
            <div className="px-4 pb-4">
              <Button
                variant="outline"
                onClick={() => capture([viewport], captureUrl, runCommand, [""])}
                loading={busy}
                disabled={!snapshot || !runCommand.trim() || !captureUrl.trim()}
                icon={<Camera aria-hidden />}
              >
                Capturar 1 (manual)
              </Button>
            </div>
          </details>

          {media.length === 0 ? (
            <p className="mt-4 text-muted">Ainda não há imagens. Captura o projeto ou importa fotos.</p>
          ) : (
            <div className="mt-4 grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
              {media.map((item) => (
                <div key={item.id} className="flex flex-col gap-2 rounded-[var(--radius-sm)] bg-bun p-2.5 ring-1 ring-[var(--color-line)]">
                  <img
                    src={convertFileSrc(item.stored_path)}
                    alt={item.alt_text || "sem legenda"}
                    className="h-32 w-full rounded-[8px] object-cover"
                  />
                  <p className="text-[12px] text-muted">
                    {item.kind} · {item.width}×{item.height}
                  </p>
                  <label className="flex items-center gap-2 text-[13px] font-semibold">
                    <input
                      type="checkbox"
                      className="size-4 accent-[var(--color-pickle)]"
                      checked={item.approved}
                      onChange={(e) => editMedia(item, { approved: e.target.checked })}
                    />{" "}
                    Aprovar
                  </label>
                  <label className="flex items-center gap-2 text-[13px] font-semibold">
                    <input
                      type="radio"
                      name="capa"
                      className="size-4 accent-[var(--color-mustard)]"
                      checked={item.is_cover}
                      onChange={() => editMedia(item, { isCover: true })}
                    />{" "}
                    Capa
                  </label>
                  <Input
                    className="h-9 text-[13px]"
                    value={item.alt_text}
                    onChange={(e) => editMedia(item, { altText: e.target.value })}
                    placeholder="Texto alternativo"
                  />
                  <Button variant="ghost" size="sm" className="self-start text-ketchup-ink" onClick={() => removeMedia(item.id)} icon={<Trash2 aria-hidden />}>
                    Remover
                  </Button>
                </div>
              ))}
            </div>
          )}
        </Card>
      )}

      {step === 2 && (
        <Card>
          <SectionHeading kicker="Passo 3" title="Rascunho do post" className="mb-4" />
          <div className="flex flex-wrap items-end gap-3">
            <Field label="Perfil de IA" className="min-w-[240px] flex-1">
              <Select value={profileId} onChange={(e) => setProfileId(e.target.value)} disabled={profiles.length === 0}>
                {profiles.length === 0 && <option>Sem perfis — cria um em Primeiros passos</option>}
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} — {p.model}
                  </option>
                ))}
              </Select>
            </Field>
            <Button onClick={generate} disabled={busy || !profileId || !snapshot} icon={<Sparkles aria-hidden />}>
              Gerar descrição
            </Button>
          </div>

          {draft && (
            <div className="mt-5 flex flex-col gap-3 border-t-2 border-[var(--color-line)] pt-5">
              <p className="flex items-center gap-2 text-[14px]">
                Estado:{" "}
                <Badge tone={draft.status === "Aprovado" ? "pickle" : "bun"}>{draft.status}</Badge>
              </p>
              <Field label="Gancho">
                <Input value={hook} onChange={(e) => setHook(e.target.value)} />
              </Field>
              <Field label="Corpo">
                <Textarea value={body} onChange={(e) => setBody(e.target.value)} rows={8} />
              </Field>
              <Field label="Hashtags (separadas por vírgula)">
                <Input value={hashtags} onChange={(e) => setHashtags(e.target.value)} />
              </Field>
              {draft.post.warnings.length > 0 && (
                <ul className="flex flex-col gap-1">
                  {draft.post.warnings.map((w, i) => (
                    <li key={i} className="flex items-center gap-2 text-[14px] text-[#8a6d00]">
                      <TriangleAlert className="size-4 shrink-0" aria-hidden /> {w}
                    </li>
                  ))}
                </ul>
              )}
              <div>
                <Button variant="outline" size="sm" onClick={saveDraft} disabled={busy} icon={<Save aria-hidden />}>
                  Guardar alterações
                </Button>
              </div>

              <div className="rounded-[var(--radius-sm)] bg-bun p-4">
                <p className="mb-2 text-[14px] font-bold">Checklist de aprovação (gate G3)</p>
                {checklist.length === 0 ? (
                  <p className="text-[14px] font-semibold text-pickle">Tudo pronto para aprovar.</p>
                ) : (
                  <ul className="flex flex-col gap-1">
                    {checklist.map((item, i) => (
                      <li key={i} className="flex items-center gap-2 text-[14px] text-[#8a6d00]">
                        <TriangleAlert className="size-4 shrink-0" aria-hidden /> {item}
                      </li>
                    ))}
                  </ul>
                )}
                <div className="mt-3 flex flex-wrap gap-2">
                  <Button onClick={approveDraft} disabled={busy || checklist.length > 0 || draft.status === "Aprovado"} icon={<Check aria-hidden />}>
                    Aprovar rascunho
                  </Button>
                  <Button variant="outline" onClick={reopenDraft} disabled={busy || draft.status !== "Aprovado"} icon={<Pencil aria-hidden />}>
                    Voltar a editar
                  </Button>
                </div>
              </div>
            </div>
          )}
        </Card>
      )}

      {step === 3 && (
        <Card>
          <SectionHeading kicker="Passo 4" title="Publicação" className="mb-4" />
          {accounts.length === 0 && (
            <Notice tone="info" className="mb-4">
              Sem conta LinkedIn ligada. Configura a app e liga a conta em{" "}
              <a
                href="#/config"
                onClick={(e) => {
                  e.preventDefault();
                  navigate("#/config");
                }}
                className="font-bold underline"
              >
                Configuração
              </a>{" "}
              — entretanto podes usar o dry-run ou o modo manual.
            </Notice>
          )}
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Field label="Conta">
              <Select value={accountId} onChange={(e) => setAccountId(e.target.value)} disabled={accounts.length === 0}>
                {accounts.length === 0 && <option>Sem conta ligada</option>}
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.display_name}
                  </option>
                ))}
              </Select>
            </Field>
            <Field label="Modo">
              <Select value={publishMode} onChange={(e) => setPublishMode(e.target.value)}>
                <option value="api">Posts API</option>
                <option value="legacy_api">ugcPosts legado</option>
                <option value="browser">Browser (manual, opt-in)</option>
                <option value="dry_run">Dry-run</option>
              </Select>
            </Field>
            <Field label="Visibilidade">
              <Select value={visibility} onChange={(e) => setVisibility(e.target.value)}>
                <option value="PUBLIC">Público</option>
                <option value="CONNECTIONS">Conexões</option>
              </Select>
            </Field>
            <label className="flex items-center gap-2 text-[13px] font-semibold text-muted">
              <input
                type="checkbox"
                className="size-4 accent-[var(--color-ketchup)]"
                checked={consent}
                onChange={(e) => setConsent(e.target.checked)}
              />{" "}
              Autorizo o modo browser (G5)
            </label>
          </div>

          <div className="mt-4 flex flex-wrap gap-2">
            <Button variant="outline" onClick={showPreview} disabled={busy || !draft} icon={<Eye aria-hidden />}>
              Pré-visualizar (dry-run)
            </Button>
            <Button
              onClick={publishNow}
              disabled={busy || !draft || draft.status !== "Aprovado" || !accountId}
              icon={<Send aria-hidden />}
            >
              Publicar
            </Button>
          </div>

          {draft && draft.status !== "Aprovado" && (
            <p className="mt-3 flex items-center gap-2 text-[14px] text-[#8a6d00]">
              <TriangleAlert className="size-4" aria-hidden /> Aprova o rascunho no passo 3 antes de publicar.
            </p>
          )}

          {preview && (
            <Textarea readOnly value={preview} rows={10} className="mt-3 bg-bun font-mono text-[13px]" />
          )}

          {manualPending && (
            <div className="mt-3 rounded-[var(--radius-sm)] border-2 border-[#e0c56a] bg-[#fff3d1] p-3">
              <p className="mb-2 text-[14px] font-semibold text-[#8a6d00]">
                Publica o texto no LinkedIn e regista aqui o link do post:
              </p>
              <Input value={manualUrl} onChange={(e) => setManualUrl(e.target.value)} placeholder="https://www.linkedin.com/feed/update/..." />
              <Button size="sm" className="mt-2" onClick={markManual} disabled={!manualUrl.trim()} icon={<Check aria-hidden />}>
                Registar publicação manual
              </Button>
            </div>
          )}

          {jobs.length > 0 && (
            <div className="mt-5">
              <h3 className="display mb-2 text-[20px]">Jobs deste rascunho</h3>
              <ul className="flex flex-col gap-2">
                {jobs
                  .filter((job) => job.draft_id === draft?.id)
                  .map((job) => (
                    <li key={job.id} className="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] bg-bun px-3.5 py-2.5 text-[14px]">
                      <Badge tone={job.status === "pending" ? "mustard" : job.error ? "ketchup" : "pickle"}>{job.status}</Badge>
                      <span className="font-semibold">{job.mode}</span>
                      {job.receipt?.url && (
                        <a
                          href={job.receipt.url}
                          onClick={(e) => {
                            e.preventDefault();
                            openUrl(job.receipt!.url!);
                          }}
                          className="inline-flex items-center gap-1 font-semibold text-ketchup-ink hover:underline"
                        >
                          ver post
                        </a>
                      )}
                      {job.error && <span className="text-ketchup-ink">{job.error}</span>}
                    </li>
                  ))}
              </ul>
            </div>
          )}
        </Card>
      )}

      <div className="flex justify-between gap-3">
        <Button variant="outline" onClick={() => setStep(Math.max(0, step - 1))} disabled={step === 0} icon={<ArrowLeft aria-hidden />}>
          Anterior
        </Button>
        {step < 3 && (
          <Button
            onClick={() => setStep(step + 1)}
            disabled={!stepDone[step] || busy}
            title={stepDone[step] ? undefined : "Conclui este passo para avançar"}
            iconRight={<ArrowRight aria-hidden />}
          >
            Seguinte
          </Button>
        )}
      </div>
    </div>
  );
}