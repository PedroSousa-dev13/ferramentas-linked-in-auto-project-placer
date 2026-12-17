import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Save } from "lucide-react";

import { Button, Field, Input, Select } from "./ui";

export interface LlmProfileInfo {
  id: string;
  name: string;
  provider_kind: string;
  base_url: string | null;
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

/** Perfil a editar (modo edição); `undefined` = criação. */
interface EditableProfile {
  id: string;
  name: string;
  provider_kind: string;
  base_url: string | null;
  model: string;
}

function presetFor(profile: EditableProfile | undefined): string {
  if (!profile) return "nim";
  if (profile.provider_kind === "anthropic") return "anthropic";
  if (profile.provider_kind === "gemini") return "gemini";
  if (profile.provider_kind === "openai_compatible" && !profile.base_url) return "openai";
  return "custom";
}

export function LlmProfileForm({
  profile,
  onSaved,
  onCancel,
  onError,
}: {
  /** Quando presente, o form edita este perfil em vez de criar um novo. */
  profile?: EditableProfile;
  onSaved: () => void;
  onCancel?: () => void;
  onError: (message: string) => void;
}) {
  const editing = profile !== undefined;
  const [presetId, setPresetId] = useState(() => presetFor(profile));
  const [pName, setPName] = useState(profile?.name ?? "");
  const [pBase, setPBase] = useState(profile?.base_url ?? "");
  const [pModel, setPModel] = useState(profile?.model ?? "");
  const [pKey, setPKey] = useState("");
  const [busy, setBusy] = useState(false);

  const preset = PRESETS.find((p) => p.id === presetId) ?? PRESETS[0];

  async function saveProfile() {
    setBusy(true);
    try {
      if (editing && profile) {
        await invoke("update_llm_profile", {
          profileId: profile.id,
          name: preset.custom ? pName : preset.label,
          providerKind: preset.kind,
          baseUrl: preset.custom ? pBase.trim() || null : preset.baseUrl,
          model: pModel,
          key: pKey, // vazio => mantém a chave atual
        });
      } else {
        await invoke("save_llm_profile", {
          name: preset.custom ? pName : preset.label,
          providerKind: preset.kind,
          baseUrl: preset.custom ? pBase.trim() || null : preset.baseUrl,
          model: pModel,
          key: pKey,
        });
      }
      setPKey("");
      onSaved();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Provider">
          <Select value={presetId} onChange={(e) => setPresetId(e.target.value)}>
            {PRESETS.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </Select>
        </Field>
        {preset.custom && (
          <Field label="Nome">
            <Input value={pName} onChange={(e) => setPName(e.target.value)} placeholder="Ex.: Ollama local" />
          </Field>
        )}
        {preset.custom && (
          <Field label="Endpoint (Base URL)">
            <Input value={pBase} onChange={(e) => setPBase(e.target.value)} placeholder="https://…о?/v1" />
          </Field>
        )}
        <Field label="Modelo">
          <Input value={pModel} onChange={(e) => setPModel(e.target.value)} placeholder={preset.modelHint} />
        </Field>
        <Field label={editing ? "Chave API (deixa vazio para manter)" : "Chave API"} className="sm:col-span-2">
          <Input
            type="password"
            value={pKey}
            onChange={(e) => setPKey(e.target.value)}
            placeholder={editing ? "•••••••• (inalterada)" : preset.kind === "anthropic" ? "sk-ant-…в?" : "nvapi-…о? / sk-…в?"}
          />
        </Field>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          onClick={saveProfile}
          loading={busy}
          disabled={!pModel || (!editing && !pKey) || (preset.custom && (!pName || !pBase.trim()))}
          icon={<Save aria-hidden />}
        >
          {editing ? "Guardar alterações" : "Guardar perfil"}
        </Button>
        {editing && onCancel && (
          <Button variant="ghost" onClick={onCancel}>
            Cancelar
          </Button>
        )}
      </div>
    </div>
  );
}