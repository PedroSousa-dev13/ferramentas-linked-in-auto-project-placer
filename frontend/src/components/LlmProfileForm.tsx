import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface LlmProfileInfo {
  id: string;
  name: string;
  provider_kind: string;
  model: string;
}

// Presets: endpoint e nome automáticos (o backend já tem defaults para OpenAI,
// Anthropic e Gemini quando base_url é null). Só o provider "Personalizado"
// pede endpoint ao utilizador. Os modelos são apenas sugestões no placeholder —
// o id real vem sempre do utilizador (ADR-004).
interface Preset {
  id: string;
  label: string;
  kind: "openai_compatible" | "anthropic" | "gemini";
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

export function LlmProfileForm({
  onSaved,
  onError,
}: {
  onSaved: () => void;
  onError: (message: string) => void;
}) {
  const [presetId, setPresetId] = useState("nim");
  const [pName, setPName] = useState("");
  const [pBase, setPBase] = useState("");
  const [pModel, setPModel] = useState("");
  const [pKey, setPKey] = useState("");
  const [busy, setBusy] = useState(false);

  const preset = PRESETS.find((p) => p.id === presetId) ?? PRESETS[0];

  async function saveProfile() {
    setBusy(true);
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
      onSaved();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div>
      <div className="form-row">
        <label className="field">
          Provider
          <select
            className="input"
            value={presetId}
            onChange={(e) => setPresetId(e.target.value)}
          >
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
  );
}