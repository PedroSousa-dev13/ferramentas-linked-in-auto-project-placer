import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { LlmProfileForm, type LlmProfileInfo } from "../components/LlmProfileForm";

interface LinkedInAccount {
  id: string;
  display_name: string;
  author_urn: string;
  token_alias: string;
  scopes: string[];
  status: string;
}

export function Config() {
  const [profiles, setProfiles] = useState<LlmProfileInfo[]>([]);
  const [configured, setConfigured] = useState(false);
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [apiVersion, setApiVersion] = useState("202512");
  const [accounts, setAccounts] = useState<LinkedInAccount[]>([]);
  const [busy, setBusy] = useState(false);
  const [authBusy, setAuthBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function refresh() {
    try {
      const [profs, status, accs] = await Promise.all([
        invoke<LlmProfileInfo[]>("list_llm_profiles"),
        invoke<boolean>("linkedin_config_status"),
        invoke<LinkedInAccount[]>("list_accounts"),
      ]);
      setProfiles(profs);
      setConfigured(status);
      setAccounts(accs);
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function saveConfig() {
    setBusy(true);
    setError(null);
    try {
      await invoke<void>("save_linkedin_app", { clientId, clientSecret, apiVersion });
      setConfigured(true);
      setClientSecret("");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function connectLinkedIn() {
    setAuthBusy(true);
    setError(null);
    try {
      const url = await invoke<string>("begin_linkedin_auth");
      await openUrl(url);
      await invoke("complete_linkedin_auth");
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setAuthBusy(false);
    }
  }

  return (
    <div>
      <h1>Configuração</h1>
      <p className="muted">
        Perfis de IA, credenciais da app LinkedIn e contas ligadas. Os segredos ficam no cofre do
        Windows, nunca na base de dados.
      </p>

      {error && <div className="banner err">Erro: {error}</div>}

      <div className="card">
        <h2>Perfis de IA</h2>
        {profiles.length > 0 && (
          <ul className="checklist" style={{ marginBottom: 16 }}>
            {profiles.map((p) => (
              <li key={p.id} className="done">
                <span className="mark">✓</span>
                <strong>{p.name}</strong>&nbsp;— {p.provider_kind} · {p.model}
              </li>
            ))}
          </ul>
        )}
        <LlmProfileForm
          onSaved={refresh}
          onError={setError}
        />
      </div>

      <div className="card">
        <h2>
          App LinkedIn{" "}
          <span className={`badge ${configured ? "ok" : "warn"}`}>
            {configured ? "configurada" : "por configurar"}
          </span>
        </h2>
        <div className="form-row">
          <label className="field">
            Client ID
            <input
              className="input"
              value={clientId}
              onChange={(e) => setClientId(e.target.value)}
              placeholder="Client ID da app LinkedIn"
            />
          </label>
          <label className="field">
            Client secret
            <input
              className="input"
              type="password"
              value={clientSecret}
              onChange={(e) => setClientSecret(e.target.value)}
              placeholder="••••••••"
            />
          </label>
          <label className="field">
            Versão da API
            <input
              className="input"
              value={apiVersion}
              onChange={(e) => setApiVersion(e.target.value)}
              placeholder="YYYYMM"
            />
          </label>
          <button
            className="btn"
            onClick={saveConfig}
            disabled={busy || !clientId.trim() || !clientSecret.trim()}
          >
            Guardar config
          </button>
        </div>
      </div>

      <div className="card">
        <h2>Contas ligadas</h2>
        {accounts.length === 0 ? (
          <p className="muted">
            Nenhuma conta ligada. Sem conta podes usar o dry-run ou o modo manual de publicação.
          </p>
        ) : (
          <ul className="checklist" style={{ marginBottom: 16 }}>
            {accounts.map((a) => (
              <li key={a.id} className="done">
                <span className="mark">✓</span>
                <strong>{a.display_name}</strong>&nbsp;— <code>{a.author_urn}</code> ({a.status})
              </li>
            ))}
          </ul>
        )}
        <button
          className="btn"
          onClick={connectLinkedIn}
          disabled={!configured || authBusy || busy}
        >
          {authBusy ? "A aguardar autorização no browser…" : "Ligar conta LinkedIn"}
        </button>
        {!configured && (
          <p className="muted" style={{ marginTop: 8 }}>
            Guarda primeiro as credenciais da app LinkedIn acima.
          </p>
        )}
      </div>
    </div>
  );
}