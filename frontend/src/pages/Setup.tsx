import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type ProviderKind = "openai_compatible" | "anthropic" | "gemini";

interface LlmProfile {
  id: string;
  name: string;
  provider_kind: ProviderKind;
  model: string;
}

const NIM_BASE = "https://integrate.api.nvidia.com/v1";

export function Setup({ onDone }: { onDone: () => void }) {
  const [profiles, setProfiles] = useState<LlmProfile[]>([]);
  const [linkedinConfigured, setLinkedinConfigured] = useState(false);

  const [pName, setPName] = useState("");
  const [pKind, setPKind] = useState<ProviderKind>("openai_compatible");
  const [pBase, setPBase] = useState("");
  const [pModel, setPModel] = useState("");
  const [pKey, setPKey] = useState("");

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function refresh() {
    try {
      const [list, configured] = await Promise.all([
        invoke<LlmProfile[]>("list_llm_profiles"),
        invoke<boolean>("linkedin_config_status"),
      ]);
      setProfiles(list);
      setLinkedinConfigured(configured);
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function saveProfile() {
    setBusy(true);
    setError(null);
    try {
      await invoke("save_llm_profile", {
        name: pName,
        providerKind: pKind,
        baseUrl: pBase.trim() || null,
        model: pModel,
        key: pKey,
      });
      setPName("");
      setPBase("");
      setPModel("");
      setPKey("");
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const hasProfile = profiles.length > 0;

  return (
    <div>
      <div className="setup-hero">
        <h1>Primeiros passos</h1>
        <p>
          Cria pelo menos um perfil de IA para poder gerar posts. A chave fica guardada no cofre do
          Windows, nunca na base de dados. A ligação ao LinkedIn pode ser feita mais tarde.
        </p>
      </div>

      {error && <div className="banner err">Erro: {error}</div>}

      <div className="card">
        <h2>Onde é que estás</h2>
        <ul className="checklist">
          <li className={hasProfile ? "done" : "pending"}>
            <span className="mark">{hasProfile ? "✓" : "…"}</span>
            Perfil de IA criado {hasProfile ? "" : "(obrigatório)"}
          </li>
          <li className={linkedinConfigured ? "done" : "pending"}>
            <span className="mark">{linkedinConfigured ? "✓" : "…"}</span>
            App LinkedIn configurada (opcional — podes publicar em modo manual sem ela)
          </li>
        </ul>
      </div>

      <div className="card">
        <h2>1 · Criar perfil de IA</h2>
        <div className="form-row">
          <label className="field">
            Nome
            <input
              className="input"
              value={pName}
              onChange={(e) => setPName(e.target.value)}
              placeholder="Ex.: NVIDIA NIM"
            />
          </label>
          <label className="field">
            Provider
            <select
              className="input"
              value={pKind}
              onChange={(e) => setPKind(e.target.value as ProviderKind)}
            >
              <option value="openai_compatible">OpenAI-compatible / NVIDIA NIM</option>
              <option value="anthropic">Anthropic</option>
              <option value="gemini">Gemini</option>
            </select>
          </label>
          <label className="field">
            Base URL {pKind === "openai_compatible" && "(NIM por omissão)"}
            <input
              className="input"
              value={pBase}
              onChange={(e) => setPBase(e.target.value)}
              placeholder={pKind === "openai_compatible" ? NIM_BASE : "opcional"}
            />
          </label>
          <label className="field">
            Modelo
            <input
              className="input"
              value={pModel}
              onChange={(e) => setPModel(e.target.value)}
              placeholder="Ex.: meta/llama-3.1-70b-instruct"
            />
          </label>
          <label className="field">
            Chave API
            <input
              className="input"
              type="password"
              value={pKey}
              onChange={(e) => setPKey(e.target.value)}
              placeholder="nvapi-… / sk-…"
            />
          </label>
        </div>
        <div style={{ marginTop: 14 }}>
          <button
            className="btn"
            onClick={saveProfile}
            disabled={busy || !pName || !pModel || !pKey}
          >
            Guardar perfil
          </button>
        </div>
      </div>

      {hasProfile && (
        <div className="card">
          <h2>Perfis guardados</h2>
          <ul className="checklist">
            {profiles.map((p) => (
              <li key={p.id} className="done">
                <span className="mark">✓</span>
                <strong>{p.name}</strong>&nbsp;— {p.provider_kind} · {p.model}
              </li>
            ))}
          </ul>
        </div>
      )}

      <button className="btn" onClick={onDone} disabled={!hasProfile}>
        Continuar para os projetos →
      </button>
      {!hasProfile && (
        <p className="muted" style={{ marginTop: 8 }}>
          Cria um perfil de IA para desbloquear o resto da app.
        </p>
      )}
      {linkedinConfigured === false && hasProfile && (
        <p className="muted" style={{ marginTop: 4 }}>
          Sem app LinkedIn? Podes criar uma mais tarde em <code>#/config</code> ou publicar em modo
          manual.
        </p>
      )}
    </div>
  );
}