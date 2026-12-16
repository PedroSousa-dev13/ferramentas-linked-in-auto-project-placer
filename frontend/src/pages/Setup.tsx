import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LlmProfileForm, type LlmProfileInfo } from "../components/LlmProfileForm";

export function Setup({ onDone }: { onDone: () => void }) {
  const [profiles, setProfiles] = useState<LlmProfileInfo[]>([]);
  const [linkedinConfigured, setLinkedinConfigured] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function refresh() {
    try {
      const [list, configured] = await Promise.all([
        invoke<LlmProfileInfo[]>("list_llm_profiles"),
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
        <LlmProfileForm
          onSaved={refresh}
          onError={setError}
        />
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
      {!linkedinConfigured && hasProfile && (
        <p className="muted" style={{ marginTop: 4 }}>
          Sem app LinkedIn? Podes criar uma mais tarde em <code>#/config</code> ou publicar em modo
          manual.
        </p>
      )}
    </div>
  );
}