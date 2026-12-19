use chrono::{DateTime, Utc};
use domain::{Draft, DraftState, Generation, LlmProfile, PostDraft, ProviderKind, Usage};
use sqlx::FromRow;
use sqlx::sqlite::SqlitePool;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct LlmProfileRepo {
    pool: SqlitePool,
}

impl LlmProfileRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn upsert(&self, profile: &LlmProfile) -> Result<(), domain::DomainError> {
        sqlx::query(
            "INSERT INTO llm_profiles
                (id, name, provider_kind, base_url, model, key_alias, max_tokens, temperature, pricing_json, config_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, '{}')
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                provider_kind = excluded.provider_kind,
                base_url = excluded.base_url,
                model = excluded.model,
                key_alias = excluded.key_alias,
                max_tokens = excluded.max_tokens,
                temperature = excluded.temperature,
                pricing_json = excluded.pricing_json",
        )
        .bind(profile.id.to_string())
        .bind(&profile.name)
        .bind(profile.provider_kind.as_str())
        .bind(&profile.base_url)
        .bind(&profile.model)
        .bind(&profile.key_alias)
        .bind(profile.max_tokens as i64)
        .bind(profile.temperature as f64)
        .bind(&profile.pricing_json)
        .execute(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn list(&self) -> Result<Vec<LlmProfile>, domain::DomainError> {
        let rows = sqlx::query_as::<_, ProfileRow>(
            "SELECT id, name, provider_kind, base_url, model, key_alias, max_tokens,
                    temperature, pricing_json
             FROM llm_profiles ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        rows.into_iter().map(ProfileRow::into_profile).collect()
    }

    pub async fn get(&self, id: &Uuid) -> Result<Option<LlmProfile>, domain::DomainError> {
        let row = sqlx::query_as::<_, ProfileRow>(
            "SELECT id, name, provider_kind, base_url, model, key_alias, max_tokens,
                    temperature, pricing_json
             FROM llm_profiles WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        row.map(ProfileRow::into_profile).transpose()
    }

    /// `true` se existirem gerações associadas (bloqueia a remoção para não
    /// violar a FK `generations.profile_id`).
    pub async fn has_generations(&self, id: &Uuid) -> Result<bool, domain::DomainError> {
        let row = sqlx::query_as::<_, ExistsRow>(
            "SELECT EXISTS(SELECT 1 FROM generations WHERE profile_id = ?1) AS found",
        )
        .bind(id.to_string())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        Ok(row.found)
    }

    /// Remove o perfil. Devolve `false` se não existir.
    pub async fn delete(&self, id: &Uuid) -> Result<bool, domain::DomainError> {
        let result = sqlx::query("DELETE FROM llm_profiles WHERE id = ?1")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        Ok(result.rows_affected() > 0)
    }
}

#[derive(Debug, Clone)]
pub struct GenerationRepo {
    pool: SqlitePool,
}

impl GenerationRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn save_with_draft(
        &self,
        generation: &Generation,
        draft: &Draft,
    ) -> Result<(), domain::DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| domain::DomainError::Storage(e.to_string()))?;

        sqlx::query(
            "INSERT INTO generations
                (id, snapshot_id, profile_id, prompt_name, prompt_version, voice, language,
                 status, request_json, response_json, input_tokens, output_tokens,
                 cost_estimate, error_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        )
        .bind(generation.id.to_string())
        .bind(generation.snapshot_id.to_string())
        .bind(generation.profile_id.to_string())
        .bind(&generation.prompt_name)
        .bind(generation.prompt_version as i64)
        .bind(&generation.voice)
        .bind(&generation.language)
        .bind(&generation.status)
        .bind(&generation.request_json)
        .bind(&generation.response_json)
        .bind(generation.usage.input_tokens as i64)
        .bind(generation.usage.output_tokens as i64)
        .bind(generation.cost_estimate)
        .bind(&generation.error_json)
        .bind(generation.created_at.to_rfc3339())
        .execute(&mut *tx)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;

        sqlx::query(
            "INSERT INTO drafts
                (id, generation_id, hook, body, hashtags_json, warnings_json, status, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(draft.id.to_string())
        .bind(generation.id.to_string())
        .bind(&draft.post.hook)
        .bind(&draft.post.body)
        .bind(json_array(&draft.post.hashtags))
        .bind(json_array(&draft.post.warnings))
        .bind(status_str(draft.status))
        .bind(draft.updated_at.to_rfc3339())
        .execute(&mut *tx)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;

        tx.commit()
            .await
            .map_err(|e| domain::DomainError::Storage(e.to_string()))
    }

    pub async fn list_for_snapshot(
        &self,
        snapshot_id: &Uuid,
    ) -> Result<Vec<Generation>, domain::DomainError> {
        let rows = sqlx::query_as::<_, GenerationRow>(
            "SELECT id, snapshot_id, profile_id, prompt_name, prompt_version, voice, language,
                    status, request_json, response_json, input_tokens, output_tokens,
                    cost_estimate, error_json, created_at
             FROM generations WHERE snapshot_id = ?1 ORDER BY created_at DESC",
        )
        .bind(snapshot_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        rows.into_iter()
            .map(GenerationRow::into_generation)
            .collect()
    }

    pub async fn get(&self, id: &Uuid) -> Result<Option<Generation>, domain::DomainError> {
        let row = sqlx::query_as::<_, GenerationRow>(
            "SELECT id, snapshot_id, profile_id, prompt_name, prompt_version, voice, language,
                    status, request_json, response_json, input_tokens, output_tokens,
                    cost_estimate, error_json, created_at
             FROM generations WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        row.map(GenerationRow::into_generation).transpose()
    }

    pub async fn get_draft(&self, id: &Uuid) -> Result<Option<Draft>, domain::DomainError> {
        let row = sqlx::query_as::<_, DraftRow>(
            "SELECT id, generation_id, hook, body, hashtags_json, warnings_json, status, updated_at
             FROM drafts WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        row.map(DraftRow::into_draft).transpose()
    }

    pub async fn latest_draft_for_snapshot(
        &self,
        snapshot_id: &Uuid,
    ) -> Result<Option<Draft>, domain::DomainError> {
        let row = sqlx::query_as::<_, DraftRow>(
            "SELECT d.id, d.generation_id, d.hook, d.body, d.hashtags_json, d.warnings_json,
                    d.status, d.updated_at
             FROM drafts d
             JOIN generations g ON g.id = d.generation_id
             WHERE g.snapshot_id = ?1
             ORDER BY d.updated_at DESC LIMIT 1",
        )
        .bind(snapshot_id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        row.map(DraftRow::into_draft).transpose()
    }

    pub async fn update_draft(&self, draft: &Draft) -> Result<(), domain::DomainError> {
        sqlx::query(
            "UPDATE drafts SET hook = ?2, body = ?3, hashtags_json = ?4,
                    warnings_json = ?5, status = ?6, updated_at = ?7
             WHERE id = ?1",
        )
        .bind(draft.id.to_string())
        .bind(&draft.post.hook)
        .bind(&draft.post.body)
        .bind(json_array(&draft.post.hashtags))
        .bind(json_array(&draft.post.warnings))
        .bind(status_str(draft.status))
        .bind(draft.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| domain::DomainError::Storage(e.to_string()))?;
        Ok(())
    }
}

fn status_str(status: DraftState) -> &'static str {
    match status {
        DraftState::Gerando => "gerando",
        DraftState::EmRevisao => "em_revisao",
        DraftState::Aprovado => "aprovado",
        DraftState::APublicar => "a_publicar",
        DraftState::Publicado => "publicado",
        DraftState::FalhaGeracao => "falha_geracao",
        DraftState::FalhaPublicacao => "falha_publicacao",
        DraftState::AguardandoFallback => "aguardando_fallback",
        DraftState::Arquivado => "arquivado",
    }
}

fn parse_status(value: &str) -> DraftState {
    match value {
        "gerando" => DraftState::Gerando,
        "aprovado" => DraftState::Aprovado,
        "a_publicar" => DraftState::APublicar,
        "publicado" => DraftState::Publicado,
        "falha_geracao" => DraftState::FalhaGeracao,
        "falha_publicacao" => DraftState::FalhaPublicacao,
        "aguardando_fallback" => DraftState::AguardandoFallback,
        "arquivado" => DraftState::Arquivado,
        _ => DraftState::EmRevisao,
    }
}

fn parse_provider(value: &str) -> ProviderKind {
    match value {
        "anthropic" => ProviderKind::Anthropic,
        "gemini" => ProviderKind::Gemini,
        _ => ProviderKind::OpenAiCompatible,
    }
}

fn parse_array(value: &str) -> Vec<String> {
    serde_json::from_str(value).unwrap_or_default()
}

fn json_array(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_owned())
}

fn parse_uuid(value: &str) -> Result<Uuid, domain::DomainError> {
    Uuid::parse_str(value).map_err(|e| domain::DomainError::Storage(e.to_string()))
}

fn parse_date(value: &str) -> Result<DateTime<Utc>, domain::DomainError> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| domain::DomainError::Storage(e.to_string()))
}

#[derive(Debug, FromRow)]
struct ProfileRow {
    id: String,
    name: String,
    provider_kind: String,
    base_url: Option<String>,
    model: String,
    key_alias: String,
    max_tokens: i64,
    temperature: f64,
    pricing_json: String,
}

#[derive(Debug, FromRow)]
struct ExistsRow {
    found: bool,
}

impl ProfileRow {
    fn into_profile(self) -> Result<LlmProfile, domain::DomainError> {
        Ok(LlmProfile {
            id: parse_uuid(&self.id)?,
            name: self.name,
            provider_kind: parse_provider(&self.provider_kind),
            base_url: self.base_url,
            model: self.model,
            key_alias: self.key_alias,
            max_tokens: self.max_tokens as u32,
            temperature: self.temperature as f32,
            pricing_json: self.pricing_json,
        })
    }
}

#[derive(Debug, FromRow)]
struct GenerationRow {
    id: String,
    snapshot_id: String,
    profile_id: String,
    prompt_name: String,
    prompt_version: i64,
    voice: String,
    language: String,
    status: String,
    request_json: String,
    response_json: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cost_estimate: Option<f64>,
    error_json: Option<String>,
    created_at: String,
}

impl GenerationRow {
    fn into_generation(self) -> Result<Generation, domain::DomainError> {
        Ok(Generation {
            id: parse_uuid(&self.id)?,
            snapshot_id: parse_uuid(&self.snapshot_id)?,
            profile_id: parse_uuid(&self.profile_id)?,
            prompt_name: self.prompt_name,
            prompt_version: self.prompt_version as u32,
            voice: self.voice,
            language: self.language,
            status: self.status,
            request_json: self.request_json,
            response_json: self.response_json,
            usage: Usage {
                input_tokens: self.input_tokens as u64,
                output_tokens: self.output_tokens as u64,
            },
            cost_estimate: self.cost_estimate,
            error_json: self.error_json,
            created_at: parse_date(&self.created_at)?,
        })
    }
}

#[derive(Debug, FromRow)]
struct DraftRow {
    id: String,
    generation_id: String,
    hook: String,
    body: String,
    hashtags_json: String,
    warnings_json: String,
    status: String,
    updated_at: String,
}

impl DraftRow {
    fn into_draft(self) -> Result<Draft, domain::DomainError> {
        Ok(Draft {
            id: parse_uuid(&self.id)?,
            generation_id: parse_uuid(&self.generation_id)?,
            post: PostDraft {
                hook: self.hook,
                body: self.body,
                hashtags: parse_array(&self.hashtags_json),
                warnings: parse_array(&self.warnings_json),
            },
            status: parse_status(&self.status),
            updated_at: parse_date(&self.updated_at)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SqliteProjectRepo, SqliteSnapshotRepo};
    use domain::{Project, RepoReference, Snapshot, new_id};

    #[tokio::test]
    async fn perfis_sao_gravados_e_listados() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let profiles = LlmProfileRepo::from_pool(repo.pool());
        let profile = LlmProfile {
            id: new_id(),
            name: "NVIDIA NIM".into(),
            provider_kind: ProviderKind::OpenAiCompatible,
            base_url: Some("https://integrate.api.nvidia.com/v1".into()),
            model: "modelo".into(),
            key_alias: "llm-nim".into(),
            max_tokens: 2048,
            temperature: 0.4,
            pricing_json: "{\"input\":0.01,\"output\":0.02}".into(),
        };
        profiles.upsert(&profile).await.unwrap();
        let list = profiles.list().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key_alias, "llm-nim");
        assert_eq!(list[0].provider_kind, ProviderKind::OpenAiCompatible);
    }

    #[tokio::test]
    async fn perfil_pode_ser_removido_e_atualizado() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let profiles = LlmProfileRepo::from_pool(repo.pool());
        let id = new_id();
        let profile = LlmProfile {
            id,
            name: "A".into(),
            provider_kind: ProviderKind::Gemini,
            base_url: None,
            model: "m1".into(),
            key_alias: "k".into(),
            max_tokens: 1024,
            temperature: 0.4,
            pricing_json: "{}".into(),
        };
        profiles.upsert(&profile).await.unwrap();

        // Atualizar: upsert com o mesmo id substitui os campos.
        let edited = LlmProfile {
            name: "A (editado)".into(),
            model: "m2".into(),
            ..profile.clone()
        };
        profiles.upsert(&edited).await.unwrap();
        let got = profiles.get(&id).await.unwrap().unwrap();
        assert_eq!(got.name, "A (editado)");
        assert_eq!(got.model, "m2");

        // Sem gerações associadas, a remoção é permitida.
        assert!(!profiles.has_generations(&id).await.unwrap());
        assert!(profiles.delete(&id).await.unwrap());
        assert!(profiles.get(&id).await.unwrap().is_none());
        // Remover de novo devolve false.
        assert!(!profiles.delete(&id).await.unwrap());
    }

    async fn semeia_snapshot_e_perfil(repo: &SqliteProjectRepo) -> (Snapshot, LlmProfile) {
        let project = Project {
            id: new_id(),
            path: "C:/proj/app".into(),
            display_name: "App".into(),
            repo_ref: RepoReference::Local,
            created_at: Utc::now(),
            last_indexed_at: None,
            snapshot_hash: None,
        };
        repo.upsert(&project).await.unwrap();
        let snapshot = Snapshot {
            id: new_id(),
            project_id: project.id,
            hash: "abc".into(),
            created_at: Utc::now(),
            stack: vec![],
            run_hints: vec![],
            commits_json: String::new(),
            files: vec![],
        };
        crate::SqliteSnapshotRepo::from_pool(repo.pool())
            .save(&snapshot)
            .await
            .unwrap();
        let profile = LlmProfile {
            id: new_id(),
            name: "p".into(),
            provider_kind: ProviderKind::Gemini,
            base_url: None,
            model: "m".into(),
            key_alias: "a".into(),
            max_tokens: 1024,
            temperature: 0.4,
            pricing_json: "{}".into(),
        };
        LlmProfileRepo::from_pool(repo.pool())
            .upsert(&profile)
            .await
            .unwrap();
        (snapshot, profile)
    }

    fn geracao_para(snapshot: &Snapshot, profile: &LlmProfile) -> Generation {
        Generation {
            id: new_id(),
            snapshot_id: snapshot.id,
            profile_id: profile.id,
            prompt_name: "linkedin-post-v2".into(),
            prompt_version: 2,
            voice: "técnico".into(),
            language: "pt-pt".into(),
            status: "ok".into(),
            request_json: "{}".into(),
            response_json: Some("{}".into()),
            usage: Usage {
                input_tokens: 10,
                output_tokens: 20,
            },
            cost_estimate: Some(0.001),
            error_json: None,
            created_at: Utc::now(),
        }
    }

    fn rascunho(generation_id: uuid::Uuid) -> Draft {
        Draft {
            id: new_id(),
            generation_id,
            post: PostDraft {
                hook: "Gancho".into(),
                body: "Corpo".into(),
                hashtags: vec!["#rust".into()],
                warnings: vec![],
            },
            status: DraftState::EmRevisao,
            updated_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn rascunho_atualiza_e_estado_persiste() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let (snapshot, profile) = semeia_snapshot_e_perfil(&repo).await;
        let generations = GenerationRepo::from_pool(repo.pool());

        let generation = geracao_para(&snapshot, &profile);
        let draft = rascunho(generation.id);
        let draft_id = draft.id;
        generations
            .save_with_draft(&generation, &draft)
            .await
            .unwrap();

        let mut edited = generations.get_draft(&draft_id).await.unwrap().unwrap();
        edited.post.hook = "Novo gancho".into();
        edited.status = DraftState::Aprovado;
        edited.updated_at = Utc::now();
        generations.update_draft(&edited).await.unwrap();

        let loaded = generations.get_draft(&draft_id).await.unwrap().unwrap();
        assert_eq!(loaded.post.hook, "Novo gancho");
        assert_eq!(loaded.status, DraftState::Aprovado);

        let latest = generations
            .latest_draft_for_snapshot(&snapshot.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(latest.id, draft_id);
    }

    #[tokio::test]
    async fn has_generations_deteteta_geracoes_associadas() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let (snapshot, profile) = semeia_snapshot_e_perfil(&repo).await;
        let profiles = LlmProfileRepo::from_pool(repo.pool());
        assert!(!profiles.has_generations(&profile.id).await.unwrap());

        let generations = GenerationRepo::from_pool(repo.pool());
        let generation = geracao_para(&snapshot, &profile);
        let draft = rascunho(generation.id);
        generations
            .save_with_draft(&generation, &draft)
            .await
            .unwrap();
        assert!(profiles.has_generations(&profile.id).await.unwrap());
    }

    #[tokio::test]
    async fn list_for_snapshot_devolve_mais_recente_primeiro() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let (snapshot, profile) = semeia_snapshot_e_perfil(&repo).await;
        let generations = GenerationRepo::from_pool(repo.pool());

        for offset in [0i64, 10, 5] {
            let mut generation = geracao_para(&snapshot, &profile);
            generation.created_at = Utc::now() + chrono::Duration::seconds(offset);
            let draft = rascunho(generation.id);
            generations
                .save_with_draft(&generation, &draft)
                .await
                .unwrap();
        }
        let list = generations.list_for_snapshot(&snapshot.id).await.unwrap();
        assert_eq!(list.len(), 3);
        assert!(list[0].created_at >= list[1].created_at);
        assert!(list[1].created_at >= list[2].created_at);
    }

    #[tokio::test]
    async fn geracao_e_rascunho_sao_atomicos() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let project = Project {
            id: new_id(),
            path: "C:/proj/app".into(),
            display_name: "App".into(),
            repo_ref: RepoReference::Local,
            created_at: Utc::now(),
            last_indexed_at: None,
            snapshot_hash: None,
        };
        repo.upsert(&project).await.unwrap();

        let snapshot = Snapshot {
            id: new_id(),
            project_id: project.id,
            hash: "abc".into(),
            created_at: Utc::now(),
            stack: vec![],
            run_hints: vec![],
            commits_json: String::new(),
            files: vec![],
        };
        SqliteSnapshotRepo::from_pool(repo.pool())
            .save(&snapshot)
            .await
            .unwrap();

        let profile = LlmProfile {
            id: new_id(),
            name: "p".into(),
            provider_kind: ProviderKind::Gemini,
            base_url: None,
            model: "m".into(),
            key_alias: "a".into(),
            max_tokens: 1024,
            temperature: 0.4,
            pricing_json: "{}".into(),
        };
        LlmProfileRepo::from_pool(repo.pool())
            .upsert(&profile)
            .await
            .unwrap();

        let generation = Generation {
            id: new_id(),
            snapshot_id: snapshot.id,
            profile_id: profile.id,
            prompt_name: "linkedin-post-v1".into(),
            prompt_version: 1,
            voice: "técnico".into(),
            language: "pt-pt".into(),
            status: "ok".into(),
            request_json: "{}".into(),
            response_json: Some("{}".into()),
            usage: Usage {
                input_tokens: 10,
                output_tokens: 20,
            },
            cost_estimate: Some(0.001),
            error_json: None,
            created_at: Utc::now(),
        };
        let draft = Draft {
            id: new_id(),
            generation_id: generation.id,
            post: PostDraft {
                hook: "Título".into(),
                body: "Corpo".into(),
                hashtags: vec!["#rust".into()],
                warnings: vec![],
            },
            status: DraftState::EmRevisao,
            updated_at: Utc::now(),
        };

        let generations = GenerationRepo::from_pool(repo.pool());
        generations
            .save_with_draft(&generation, &draft)
            .await
            .unwrap();
        let latest = generations
            .latest_draft_for_snapshot(&snapshot.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(latest.post.hook, "Título");
        assert_eq!(latest.status, DraftState::EmRevisao);

        let list = generations.list_for_snapshot(&snapshot.id).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].usage.output_tokens, 20);
    }
}
