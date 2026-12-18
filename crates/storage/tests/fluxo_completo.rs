//! Teste de ponta a ponta ao nível dos repositórios (F1): projeto → snapshot →
//! geração → rascunho → media → job de publicação, tudo contra SQLite em
//! memória. Valida a cadeia de FKs e o comportamento que a UI assume.

use chrono::Utc;
use domain::{
    AccountStatus, CapturedImage, Draft, DraftState, Generation, LinkedInAccount, MediaKind,
    PostDraft, Project, ProviderKind, PublishJob, PublishMode, PublishReceipt, PublishState,
    RepoReference, Snapshot, Usage, Visibility, new_id,
};
use storage::{
    AccountRepo, GenerationRepo, LlmProfileRepo, MediaRepo, PublishRepo, SqliteProjectRepo,
    SqliteSnapshotRepo,
};

async fn semear() -> (SqliteProjectRepo, SqliteSnapshotRepo) {
    let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
    let project = Project {
        id: new_id(),
        path: "C:/proj/app".into(),
        display_name: "App".into(),
        repo_ref: RepoReference::Remote("https://github.com/user/app".into()),
        created_at: Utc::now(),
        last_indexed_at: None,
        snapshot_hash: None,
    };
    repo.upsert(&project).await.unwrap();
    let snapshots = SqliteSnapshotRepo::from_pool(repo.pool());
    (repo, snapshots)
}

fn snapshot(project_id: uuid::Uuid) -> Snapshot {
    Snapshot {
        id: new_id(),
        project_id,
        hash: "hash123".into(),
        created_at: Utc::now(),
        stack: vec!["Rust".into()],
        run_hints: vec!["cargo run".into()],
        commits_json: "abc1234 commit inicial".into(),
        files: vec![],
    }
}

fn imagem(nome: &str) -> CapturedImage {
    CapturedImage {
        stored_path: format!("media/{nome}.png"),
        sha256: format!("sha-{nome}"),
        width: 1200,
        height: 627,
        bytes: 1000,
    }
}

#[tokio::test]
async fn fluxo_completo_do_projeto_ao_recibo() {
    let (repo, snapshots) = semear().await;
    let project_id = repo.list().await.unwrap()[0].id;

    // 1. Snapshot
    let snap = snapshot(project_id);
    snapshots.save(&snap).await.unwrap();

    // 2. Perfil LLM e geração com rascunho
    let profiles = LlmProfileRepo::from_pool(repo.pool());
    let profile = domain::LlmProfile {
        id: new_id(),
        name: "NIM".into(),
        provider_kind: ProviderKind::OpenAiCompatible,
        base_url: Some("https://integrate.api.nvidia.com/v1".into()),
        model: "modelo".into(),
        key_alias: "llm-nim".into(),
        max_tokens: 2048,
        temperature: 0.4,
        pricing_json: "{}".into(),
    };
    profiles.upsert(&profile).await.unwrap();

    let generations = GenerationRepo::from_pool(repo.pool());
    let generation = Generation {
        id: new_id(),
        snapshot_id: snap.id,
        profile_id: profile.id,
        prompt_name: "linkedin-post-v2".into(),
        prompt_version: 2,
        voice: "técnico".into(),
        language: "pt-pt".into(),
        status: "ok".into(),
        request_json: "{}".into(),
        response_json: Some("{}".into()),
        usage: Usage {
            input_tokens: 100,
            output_tokens: 200,
        },
        cost_estimate: Some(0.01),
        error_json: None,
        created_at: Utc::now(),
    };
    let draft = Draft {
        id: new_id(),
        generation_id: generation.id,
        post: PostDraft {
            hook: "Gancho".into(),
            body: "Corpo do post".into(),
            hashtags: vec!["#rust".into()],
            warnings: vec![],
        },
        status: DraftState::EmRevisao,
        updated_at: Utc::now(),
    };
    let draft_id = draft.id;
    generations
        .save_with_draft(&generation, &draft)
        .await
        .unwrap();

    // 3. Media ligada ao rascunho
    let media = MediaRepo::from_pool(repo.pool());
    media
        .save(&snap.id, &imagem("hero"), MediaKind::Screenshot)
        .await
        .unwrap();
    media.attach_draft(&snap.id, &draft_id).await.unwrap();
    let assets = media.list_for_snapshot(&snap.id).await.unwrap();
    assert!(assets.iter().all(|a| a.draft_id == Some(draft_id)));

    // 4. Conta LinkedIn e job de publicação
    let accounts = AccountRepo::from_pool(repo.pool());
    let account = LinkedInAccount {
        id: new_id(),
        display_name: "Pedro".into(),
        author_urn: "urn:li:person:123".into(),
        token_alias: "linkedin-token-1".into(),
        scopes: vec!["w_member_social".into()],
        expires_at: None,
        status: AccountStatus::Active,
    };
    accounts.upsert(&account).await.unwrap();

    let jobs = PublishRepo::from_pool(repo.pool());
    let mut job = PublishJob {
        id: new_id(),
        draft_id,
        account_id: account.id,
        mode: PublishMode::Api,
        visibility: Visibility::Public,
        idempotency_key: new_id().to_string(),
        status: PublishState::Running,
        attempts: 1,
        browser_consent: false,
        receipt: None,
        error: None,
        created_at: Utc::now(),
    };
    jobs.create(&job).await.unwrap();

    // Sem sucesso ainda: não há recibo que bloqueie nova publicação
    assert!(jobs.succeeded_for_draft(&draft_id).await.unwrap().is_none());

    job.status = PublishState::Succeeded;
    job.receipt = Some(PublishReceipt {
        id: "urn:li:share:123".into(),
        url: Some("https://www.linkedin.com/feed/update/urn:li:share:123".into()),
    });
    jobs.update(&job).await.unwrap();

    let publicado = jobs.succeeded_for_draft(&draft_id).await.unwrap().unwrap();
    assert_eq!(publicado.id, job.id);
    assert_eq!(
        publicado.receipt.as_ref().map(|r| r.id.as_str()),
        Some("urn:li:share:123")
    );

    let recentes = jobs.list_recent(10).await.unwrap();
    assert_eq!(recentes.len(), 1);
    assert_eq!(recentes[0].id, job.id);
}

#[tokio::test]
async fn attach_draft_com_draft_inexistente_falha() {
    let (repo, snapshots) = semear().await;
    let project_id = repo.list().await.unwrap()[0].id;
    let snap = snapshot(project_id);
    snapshots.save(&snap).await.unwrap();

    let media = MediaRepo::from_pool(repo.pool());
    media
        .save(&snap.id, &imagem("x"), MediaKind::Upload)
        .await
        .unwrap();
    // FK para drafts(id): um draft inexistente é rejeitado.
    let resultado = media.attach_draft(&snap.id, &new_id()).await;
    assert!(resultado.is_err());
}
