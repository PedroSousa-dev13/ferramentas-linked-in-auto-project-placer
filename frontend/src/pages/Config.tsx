import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Save, Unplug, Pencil, Trash2 } from "lucide-react";

import { LlmProfileForm, type LlmProfileInfo } from "../components/LlmProfileForm";
import {
  Badge,
  Button,
  Card,
  CheckItem,
  CheckList,
  Field,
  Input,
  Notice,
  PageHero,
  SectionHeading,
} from "../components/ui";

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
  const [editing, setEditing] = useState<LlmProfileInfo | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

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

  async function removeProfile(id: string) {
    setBusy(true);
    setError(null);
    try {
      await invoke("delete_llm_profile", { profileId: id });
      setConfirmDeleteId(null);
      setEditing(null);
      await refresh();
    } catch (e) {
      setError(String(e));
      setConfirmDeleteId(null);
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
    <div className="flex flex-col gap-6">
      <PageHero
        kicker="Configuração"
        title="Configuração"
        body="Perfis de IA, credenciais da app LinkedIn e contas ligadas. Os segredos ficam no cofre do Windows, nunca na base de dados."
      />

      {error && <Notice tone="error">Erro: {error}</Notice>}

      <Card>
        <SectionHeading title="Perfis de IA" className="mb-4" />
        {profiles.length > 0 && (
          <ul className="mb-4 flex flex-col gap-2">
            {profiles.map((p) => (
              <li
                key={p.id}
                className="flex flex-wrap items-center gap-2 rounded-[var(--radius-sm)] border-2 border-[var(--color-line)] bg-[#fffaf0] px-3 py-2"
              >
                <strong className="text-[14px]">{p.name}</strong>
                <Badge tone="bun">{p.provider_kind}</Badge>
                <span className="font-mono text-[12px] text-muted">{p.model}</span>
                <div className="ml-auto flex items-center gap-1">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => setEditing(p)}
                    icon={<Pencil aria-hidden />}
                  >
                    Editar
                  </Button>
                  {confirmDeleteId === p.id ? (
                    <>
                      <Button
                        variant="ketchup"
                        size="sm"
                        loading={busy}
                        onClick={() => removeProfile(p.id)}
                        icon={<Trash2 aria-hidden />}
                      >
                        Confirmar
                      </Button>
                      <Button variant="ghost" size="sm" onClick={() => setConfirmDeleteId(null)}>
                        Cancelar
                      </Button>
                    </>
                  ) : (
                    <Button
                      variant="ghost"
                      size="sm"
                      className="text-ketchup"
                      onClick={() => setConfirmDeleteId(p.id)}
                      icon={<Trash2 aria-hidden />}
                    >
                      Remover
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
        {editing ? (
          <div className="flex flex-col gap-3">
            <p className="text-[13px] text-muted">
              A editar <strong>{editing.name}</strong>. Deixa a chave API vazia para manter a atual.
            </p>
            <LlmProfileForm
              profile={editing}
              onSaved={() => {
                setEditing(null);
                refresh();
              }}
              onCancel={() => setEditing(null)}
              onError={setError}
            />
          </div>
        ) : (
          <LlmProfileForm onSaved={refresh} onError={setError} />
        )}
      </Card>

      <Card>
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <h2 className="display text-[clamp(22px,3vw,30px)]">App LinkedIn</h2>
          <Badge tone={configured ? "pickle" : "mustard"}>
            {configured ? "configurada" : "por configurar"}
          </Badge>
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Client ID">
            <Input value={clientId} onChange={(e) => setClientId(e.target.value)} placeholder="Client ID da app LinkedIn" />
          </Field>
          <Field label="Client secret">
            <Input type="password" value={clientSecret} onChange={(e) => setClientSecret(e.target.value)} placeholder="••••••••" />
          </Field>
          <Field label="Versão da API">
            <Input value={apiVersion} onChange={(e) => setApiVersion(e.target.value)} placeholder="YYYYMM" />
          </Field>
        </div>
        <div className="mt-4">
          <Button
            onClick={saveConfig}
            disabled={busy || !clientId.trim() || !clientSecret.trim()}
            loading={busy}
            icon={<Save aria-hidden />}
          >
            Guardar config
          </Button>
        </div>
      </Card>

      <Card>
        <SectionHeading title="Contas ligadas" className="mb-4" />
        {accounts.length === 0 ? (
          <p className="text-muted">
            Nenhuma conta ligada. Sem conta podes usar o dry-run ou o modo manual de publicação.
          </p>
        ) : (
          <CheckList className="mb-4">
            {accounts.map((a) => (
              <CheckItem key={a.id} done>
                <strong>{a.display_name}</strong> — <code>{a.author_urn}</code> ({a.status})
              </CheckItem>
            ))}
          </CheckList>
        )}
        <Button
          onClick={connectLinkedIn}
          disabled={!configured || authBusy || busy}
          loading={authBusy}
          icon={<Unplug aria-hidden />}
        >
          {authBusy ? "A aguardar autorização no browser…" : "Ligar conta LinkedIn"}
        </Button>
        {!configured && (
          <p className="mt-2 text-[14px] text-muted">
            Guarda primeiro as credenciais da app LinkedIn acima.
          </p>
        )}
      </Card>
    </div>
  );
}