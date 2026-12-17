import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowRight } from "lucide-react";

import { LlmProfileForm, type LlmProfileInfo } from "../components/LlmProfileForm";
import {
  Button,
  Card,
  CheckItem,
  CheckList,
  Notice,
  PageHero,
  SectionHeading,
} from "../components/ui";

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
    <div className="flex flex-col gap-6">
      <PageHero
        kicker="Onboarding"
        title="Primeiros passos"
        body="Cria pelo menos um perfil de IA para poder gerar posts. A chave fica guardada no cofre do Windows, nunca na base de dados. A ligação ao LinkedIn pode ser feita mais tarde."
      />

      {error && <Notice tone="error">Erro: {error}</Notice>}

      <Card>
        <SectionHeading title="Onde é que estás" className="mb-4" />
        <CheckList>
          <CheckItem done={hasProfile}>
            Perfil de IA criado{hasProfile ? "" : " (obrigatório)"}
          </CheckItem>
          <CheckItem done={linkedinConfigured}>
            App LinkedIn configurada (opcional — podes publicar em modo manual sem ela)
          </CheckItem>
        </CheckList>
      </Card>

      <Card>
        <SectionHeading
          kicker="Passo 1"
          title="Criar perfil de IA"
          body="Escolhe o provider — endpoint e nome ficam automáticos. Só precisas do modelo e da chave."
          className="mb-4"
        />
        <LlmProfileForm onSaved={refresh} onError={setError} />
      </Card>

      {hasProfile && (
        <Card>
          <SectionHeading title="Perfis guardados" className="mb-4" />
          <CheckList>
            {profiles.map((p) => (
              <CheckItem key={p.id} done>
                <strong>{p.name}</strong> — {p.provider_kind} · {p.model}
              </CheckItem>
            ))}
          </CheckList>
        </Card>
      )}

      <div className="flex flex-col gap-2">
        <Button
          onClick={onDone}
          disabled={!hasProfile}
          iconRight={<ArrowRight aria-hidden />}
          className="self-start"
        >
          Continuar para os projetos
        </Button>
        {!hasProfile && (
          <p className="text-[14px] text-muted">
            Cria um perfil de IA para desbloquear o resto da app.
          </p>
        )}
        {!linkedinConfigured && hasProfile && (
          <p className="text-[14px] text-muted">
            Sem app LinkedIn? Podes criar uma mais tarde em <code>#/config</code> ou publicar em
            modo manual.
          </p>
        )}
      </div>
    </div>
  );
}