import { useEffect, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

interface Project {
  id: string;
  path: string;
  display_name: string;
  repo_ref: string | { Remote: string };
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

type ProviderKind = "openai_compatible" | "anthropic" | "gemini";

interface LlmProfile {
  id: string;
  name: string;
  provider_kind: ProviderKind;
  base_url: string | null;
  model: string;
  key_alias: string;
  max_tokens: number;
  temperature: number;
  pricing_json: string;
}

interface Draft {
  id: string;
  generation_id: string;
  post: {
    hook: string;
    body: string;
    hashtags: string[];
    warnings: string[];
  };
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

function refText(ref: Project["repo_ref"]): string {
  if (typeof ref === "string") return ref;
  return `Git: ${ref.Remote}`;
}

export default function App() {
  const [projects, setProjects] = useState<Project[]>([]);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [profiles, setProfiles] = useState<LlmProfile[]>([]);
  const [selectedProfile, setSelectedProfile] = useState("");
  const [draft, setDraft] = useState<Draft | null>(null);
  const [hook, setHook] = useState("");
  const [body, setBody] = useState("");
  const [hashtags, setHashtags] = useState("");
  const [checklist, setChecklist] = useState<string[]>([]);
  const [media, setMedia] = useState<MediaAsset[]>([]);
  const [runCommand, setRunCommand] = useState("");
  const [captureUrl, setCaptureUrl] = useState("http://localhost:5173");
  const [viewport, setViewport] = useState("desktop");

  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [apiVersion, setApiVersion] = useState("202512");
  const [configured, setConfigured] = useState(false);
  const [accounts, setAccounts] = useState<LinkedInAccount[]>([]);
  const [selectedAccount, setSelectedAccount] = useState("");
  const [preview, setPreview] = useState("");
  const [publishMode, setPublishMode] = useState("api");
  const [visibility, setVisibility] = useState("PUBLIC");
  const [consent, setConsent] = useState(false);
  const [manualUrl, setManualUrl] = useState("");
  const [jobs, setJobs] = useState<PublishJob[]>([]);
  const [authBusy, setAuthBusy] = useState(false);

  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [refKind, setRefKind] = useState("local");
  const [repoUrl, setRepoUrl] = useState("");

  const [pName, setPName] = useState("");
  const [pKind, setPKind] = useState<ProviderKind>("openai_compatible");
  const [pBase, setPBase] = useState("");
  const [pModel, setPModel] = useState("");
  const [pKey, setPKey] = useState("");

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function refreshProjects() {
    try {
      setProjects(await invoke<Project[]>("list_projects"));
    } catch (e) {
      setError(String(e));
    }
  }

  async function refreshProfiles() {
    try {
      const list = await invoke<LlmProfile[]>("list_llm_profiles");
      setProfiles(list);
      if (list.length > 0 && !selectedProfile) setSelectedProfile(list[0].id);
    } catch (e) {
      setError(String(e));
    }
  }

  async function refreshAccounts() {
    try {
      const list = await invoke<LinkedInAccount[]>("list_accounts");
      setAccounts(list);
      if (list.length > 0 && !selectedAccount) setSelectedAccount(list[0].id);
    } catch (e) {
      setError(String(e));
    }
  }

  async function refreshJobs() {
    try {
      setJobs(await invoke<PublishJob[]>("list_publish_jobs"));
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    refreshProjects();
    refreshProfiles();
    refreshAccounts();
    refreshJobs();
    invoke<boolean>("linkedin_config_status")
      .then(setConfigured)
      .catch(() => setConfigured(false));
  }, []);

  useEffect(() => {
    if (!draft) {
      setChecklist([]);
      return;
    }
    invoke<string[]>("check_draft", { draftId: draft.id })
      .then(setChecklist)
      .catch(() => setChecklist([]));
  }, [draft?.id, media]);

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
  }

  async function addProject() {
    const created = await run(() =>
      invoke<Project>("add_project", {
        path,
        displayName: name || path,
        repoRefKind: refKind,
        repoUrl: refKind === "remote" ? repoUrl : null,
      }),
    );
    if (created) {
      setPath("");
      setName("");
      setRepoUrl("");
      await refreshProjects();
    }
  }

  async function indexProject(id: string) {
    const result = await run(() => invoke<Snapshot>("index_project", { projectId: id }));
    if (result) {
      setSnapshot(result);
      setRunCommand(result.run_hints.find((hint) => !hint.startsWith("tag:")) ?? "");
      setMedia([]);
      showDraft(null);
      await refreshProjects();
    }
  }

  async function showLatest(id: string) {
    const list = await run(() => invoke<Snapshot[]>("list_snapshots", { projectId: id }));
    if (list && list.length > 0) {
      setSnapshot(list[0]);
      setRunCommand(list[0].run_hints.find((hint) => !hint.startsWith("tag:")) ?? "");
      const found = await run(() => invoke<MediaAsset[]>("list_media", { snapshotId: list[0].id }));
      if (found) setMedia(found);
      const latest = await run(() =>
        invoke<Draft | null>("latest_draft", { snapshotId: list[0].id }),
      );
      if (latest !== null) showDraft(latest);
    }
  }

  async function toggle(filePath: string, included: boolean) {
    const updated = await run(() =>
      invoke<Snapshot>("set_file_inclusion", {
        snapshotId: snapshot!.id,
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

  async function stopCapture() {
    await run(() => invoke<boolean>("stop_capture"));
  }

  async function addProfile() {
    const created = await run(() =>
      invoke<LlmProfile>("save_llm_profile", {
        name: pName,
        providerKind: pKind,
        baseUrl: pBase.trim() || null,
        model: pModel,
        key: pKey,
      }),
    );
    if (created) {
      setPName("");
      setPBase("");
      setPModel("");
      setPKey("");
      setSelectedProfile(created.id);
      await refreshProfiles();
    }
  }

  async function generate() {
    if (!snapshot || !selectedProfile) return;
    const result = await run(() =>
      invoke<Draft>("generate_draft", {
        snapshotId: snapshot.id,
        profileId: selectedProfile,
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
      invoke<Draft>("update_draft_text", {
        draftId: draft.id,
        hook,
        body,
        hashtags: tags,
      }),
    );
    if (updated) showDraft(updated);
  }

  async function approveDraft() {
    if (!draft) return;
    const updated = await run(() =>
      invoke<Draft>("approve_draft", { draftId: draft.id }),
    );
    if (updated) showDraft(updated);
  }

  async function reopenDraft() {
    if (!draft) return;
    const updated = await run(() =>
      invoke<Draft>("reopen_draft", { draftId: draft.id }),
    );
    if (updated) showDraft(updated);
  }

  async function saveConfig() {
    await run(() =>
      invoke<void>("save_linkedin_app", {
        clientId,
        clientSecret,
        apiVersion,
      }),
    );
    setConfigured(true);
    setClientSecret("");
  }

  async function connectLinkedIn() {
    setAuthBusy(true);
    setError(null);
    try {
      const url = await invoke<string>("begin_linkedin_auth");
      await openUrl(url);
      const account = await invoke<LinkedInAccount>("complete_linkedin_auth");
      setSelectedAccount(account.id);
      await refreshAccounts();
    } catch (e) {
      setError(String(e));
    } finally {
      setAuthBusy(false);
    }
  }

  async function showPreview() {
    if (!draft) return;
    const text = await run(() => invoke<string>("dry_run", { draftId: draft.id }));
    if (text) setPreview(text);
  }

  async function publishNow() {
    if (!draft || !selectedAccount) return;
    const job = await run(() =>
      invoke<PublishJob>("publish_draft", {
        draftId: draft.id,
        accountId: selectedAccount,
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
    await refreshJobs();
  }

  async function markManual() {
    const pending = jobs.find((job) => job.mode === "browser" && job.status === "pending");
    if (!pending || !manualUrl.trim()) return;
    const updated = await run(() =>
      invoke<PublishJob>("mark_manual_published", { jobId: pending.id, url: manualUrl }),
    );
    if (updated) {
      setManualUrl("");
      await refreshJobs();
    }
  }

  return (
    <main style={{ fontFamily: "system-ui", padding: 32, maxWidth: 1100 }}>
      <h1>Ferramentas LinkedIn</h1>
      <p>
        Fase F3 — gerar a descrição em PT-PT a partir dos ficheiros que escolheste. Nada é publicado
        sem confirmação.
      </p>
      {error && <p style={{ color: "crimson" }}>Erro: {error}</p>}
      {busy && <p>A trabalhar…</p>}

      <section style={{ border: "1px solid #ccc", padding: 16, marginBottom: 24 }}>
        <h2>Perfis LLM (BYOK)</h2>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <input value={pName} onChange={(e) => setPName(e.target.value)} placeholder="Nome" />
          <select value={pKind} onChange={(e) => setPKind(e.target.value as ProviderKind)}>
            <option value="openai_compatible">OpenAI-compatible / NVIDIA NIM</option>
            <option value="anthropic">Anthropic</option>
            <option value="gemini">Gemini</option>
          </select>
          <input
            value={pBase}
            onChange={(e) => setPBase(e.target.value)}
            placeholder="Base URL (opcional)"
            style={{ minWidth: 220 }}
          />
          <input
            value={pModel}
            onChange={(e) => setPModel(e.target.value)}
            placeholder="Modelo"
            style={{ minWidth: 160 }}
          />
          <input
            value={pKey}
            onChange={(e) => setPKey(e.target.value)}
            placeholder="Chave API"
            type="password"
            style={{ minWidth: 160 }}
          />
          <button onClick={addProfile} disabled={busy || !pName || !pModel || !pKey}>
            Guardar perfil
          </button>
        </div>
        {profiles.length > 0 && (
          <p>
            Perfis guardados: {profiles.map((p) => `${p.name} (${p.provider_kind})`).join(" · ")} —
            chave no cofre do Windows, nunca na base de dados.
          </p>
        )}
      </section>

      <section style={{ border: "1px solid #ccc", padding: 16, marginBottom: 24 }}>
        <h2>Adicionar projeto</h2>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <input
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder="Caminho da pasta do projeto"
            style={{ flex: 2, minWidth: 260 }}
          />
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Nome (opcional)"
            style={{ flex: 1, minWidth: 140 }}
          />
          <select value={refKind} onChange={(e) => setRefKind(e.target.value)}>
            <option value="local">Projeto local</option>
            <option value="remote">Repo Git</option>
            <option value="none">Sem referência</option>
          </select>
          {refKind === "remote" && (
            <input
              value={repoUrl}
              onChange={(e) => setRepoUrl(e.target.value)}
              placeholder="URL do repositório"
              style={{ flex: 1, minWidth: 200 }}
            />
          )}
          <button onClick={addProject} disabled={busy || !path}>
            Adicionar
          </button>
        </div>
      </section>

      <section>
        <h2>Projetos</h2>
        {projects.length === 0 ? (
          <p>Ainda não há projetos registados.</p>
        ) : (
          <ul style={{ lineHeight: 1.9 }}>
            {projects.map((p) => (
              <li key={p.id}>
                <strong>{p.display_name}</strong> — <code>{p.path}</code> ({refText(p.repo_ref)})
                <button style={{ marginLeft: 10 }} onClick={() => indexProject(p.id)} disabled={busy}>
                  Indexar
                </button>
                <button style={{ marginLeft: 6 }} onClick={() => showLatest(p.id)} disabled={busy}>
                  Ver snapshot
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      {snapshot && (
        <section style={{ border: "1px solid #ccc", padding: 16, marginTop: 24 }}>
          <h2>Snapshot</h2>
          <p>
            Hash <code>{snapshot.hash.slice(0, 16)}…</code> · {snapshot.files.length} ficheiros
          </p>
          <p>
            <strong>Stack:</strong> {snapshot.stack.join(", ") || "não detetada"}
          </p>
          <p>
            <strong>Comandos sugeridos:</strong> {snapshot.run_hints.join(" · ") || "nenhum"}
          </p>
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 13 }}>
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
                <tr key={f.path} style={{ borderTop: "1px solid #eee" }}>
                  <td>
                    <input
                      type="checkbox"
                      checked={f.included}
                      disabled={f.blocked || busy}
                      onChange={(e) => toggle(f.path, e.target.checked)}
                    />
                  </td>
                  <td style={{ fontFamily: "monospace" }}>{f.path}</td>
                  <td>{f.rank}</td>
                  <td>{f.size_bytes}</td>
                  <td style={{ color: f.blocked ? "crimson" : "#666" }}>{f.reason ?? ""}</td>
                </tr>
              ))}
            </tbody>
          </table>

          <div style={{ marginTop: 16, borderTop: "1px solid #eee", paddingTop: 16 }}>
            <h3>Capturas e fotos</h3>
            <p>
              Confirma o comando que vai arrancar (G2): nada é executado automaticamente sem a tua
              confirmação explícita.
            </p>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <input
                value={runCommand}
                onChange={(e) => setRunCommand(e.target.value)}
                placeholder="npm run dev"
                style={{ flex: 2, minWidth: 200 }}
              />
              <input
                value={captureUrl}
                onChange={(e) => setCaptureUrl(e.target.value)}
                placeholder="http://localhost:5173"
                style={{ flex: 1, minWidth: 180 }}
              />
              <select value={viewport} onChange={(e) => setViewport(e.target.value)}>
                <option value="desktop">Desktop 1440×900</option>
                <option value="laptop">Laptop 1280×800</option>
                <option value="mobile">Mobile 390×844</option>
              </select>
              <button onClick={capture} disabled={busy || !runCommand.trim()}>
                Capturar
              </button>
              <button onClick={stopCapture} disabled={busy}>
                Parar
              </button>
              <button onClick={importFiles} disabled={busy}>
                Importar fotos
              </button>
            </div>

            {media.length === 0 ? (
              <p>Ainda não há imagens. Captura o projeto ou importa fotos.</p>
            ) : (
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))",
                  gap: 12,
                  marginTop: 12,
                }}
              >
                {media.map((item) => (
                  <div key={item.id} style={{ border: "1px solid #ddd", padding: 8 }}>
                    <img
                      src={convertFileSrc(item.stored_path)}
                      alt={item.alt_text || "sem legenda"}
                      style={{ width: "100%", height: 130, objectFit: "cover" }}
                    />
                    <p style={{ fontSize: 12 }}>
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
                      value={item.alt_text}
                      onChange={(e) => editMedia(item, { altText: e.target.value })}
                      placeholder="Texto alternativo"
                      style={{ width: "100%", marginTop: 6 }}
                    />
                    <button style={{ marginTop: 6 }} onClick={() => removeMedia(item.id)}>
                      Remover
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          <div style={{ marginTop: 16, borderTop: "1px solid #eee", paddingTop: 16 }}>
            <h3>Gerar descrição</h3>
            <select
              value={selectedProfile}
              onChange={(e) => setSelectedProfile(e.target.value)}
              disabled={profiles.length === 0}
            >
              {profiles.length === 0 && <option>Sem perfis — cria um acima</option>}
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} — {p.model}
                </option>
              ))}
            </select>
            <button style={{ marginLeft: 8 }} onClick={generate} disabled={busy || !selectedProfile}>
              Gerar
            </button>

            {draft && (
              <div style={{ marginTop: 16 }}>
                <p>
                  Estado: <code>{draft.status}</code> · rascunho editável antes de qualquer publicação
                </p>
                <label style={{ display: "block", marginTop: 8 }}>
                  Gancho
                  <input
                    value={hook}
                    onChange={(e) => setHook(e.target.value)}
                    style={{ width: "100%", padding: 8 }}
                  />
                </label>
                <label style={{ display: "block", marginTop: 8 }}>
                  Corpo
                  <textarea
                    value={body}
                    onChange={(e) => setBody(e.target.value)}
                    rows={8}
                    style={{ width: "100%", padding: 8 }}
                  />
                </label>
                <label style={{ display: "block", marginTop: 8 }}>
                  Hashtags (separadas por vírgula)
                  <input
                    value={hashtags}
                    onChange={(e) => setHashtags(e.target.value)}
                    style={{ width: "100%", padding: 8 }}
                  />
                </label>
                {draft.post.warnings.length > 0 && (
                  <ul>
                    {draft.post.warnings.map((w, i) => (
                      <li key={i} style={{ color: "#8a6d00" }}>
                        {w}
                      </li>
                    ))}
                  </ul>
                )}
                <button style={{ marginTop: 8 }} onClick={saveDraft} disabled={busy}>
                  Guardar alterações
                </button>

                <div style={{ marginTop: 12, padding: 12, background: "#f6f6f6" }}>
                  <strong>Checklist de aprovação (G3)</strong>
                  {checklist.length === 0 ? (
                    <p style={{ color: "green", margin: "6px 0 0" }}>Tudo pronto para aprovar.</p>
                  ) : (
                    <ul style={{ marginBottom: 0 }}>
                      {checklist.map((item, i) => (
                        <li key={i} style={{ color: "#8a6d00" }}>
                          {item}
                        </li>
                      ))}
                    </ul>
                  )}
                  <div style={{ marginTop: 8, display: "flex", gap: 8 }}>
                    <button onClick={approveDraft} disabled={busy || checklist.length > 0 || draft.status === "Aprovado"}>
                      Aprovar rascunho
                    </button>
                    <button onClick={reopenDraft} disabled={busy || draft.status !== "Aprovado"}>
                      Voltar a editar
                    </button>
                  </div>
                </div>
              </div>
            )}
          </div>
        </section>
      )}

      <section style={{ border: "1px solid #ccc", padding: 16, marginTop: 24 }}>
        <h2>Publicação no LinkedIn</h2>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <input
            value={clientId}
            onChange={(e) => setClientId(e.target.value)}
            placeholder="Client ID da app LinkedIn"
            style={{ minWidth: 220 }}
          />
          <input
            value={clientSecret}
            onChange={(e) => setClientSecret(e.target.value)}
            placeholder="Client secret"
            type="password"
            style={{ minWidth: 180 }}
          />
          <input
            value={apiVersion}
            onChange={(e) => setApiVersion(e.target.value)}
            placeholder="YYYYMM"
            style={{ width: 100 }}
          />
          <button onClick={saveConfig} disabled={busy || !clientId || !clientSecret}>
            Guardar config
          </button>
        </div>
        <p>
          Configuração {configured ? "guardada" : "por fazer"} · o segredo fica no cofre do Windows.
        </p>
        <button onClick={connectLinkedIn} disabled={!configured || authBusy || busy}>
          {authBusy ? "A aguardar autorização no browser…" : "Ligar conta LinkedIn"}
        </button>
        {accounts.length > 0 && (
          <p>
            Contas: {accounts.map((a) => `${a.display_name} (${a.status})`).join(" · ")}
          </p>
        )}

        {draft && (
          <div style={{ marginTop: 16, borderTop: "1px solid #eee", paddingTop: 16 }}>
            <h3>Pré-publicação</h3>
            <button onClick={showPreview} disabled={busy}>
              Pré-visualizar
            </button>
            {preview && (
              <textarea
                readOnly
                value={preview}
                rows={10}
                style={{ width: "100%", marginTop: 8, padding: 8 }}
              />
            )}
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 8 }}>
              <select
                value={selectedAccount}
                onChange={(e) => setSelectedAccount(e.target.value)}
                disabled={accounts.length === 0}
              >
                {accounts.length === 0 && <option>Sem conta ligada</option>}
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.display_name}
                  </option>
                ))}
              </select>
              <select value={publishMode} onChange={(e) => setPublishMode(e.target.value)}>
                <option value="api">Posts API</option>
                <option value="legacy_api">ugcPosts legado</option>
                <option value="browser">Browser (manual, opt-in)</option>
                <option value="dry_run">Dry-run</option>
              </select>
              <select value={visibility} onChange={(e) => setVisibility(e.target.value)}>
                <option value="PUBLIC">Público</option>
                <option value="CONNECTIONS">Conexões</option>
              </select>
              <label style={{ fontSize: 13 }}>
                <input
                  type="checkbox"
                  checked={consent}
                  onChange={(e) => setConsent(e.target.checked)}
                />{" "}
                Autorizo o modo browser (G5)
              </label>
              <button
                onClick={publishNow}
                disabled={busy || draft.status !== "Aprovado" || !selectedAccount}
              >
                Publicar
              </button>
            </div>
            {draft.status !== "Aprovado" && (
              <p style={{ color: "#8a6d00" }}>
                Aprova o rascunho na secção acima antes de publicar.
              </p>
            )}
          </div>
        )}

        {jobs.some((job) => job.mode === "browser" && job.status === "pending") && (
          <div style={{ marginTop: 12, padding: 12, background: "#fff8e1" }}>
            <p>Publica o texto no LinkedIn e regista aqui o link do post:</p>
            <input
              value={manualUrl}
              onChange={(e) => setManualUrl(e.target.value)}
              placeholder="https://www.linkedin.com/feed/update/..."
              style={{ width: "100%" }}
            />
            <button style={{ marginTop: 8 }} onClick={markManual} disabled={!manualUrl}>
              Registar publicação manual
            </button>
          </div>
        )}

        {jobs.length > 0 && (
          <div style={{ marginTop: 16 }}>
            <h3>Histórico</h3>
            <ul style={{ fontSize: 13 }}>
              {jobs.map((job) => (
                <li key={job.id}>
                  {job.mode} — <code>{job.status}</code>{" "}
                  {job.receipt?.url && <a href={job.receipt.url}>ver post</a>}
                  {job.error && <span style={{ color: "crimson" }}> {job.error}</span>}
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>
    </main>
  );
}
