import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type ProviderKind = "openai_compatible" | "anthropic" | "gemini";

interface LlmProfile {
  id: string;
  name: string;
  provider_kind: ProviderKind;
  model: string;
}

// Presets: endpoint e nome automáticos (o backend já tem defaults para OpenAI,
// Anthropic e Gemini quando base_url é null). Só o provider "Personalizado"
// pede endpoint ao utilizador. Os modelos são apenas sugestões no placeholder —
// o id real vem sempre do utilizador (ADR-004).
interface Preset {
  id: string;
  label: string;
  kind: ProviderKind;
  baseUrl: string | null;
  custom: boolean;
  modelHint: string;
}

const PRESETS: Preset[] = [
  {
    id: "nim",
    label: "NVIDIA NIM",
    kind: "openai_compatible",
    baseUrl: "https://integrate.api.nvidia.com/v1",
    custom: false,
    modelHint: "meta/llama-3.1-70b-instruct",
  },
  {
    id: "openai",
    label: "OpenAI",
    kind: "openai_compatible",
    baseUrl: null,
    custom: false,
    modelHint: "gpt-4o-mini",
  },
  {
    id: "anthropic",
    label: "Anthropic",
    kind: "anthropic",
    baseUrl: null,
    custom: false,
    modelHint: "claude-sonnet-4-5",
  },
  {
    id: "gemini",
    label: "Gemini",
    kind: "gemini",
    baseUrl: null,
    custom: false,
    modelHint: "gemini-2.0-flash",
  },
  {
    id: "custom",
    label: "Personalizado (OpenAI-compatible)",
    kind: "openai_compatible",
    baseUrl: null,
    custom: true,
    modelHint: "modelo do teu endpoint",
  },
];

export function Setup({ onDone }: { onDone: () => void }) {
  const [profiles, setProfiles] = useState<LlmProfile[]>([]);
  const [linkedinConfigured, setLinkedinConfigured] = useState(false);

  const [presetId, setPresetId] = useState("nim");
  const [pName, setPName] = useState("");
  const [pBase, setPBase] = useState("");
  const [pModel, setPModel] = useState("");
  const [pKey, setPKey] = useState("");

  const preset = PRESETS.find((p) => p.id === presetId) ?? PRESETS[0];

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
        name: preset.custom ? pName : preset.label,
        providerKind: preset.kind,
        baseUrl: preset.custom ? pBase.trim() || null : preset.baseUrl,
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
        <p className="muted" style={{ marginTop: 0 }}>
          Escolhe o provider — endpoint e nome ficam automáticos. Só precisas do modelo e da chave.
        </p>
        <div className="form-row">
          <label className="field">
            Provider
            <select className="input" value={presetId} onChange={(e) => setPresetId(e.target.value)}>
              {PRESETS.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}
                </option>
              ))}
            </select>
          </label>
          {preset.custom && (
            <label className="field">
              Nome
              <input
                className="input"
                value={pName}
                onChange={(e) => setPName(e.target.value)}
                placeholder="Ex.: Ollama local"
              />
            </label>
          )}
          {preset.custom && (
            <label className="field">
              Endpoint (Base URL)
              <input
                className="input"
                value={pBase}
                onChange={(e) => setPBase(e.target.value)}
                placeholder="https://…/v1"
              />
            </label>
          )}
          <label className="field">
            Modelo
            <input
              className="input"
              value={pModel}
              onChange={(e) => setPModel(e.target.value)}
              placeholder={preset.modelHint}
            />
          </label>
          <label className="field">
            Chave API
            <input
              className="input"
              type="password"
              value={pKey}
              onChange={(e) => setPKey(e.target.value)}
              placeholder={preset.kind === "anthropic" ? "sk-ant-…" : "nvapi-… / sk-…"}
            />
          </label>
        </div>
        <div style={{ marginTop: 14 }}>
          <button
            className="btn"
            onClick={saveProfile}
            disabled={busy || !pModel || !pKey || (preset.custom && (!pName || !pBase.trim()))}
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