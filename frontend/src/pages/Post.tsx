import { useEffect, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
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
  const [hook, setHook] = useState("");
  const [body, setBody] = useState("");
  const [hashtags, setHashtags] = useState("");

  const [runCommand, setRunCommand] = useState("");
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
    setRunCommand(s.run_hints.find((hint) => !hint.startsWith("tag:")) ?? "");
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
        setProfiles(profs);
        if (profs.length > 0) setProfileId(profs[0].id);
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

  async function capture() {
    if (!snapshot || !runCommand.trim() || !captureUrl.trim()) return;
    const command = runCommand.split(/\s+/).filter((part) => part.length > 0);
    const created = await run(() =>
      invoke<MediaAsset[]>("capture_screenshots", {
        snapshotId: snapshot.id,
        runCommand: command,
        url: captureUrl,
        viewport,
        timeoutSecs: 60,
      }),
    );
    if (created) setMedia(created);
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
    if (created) setMedia(created);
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
      <div className="card">
        <h2>Projeto não encontrado</h2>
        <p className="muted">
          O projeto <code>{projectId}</code> já não existe.
        </p>
        <button className="btn secondary" onClick={() => navigate("#/")}>
          ← Voltar aos projetos
        </button>
      </div>
    );
  }

  const approvedCount = media.filter((m) => m.approved).length;
  const manualPending = jobs.some((job) => job.mode === "browser" && job.status === "pending");

  return (
    <div>
      <div className="post-head">
        <div>
          <a
            href="#/"
            onClick={(e) => {
              e.preventDefault();
              navigate("#/");
            }}
          >
            ← Projetos
          </a>
          <h1 style={{ marginTop: 6 }}>{project.display_name}</h1>
          <p className="muted" style={{ margin: 0 }}>
            {snapshot
              ? `Snapshot ${snapshot.hash.slice(0, 12)}… · ${snapshot.files.length} ficheiros · ${approvedCount} imagem(ns) aprovada(s)`
              : "Sem snapshot — indexa o projeto para começar."}
          </p>
        </div>
        <div className="seg" role="group" aria-label="Modo de utilização">
          <button
            className={mode === "guiado" ? "on" : ""}
            onClick={() => switchMode("guiado")}
            title="Passos sequenciais: cada gate bloqueia o avanço"
          >
            Guiado
          </button>
          <button
            className={mode === "livre" ? "on" : ""}
            onClick={() => switchMode("livre")}
            title="Navega livremente; os gates continuam ativos no backend"
          >
            Livre
          </button>
        </div>
      </div>

      {error && <div className="banner err">{error}</div>}
      {busy && <p className="muted">A trabalhar…</p>}

      <div className="stepper" role="tablist" aria-label="Etapas do post">
        {STEPS.map((label, i) => (
          <button
            key={label}
            role="tab"
            aria-selected={step === i}
            className={`step-btn${step === i ? " current" : ""}${stepDone[i] ? " done" : ""}`}
            disabled={i > unlocked}
            onClick={() => setStep(i)}
          >
            <span className="num">{stepDone[i] ? "✓" : i + 1}</span> {label}
          </button>
        ))}
      </div>

      {step === 0 && (
        <div className="card">
          <h2>1 · Indexação do projeto</h2>
          {!snapshot ? (
            <>
              <p className="muted">
                A app varre a pasta, deteta a stack, sugere comandos de arranque e bloqueia
                ficheiros com segredos (gate G1: só confirmas tu o que entra no post).
              </p>
              <button className="btn" onClick={indexProject} disabled={busy}>
                Indexar projeto
              </button>
            </>
          ) : (
            <>
              <p>
                Hash <code>{snapshot.hash.slice(0, 16)}…</code> ·{" "}
                <strong>Stack:</strong> {snapshot.stack.join(", ") || "não detetada"} ·{" "}
                <strong>Comandos:</strong> {snapshot.run_hints.join(" · ") || "nenhum"}
              </p>
              <table className="table">
                <thead>
                  <tr>
                    <th>Incluir</th>
                    <th>Ficheiro</th>
                    <th>Rank</th>
                    <th>Bytes</th>
                    <th>Aviso</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshot.files.map((f) => (
                    <tr key={f.path}>
                      <td>
                        <input
                          type="checkbox"
                          checked={f.included}
                          disabled={f.blocked || busy}
                          onChange={(e) => toggle(f.path, e.target.checked)}
                        />
                      </td>
                      <td className="mono">{f.path}</td>
                      <td>{f.rank}</td>
                      <td>{f.size_bytes}</td>
                      <td style={{ color: f.blocked ? "var(--color-danger)" : "var(--color-muted)" }}>
                        {f.reason ?? ""}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <div style={{ marginTop: 12 }}>
                <button className="btn secondary small" onClick={indexProject} disabled={busy}>
                  Re-indexar
                </button>
              </div>
            </>
          )}
        </div>
      )}

      {step === 1 && (
        <div className="card">
          <h2>2 · Imagens</h2>
          <p className="muted">
            Confirma o comando que vai arrancar (gate G2): nada é executado sem a tua confirmação.
            Depois aprova as imagens, escolhe a capa e escreve o texto alternativo.
          </p>
          <div className="form-row">
            <label className="field" style={{ flexBasis: 240 }}>
              Comando de arranque
              <input
                className="input"
                value={runCommand}
                onChange={(e) => setRunCommand(e.target.value)}
                placeholder="npm run dev"
              />
            </label>
            <label className="field">
              URL
              <input
                className="input"
                value={captureUrl}
                onChange={(e) => setCaptureUrl(e.target.value)}
                placeholder="http://localhost:5173"
              />
            </label>
            <label className="field">
              Viewport
              <select className="input" value={viewport} onChange={(e) => setViewport(e.target.value)}>
                <option value="desktop">Desktop 1440×900</option>
                <option value="laptop">Laptop 1280×800</option>
                <option value="mobile">Mobile 390×844</option>
              </select>
            </label>
            <button className="btn" onClick={capture} disabled={busy || !runCommand.trim()}>
              Capturar
            </button>
            <button className="btn secondary" onClick={() => run(() => invoke<boolean>("stop_capture"))} disabled={busy}>
              Parar
            </button>
            <button className="btn secondary" onClick={importFiles} disabled={busy}>
              Importar fotos
            </button>
          </div>

          {media.length === 0 ? (
            <p className="muted" style={{ marginTop: 12 }}>
              Ainda não há imagens. Captura o projeto ou importa fotos.
            </p>
          ) : (
            <div className="media-grid" style={{ marginTop: 12 }}>
              {media.map((item) => (
                <div className="media-card" key={item.id}>
                  <img
                    src={convertFileSrc(item.stored_path)}
                    alt={item.alt_text || "sem legenda"}
                  />
                  <p className="muted" style={{ fontSize: 12, margin: "6px 0" }}>
                    {item.kind} · {item.width}×{item.height}
                  </p>
                  <label style={{ display: "block", fontSize: 13 }}>
                    <input
                      type="checkbox"
                      checked={item.approved}
                      onChange={(e) => editMedia(item, { approved: e.target.checked })}
                    />{" "}
                    Aprovar
                  </label>
                  <label style={{ display: "block", fontSize: 13 }}>
                    <input
                      type="radio"
                      name="capa"
                      checked={item.is_cover}
                      onChange={() => editMedia(item, { isCover: true })}
                    />{" "}
                    Capa
                  </label>
                  <input
                    className="input"
                    style={{ marginTop: 6, height: 34, fontSize: 13 }}
                    value={item.alt_text}
                    onChange={(e) => editMedia(item, { altText: e.target.value })}
                    placeholder="Texto alternativo"
                  />
                  <button
                    className="btn ghost small"
                    style={{ marginTop: 6 }}
                    onClick={() => removeMedia(item.id)}
                  >
                    Remover
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {step === 2 && (
        <div className="card">
          <h2>3 · Rascunho do post</h2>
          <div className="form-row">
            <label className="field">
              Perfil de IA
              <select
                className="input"
                value={profileId}
                onChange={(e) => setProfileId(e.target.value)}
                disabled={profiles.length === 0}
              >
                {profiles.length === 0 && <option>Sem perfis — cria um em Primeiros passos</option>}
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} — {p.model}
                  </option>
                ))}
              </select>
            </label>
            <button className="btn" onClick={generate} disabled={busy || !profileId || !snapshot}>
              Gerar descrição
            </button>
          </div>

          {draft && (
            <div style={{ marginTop: 16, borderTop: "1px solid var(--color-line)", paddingTop: 16 }}>
              <p>
                Estado:{" "}
                <span className={`status-badge ${draft.status === "Aprovado" ? "aprovado" : "outro"}`}>
                  {draft.status}
                </span>
              </p>
              <label className="field">
                Gancho
                <input
                  className="input"
                  value={hook}
                  onChange={(e) => setHook(e.target.value)}
                  style={{ height: "auto", padding: 10 }}
                />
              </label>
              <label className="field" style={{ marginTop: 10 }}>
                Corpo
                <textarea
                  className="input"
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  rows={8}
                />
              </label>
              <label className="field" style={{ marginTop: 10 }}>
                Hashtags (separadas por vírgula)
                <input
                  className="input"
                  value={hashtags}
                  onChange={(e) => setHashtags(e.target.value)}
                />
              </label>
              {draft.post.warnings.length > 0 && (
                <ul>
                  {draft.post.warnings.map((w, i) => (
                    <li key={i} style={{ color: "var(--color-warning)" }}>
                      {w}
                    </li>
                  ))}
                </ul>
              )}
              <button style={{ marginTop: 8 }} className="btn secondary small" onClick={saveDraft} disabled={busy}>
                Guardar alterações
              </button>

              <div style={{ marginTop: 16, padding: 14, background: "var(--color-bun)", borderRadius: "var(--radius-sm)" }}>
                <strong>Checklist de aprovação (gate G3)</strong>
                {checklist.length === 0 ? (
                  <p style={{ color: "var(--color-success)", margin: "6px 0 0" }}>
                    Tudo pronto para aprovar.
                  </p>
                ) : (
                  <ul style={{ marginBottom: 0 }}>
                    {checklist.map((item, i) => (
                      <li key={i} style={{ color: "var(--color-warning)" }}>
                        {item}
                      </li>
                    ))}
                  </ul>
                )}
                <div style={{ marginTop: 10, display: "flex", gap: 8 }}>
                  <button
                    className="btn"
                    onClick={approveDraft}
                    disabled={busy || checklist.length > 0 || draft.status === "Aprovado"}
                  >
                    Aprovar rascunho
                  </button>
                  <button
                    className="btn secondary"
                    onClick={reopenDraft}
                    disabled={busy || draft.status !== "Aprovado"}
                  >
                    Voltar a editar
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      )}

      {step === 3 && (
        <div className="card">
          <h2>4 · Publicação</h2>
          {accounts.length === 0 && (
            <div className="banner info">
              Sem conta LinkedIn ligada. Configura a app e liga a conta em{" "}
              <a
                href="#/config"
                onClick={(e) => {
                  e.preventDefault();
                  navigate("#/config");
                }}
              >
                Configuração
              </a>{" "}
              — entretanto podes usar o dry-run ou o modo manual.
            </div>
          )}
          <div className="form-row">
            <label className="field">
              Conta
              <select
                className="input"
                value={accountId}
                onChange={(e) => setAccountId(e.target.value)}
                disabled={accounts.length === 0}
              >
                {accounts.length === 0 && <option>Sem conta ligada</option>}
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.display_name}
                  </option>
                ))}
              </select>
            </label>
            <label className="field">
              Modo
              <select className="input" value={publishMode} onChange={(e) => setPublishMode(e.target.value)}>
                <option value="api">Posts API</option>
                <option value="legacy_api">ugcPosts legado</option>
                <option value="browser">Browser (manual, opt-in)</option>
                <option value="dry_run">Dry-run</option>
              </select>
            </label>
            <label className="field">
              Visibilidade
              <select className="input" value={visibility} onChange={(e) => setVisibility(e.target.value)}>
                <option value="PUBLIC">Público</option>
                <option value="CONNECTIONS">Conexões</option>
              </select>
            </label>
            <label style={{ fontSize: 13, display: "flex", alignItems: "center", gap: 6 }}>
              <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />{" "}
              Autorizo o modo browser (G5)
            </label>
          </div>

          <div style={{ marginTop: 12, display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button className="btn secondary" onClick={showPreview} disabled={busy || !draft}>
              Pré-visualizar (dry-run)
            </button>
            <button
              className="btn"
              onClick={publishNow}
              disabled={busy || !draft || draft.status !== "Aprovado" || !accountId}
            >
              Publicar
            </button>
          </div>

          {draft && draft.status !== "Aprovado" && (
            <p style={{ color: "var(--color-warning)" }}>
              Aprova o rascunho no passo 3 antes de publicar.
            </p>
          )}

          {preview && (
            <textarea className="input" readOnly value={preview} rows={10} style={{ marginTop: 12 }} />
          )}

          {manualPending && (
            <div style={{ marginTop: 12, padding: 12, background: "var(--color-warning-soft)", borderRadius: "var(--radius-sm)" }}>
              <p style={{ margin: "0 0 8px" }}>
                Publica o texto no LinkedIn e regista aqui o link do post:
              </p>
              <input
                className="input"
                value={manualUrl}
                onChange={(e) => setManualUrl(e.target.value)}
                placeholder="https://www.linkedin.com/feed/update/..."
              />
              <button className="btn small" style={{ marginTop: 8 }} onClick={markManual} disabled={!manualUrl.trim()}>
                Registar publicação manual
              </button>
            </div>
          )}

          {jobs.length > 0 && (
            <div style={{ marginTop: 16 }}>
              <h3>Jobs deste rascunho</h3>
              <ul className="checklist">
                {jobs
                  .filter((job) => job.draft_id === draft?.id)
                  .map((job) => (
                    <li key={job.id} className={job.status === "pending" ? "pending" : "done"}>
                      <span className="mark">{job.status === "pending" ? "…" : "✓"}</span>
                      {job.mode} — <code>{job.status}</code>{" "}
                      {job.receipt?.url && (
                        <a href={job.receipt.url} onClick={(e) => { e.preventDefault(); openUrl(job.receipt!.url!); }}>
                          ver post
                        </a>
                      )}
                      {job.error && <span style={{ color: "var(--color-danger)" }}> {job.error}</span>}
                    </li>
                  ))}
              </ul>
            </div>
          )}
        </div>
      )}

      <div className="wizard-nav">
        <button
          className="btn secondary"
          onClick={() => setStep(Math.max(0, step - 1))}
          disabled={step === 0}
        >
          ← Anterior
        </button>
        {step < 3 && (
          <button
            className="btn"
            onClick={() => setStep(step + 1)}
            disabled={!stepDone[step] || busy}
            title={stepDone[step] ? undefined : "Conclui este passo para avançar"}
          >
            Seguinte →
          </button>
        )}
      </div>
    </div>
  );
}