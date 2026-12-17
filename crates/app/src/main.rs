//! Tauri app: comandos tipados, sem shell/fs expostos ao frontend.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Utc;
use config::Settings;
use domain::{
    AccountStatus, CaptureRequest, Draft, DraftEvent, DraftState, Generation, InclusionPlan,
    LinkedInAccount, LlmProfile, LlmProvider, MediaAsset, MediaCapture, MediaKind, PostDraft,
    Project, ProjectIndexer, ProviderKind, PublishJob, PublishMode, PublishRequest, PublishState,
    Publisher, RepoReference, SecretStore, Snapshot, Viewport, Visibility, confirm_publication,
    new_id, validate_for_review,
};
use git_index::GitIndexer;
use llm::{
    AnthropicProvider, GeminiProvider, GenerationService, OpenAiCompatibleProvider, TEMPLATE_NAME,
    TEMPLATE_VERSION, build_request, estimate_cost,
};
use media::{ScreenshotCapture, process_image};
use publish::{
    LinkedInClient, LinkedInPublisher, PendingAuth, authorization_url, begin_listener,
    exchange_code, fetch_profile, random_token,
};
use storage::{
    AccountRepo, GenerationRepo, KeyringSecretStore, LlmProfileRepo, MediaRepo, PublishRepo,
    SqliteProjectRepo, SqliteSnapshotRepo,
};
use tauri::{Manager, State};
use uuid::Uuid;

struct AppState {
    repo: SqliteProjectRepo,
    snapshots: SqliteSnapshotRepo,
    profiles: LlmProfileRepo,
    generations: GenerationRepo,
    media: MediaRepo,
    accounts: AccountRepo,
    jobs: PublishRepo,
    capture: ScreenshotCapture,
    secrets: KeyringSecretStore,
    settings: Mutex<Settings>,
    pending_auth: Mutex<Option<PendingAuth>>,
    data_dir: PathBuf,
}

async fn ensure_ready(state: &AppState) -> Result<(), String> {
    state
        .repo
        .ensure_migrated()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    ensure_ready(&state).await?;
    state.repo.list().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_project(
    path: String,
    display_name: String,
    repo_ref_kind: String,
    repo_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<Project, String> {
    ensure_ready(&state).await?;

    let canonical = std::fs::canonicalize(&path)
        .map_err(|e| format!("pasta inválida: {e}"))?
        .to_string_lossy()
        .into_owned();

    let repo_ref = match repo_ref_kind.as_str() {
        "remote" => RepoReference::Remote(
            repo_url
                .filter(|u| !u.trim().is_empty())
                .ok_or_else(|| "uma referência remota precisa de URL".to_string())?,
        ),
        "local" => RepoReference::Local,
        _ => RepoReference::None,
    };

    let project = Project {
        id: new_id(),
        path: canonical,
        display_name,
        repo_ref,
        created_at: Utc::now(),
        last_indexed_at: None,
        snapshot_hash: None,
    };

    state
        .repo
        .upsert(&project)
        .await
        .map_err(|e| e.to_string())?;
    Ok(project)
}

#[tauri::command]
async fn index_project(project_id: String, state: State<'_, AppState>) -> Result<Snapshot, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&project_id).map_err(|e| e.to_string())?;
    let project = state
        .repo
        .find_by_id(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "projeto não encontrado".to_string())?;

    let snapshot = GitIndexer::default()
        .index(id, &project.path)
        .await
        .map_err(|e| e.to_string())?;

    state
        .snapshots
        .save(&snapshot)
        .await
        .map_err(|e| e.to_string())?;

    let mut project = project;
    project.last_indexed_at = Some(snapshot.created_at);
    project.snapshot_hash = Some(snapshot.hash.clone());
    state
        .repo
        .upsert(&project)
        .await
        .map_err(|e| e.to_string())?;

    Ok(snapshot)
}

#[tauri::command]
async fn list_snapshots(
    project_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<Snapshot>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&project_id).map_err(|e| e.to_string())?;
    state
        .snapshots
        .list_for_project(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_snapshot(
    snapshot_id: String,
    state: State<'_, AppState>,
) -> Result<Option<Snapshot>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    state.snapshots.get(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_file_inclusion(
    snapshot_id: String,
    path: String,
    included: bool,
    state: State<'_, AppState>,
) -> Result<Snapshot, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    state
        .snapshots
        .set_included(&id, &path, included)
        .await
        .map_err(|e| e.to_string())?;
    state
        .snapshots
        .get(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot não encontrado".to_string())
}

#[tauri::command]
async fn list_llm_profiles(state: State<'_, AppState>) -> Result<Vec<LlmProfile>, String> {
    ensure_ready(&state).await?;
    state.profiles.list().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_llm_profile(
    name: String,
    provider_kind: String,
    base_url: Option<String>,
    model: String,
    key: String,
    state: State<'_, AppState>,
) -> Result<LlmProfile, String> {
    ensure_ready(&state).await?;
    if key.trim().is_empty() {
        return Err("a chave do provider não pode estar vazia".into());
    }
    if model.trim().is_empty() {
        return Err("o modelo não pode estar vazio".into());
    }

    let kind = match provider_kind.as_str() {
        "anthropic" => ProviderKind::Anthropic,
        "gemini" => ProviderKind::Gemini,
        _ => ProviderKind::OpenAiCompatible,
    };
    let id = new_id();
    let key_alias = format!("llm-{id}");
    state
        .secrets
        .put(&key_alias, &key)
        .await
        .map_err(|e| e.to_string())?;

    let profile = LlmProfile {
        id,
        name,
        provider_kind: kind,
        base_url,
        model,
        key_alias,
        max_tokens: 2_048,
        temperature: 0.4,
        pricing_json: "{}".into(),
    };
    state
        .profiles
        .upsert(&profile)
        .await
        .map_err(|e| e.to_string())?;
    Ok(profile)
}

/// Atualiza um perfil existente. A chave só é substituída se for indicada
/// (campo vazio = mantém a atual).
#[tauri::command]
async fn update_llm_profile(
    profile_id: String,
    name: String,
    provider_kind: String,
    base_url: Option<String>,
    model: String,
    key: String,
    state: State<'_, AppState>,
) -> Result<LlmProfile, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&profile_id).map_err(|e| e.to_string())?;
    if model.trim().is_empty() {
        return Err("o modelo não pode estar vazio".into());
    }

    let existing = state
        .profiles
        .get(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "perfil não encontrado".to_string())?;

    let kind = match provider_kind.as_str() {
        "anthropic" => ProviderKind::Anthropic,
        "gemini" => ProviderKind::Gemini,
        _ => ProviderKind::OpenAiCompatible,
    };

    // Chave: se foi indicada uma nova, substitui; senão mantém o alias atual.
    let key_alias = if key.trim().is_empty() {
        existing.key_alias
    } else {
        state
            .secrets
            .put(&existing.key_alias, &key)
            .await
            .map_err(|e| e.to_string())?;
        existing.key_alias
    };

    let profile = LlmProfile {
        id,
        name,
        provider_kind: kind,
        base_url,
        model,
        key_alias,
        max_tokens: existing.max_tokens,
        temperature: existing.temperature,
        pricing_json: existing.pricing_json,
    };
    state
        .profiles
        .upsert(&profile)
        .await
        .map_err(|e| e.to_string())?;
    Ok(profile)
}

/// Remove um perfil e o seu segredo no keyring. Recusa se houver gerações
/// associadas (integridade do histórico).
#[tauri::command]
async fn delete_llm_profile(profile_id: String, state: State<'_, AppState>) -> Result<(), String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&profile_id).map_err(|e| e.to_string())?;

    let profile = state
        .profiles
        .get(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "perfil não encontrado".to_string())?;

    if state
        .profiles
        .has_generations(&id)
        .await
        .map_err(|e| e.to_string())?
    {
        return Err(
            "este provedor tem histórico de gerações e não pode ser removido (o histórico é preservado)"
                .into(),
        );
    }

    state
        .profiles
        .delete(&id)
        .await
        .map_err(|e| e.to_string())?;

    // O segredo só é apagado depois de o perfil desaparecer da BD.
    let _ = state.secrets.delete(&profile.key_alias).await;
    Ok(())
}

fn provider_for(profile: &LlmProfile, key: String) -> Box<dyn LlmProvider> {
    match profile.provider_kind {
        ProviderKind::OpenAiCompatible => Box::new(OpenAiCompatibleProvider::new(
            profile
                .base_url
                .clone()
                .unwrap_or_else(|| "https://api.openai.com/v1".to_owned()),
            profile.model.clone(),
            key,
        )),
        ProviderKind::Anthropic => Box::new(AnthropicProvider::new(
            profile
                .base_url
                .clone()
                .unwrap_or_else(|| "https://api.anthropic.com/v1".to_owned()),
            profile.model.clone(),
            key,
        )),
        ProviderKind::Gemini => Box::new(GeminiProvider::new(
            profile
                .base_url
                .clone()
                .unwrap_or_else(|| "https://generativelanguage.googleapis.com/v1beta".to_owned()),
            profile.model.clone(),
            key,
        )),
    }
}

#[tauri::command]
async fn generate_draft(
    snapshot_id: String,
    profile_id: String,
    voice: String,
    language: String,
    state: State<'_, AppState>,
) -> Result<Draft, String> {
    ensure_ready(&state).await?;
    let snapshot_id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    let profile_id = Uuid::parse_str(&profile_id).map_err(|e| e.to_string())?;

    let snapshot = state
        .snapshots
        .get(&snapshot_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot não encontrado".to_string())?;
    let profile = state
        .profiles
        .get(&profile_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "perfil LLM não encontrado".to_string())?;
    let project = state
        .repo
        .find_by_id(&snapshot.project_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "projeto não encontrado".to_string())?;

    // G1: só os ficheiros confirmados no snapshot saem da máquina.
    let confirmed = InclusionPlan::new(&snapshot)
        .confirm()
        .map_err(|e| e.to_string())?;
    let reference = project.repo_ref.as_post_text(&project.path);
    let request = build_request(
        &snapshot,
        &confirmed,
        &profile,
        &voice,
        &language,
        &project.display_name,
        reference.as_deref(),
    );

    let key = state
        .secrets
        .get(&profile.key_alias)
        .await
        .map_err(|e| e.to_string())?;
    let provider = provider_for(&profile, key);
    let (generated, completion) = GenerationService::default()
        .generate(provider.as_ref(), request.clone())
        .await
        .map_err(|e| e.to_string())?;

    let generation = Generation {
        id: new_id(),
        snapshot_id,
        profile_id,
        prompt_name: TEMPLATE_NAME.to_owned(),
        prompt_version: TEMPLATE_VERSION,
        voice: voice.clone(),
        language: language.clone(),
        status: "ok".into(),
        request_json: serde_json::to_string(&request).map_err(|e| e.to_string())?,
        response_json: Some(completion.text.clone()),
        usage: completion.usage,
        cost_estimate: estimate_cost(&profile, completion.usage),
        error_json: None,
        created_at: Utc::now(),
    };
    let draft = Draft {
        id: new_id(),
        generation_id: generation.id,
        post: generated.into_draft(),
        status: DraftState::EmRevisao,
        updated_at: Utc::now(),
    };

    state
        .generations
        .save_with_draft(&generation, &draft)
        .await
        .map_err(|e| e.to_string())?;
    state
        .media
        .attach_draft(&snapshot_id, &draft.id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(draft)
}

#[tauri::command]
async fn latest_draft(
    snapshot_id: String,
    state: State<'_, AppState>,
) -> Result<Option<Draft>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    state
        .generations
        .latest_draft_for_snapshot(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_draft_text(
    draft_id: String,
    hook: String,
    body: String,
    hashtags: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Draft, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&draft_id).map_err(|e| e.to_string())?;
    let mut draft = state
        .generations
        .get_draft(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "rascunho não encontrado".to_string())?;
    draft.post = PostDraft {
        hook,
        body,
        hashtags,
        warnings: draft.post.warnings,
    };
    draft.status = DraftState::EmRevisao;
    draft.updated_at = Utc::now();
    state
        .generations
        .update_draft(&draft)
        .await
        .map_err(|e| e.to_string())?;
    Ok(draft)
}

async fn draft_context(
    state: &AppState,
    draft_id: &Uuid,
) -> Result<(Draft, Vec<MediaAsset>, RepoReference, String, Uuid), String> {
    let draft = state
        .generations
        .get_draft(draft_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "rascunho não encontrado".to_string())?;
    let generation = state
        .generations
        .get(&draft.generation_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "geração não encontrada".to_string())?;
    let snapshot = state
        .snapshots
        .get(&generation.snapshot_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot não encontrado".to_string())?;
    let project = state
        .repo
        .find_by_id(&snapshot.project_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "projeto não encontrado".to_string())?;
    let media = state
        .media
        .list_for_snapshot(&snapshot.id)
        .await
        .map_err(|e| e.to_string())?;
    Ok((draft, media, project.repo_ref, project.path, snapshot.id))
}

#[tauri::command]
async fn check_draft(draft_id: String, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&draft_id).map_err(|e| e.to_string())?;
    let (draft, media, repo_ref, path, _) = draft_context(&state, &id).await?;
    Ok(validate_for_review(&draft.post, &media, &repo_ref, &path).errors)
}

#[tauri::command]
async fn approve_draft(draft_id: String, state: State<'_, AppState>) -> Result<Draft, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&draft_id).map_err(|e| e.to_string())?;
    let (mut draft, media, repo_ref, path, _) = draft_context(&state, &id).await?;
    let report = validate_for_review(&draft.post, &media, &repo_ref, &path);
    if !report.is_ok() {
        return Err(format!(
            "checklist por concluir:\n- {}",
            report.errors.join("\n- ")
        ));
    }
    draft.status = draft
        .status
        .apply(DraftEvent::Approve)
        .map_err(|e| e.to_string())?;
    draft.updated_at = Utc::now();
    state
        .generations
        .update_draft(&draft)
        .await
        .map_err(|e| e.to_string())?;
    Ok(draft)
}

#[tauri::command]
async fn reopen_draft(draft_id: String, state: State<'_, AppState>) -> Result<Draft, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&draft_id).map_err(|e| e.to_string())?;
    let (mut draft, _, _, _, _) = draft_context(&state, &id).await?;
    draft.status = draft
        .status
        .apply(DraftEvent::Edit)
        .map_err(|e| e.to_string())?;
    draft.updated_at = Utc::now();
    state
        .generations
        .update_draft(&draft)
        .await
        .map_err(|e| e.to_string())?;
    Ok(draft)
}

fn parse_viewport(value: &str) -> Result<Viewport, String> {
    match value {
        "desktop" => Ok(Viewport::Desktop),
        "laptop" => Ok(Viewport::Laptop),
        "mobile" => Ok(Viewport::Mobile),
        _ => Err("viewport inválido".into()),
    }
}

fn parse_viewports(values: Vec<String>) -> Result<Vec<Viewport>, String> {
    let mut out = Vec::new();
    for v in &values {
        out.push(parse_viewport(v)?);
    }
    if out.is_empty() {
        out.push(Viewport::Desktop);
    }
    Ok(out)
}

#[tauri::command]
async fn detect_routes(project_id: String, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&project_id).map_err(|e| e.to_string())?;
    let project = state
        .repo
        .find_by_id(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "projeto não encontrado".to_string())?;
    Ok(git_index::detect_routes(std::path::Path::new(&project.path)))
}

#[tauri::command]
async fn capture_screenshots(
    snapshot_id: String,
    run_command: Vec<String>,
    url: String,
    pages: Vec<String>,
    viewports: Vec<String>,
    timeout_secs: u64,
    state: State<'_, AppState>,
) -> Result<Vec<MediaAsset>, String> {
    ensure_ready(&state).await?;
    let snapshot_id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    let snapshot = state
        .snapshots
        .get(&snapshot_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot não encontrado".to_string())?;
    let project = state
        .repo
        .find_by_id(&snapshot.project_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "projeto não encontrado".to_string())?;

    let request = CaptureRequest {
        run_command,
        working_dir: project.path,
        url,
        pages,
        viewports: parse_viewports(viewports)?,
        timeout_secs,
    };
    let images = state
        .capture
        .capture(request)
        .await
        .map_err(|e| e.to_string())?;

    let mut assets = Vec::new();
    for image in &images {
        assets.push(
            state
                .media
                .save(&snapshot_id, image, MediaKind::Screenshot)
                .await
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(assets)
}

#[tauri::command]
async fn import_media(
    snapshot_id: String,
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<MediaAsset>, String> {
    ensure_ready(&state).await?;
    let snapshot_id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    if state
        .snapshots
        .get(&snapshot_id)
        .await
        .map_err(|e| e.to_string())?
        .is_none()
    {
        return Err("snapshot não encontrado".into());
    }

    let mut assets = Vec::new();
    for path in paths {
        let image = process_image(Path::new(&path), &state.data_dir).map_err(|e| e.to_string())?;
        assets.push(
            state
                .media
                .save(&snapshot_id, &image, MediaKind::Upload)
                .await
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(assets)
}

#[tauri::command]
async fn list_media(
    snapshot_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<MediaAsset>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    state
        .media
        .list_for_snapshot(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_media(
    media_id: String,
    alt_text: String,
    approved: bool,
    is_cover: bool,
    order_index: u32,
    state: State<'_, AppState>,
) -> Result<Vec<MediaAsset>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&media_id).map_err(|e| e.to_string())?;
    let mut asset = state
        .media
        .get(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "imagem não encontrada".to_string())?;
    asset.alt_text = alt_text;
    asset.approved = approved;
    asset.order_index = order_index;
    state
        .media
        .update(&asset)
        .await
        .map_err(|e| e.to_string())?;
    if is_cover {
        state
            .media
            .set_cover(&id)
            .await
            .map_err(|e| e.to_string())?;
    }
    state
        .media
        .list_for_snapshot(&asset.snapshot_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_media(
    media_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<MediaAsset>, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&media_id).map_err(|e| e.to_string())?;
    let asset = state
        .media
        .get(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "imagem não encontrada".to_string())?;
    state.media.delete(&id).await.map_err(|e| e.to_string())?;
    state
        .media
        .list_for_snapshot(&asset.snapshot_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn stop_capture(state: State<'_, AppState>) -> Result<bool, String> {
    let Some(pid) = state.capture.active_pid() else {
        return Ok(false);
    };
    let _ = tokio::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .status()
        .await;
    Ok(true)
}

/// Piloto automático completo: a LLM conduz o projeto até servir (instalar deps,
/// escolher o comando/porta), tira os prints das páginas detectadas e guarda-os.
/// Limite de segurança: 8 passos. Devolve os assets guardados.
#[tauri::command]
async fn capture_with_agent(
    app: tauri::AppHandle,
    snapshot_id: String,
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<MediaAsset>, String> {
    use tauri::Emitter;
    /// Notifica a UI do progresso do agente (barra + lista de passos).
    fn emit_step(app: &tauri::AppHandle, payload: serde_json::Value) {
        let _ = app.emit("agent:step", payload);
    }
    ensure_ready(&state).await?;
    let snapshot_id = Uuid::parse_str(&snapshot_id).map_err(|e| e.to_string())?;
    let profile_id = Uuid::parse_str(&profile_id).map_err(|e| e.to_string())?;

    let snapshot = state
        .snapshots
        .get(&snapshot_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot não encontrado".to_string())?;
    let project = state
        .repo
        .find_by_id(&snapshot.project_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "projeto não encontrado".to_string())?;
    let profile = state
        .profiles
        .get(&profile_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "perfil LLM não encontrado".to_string())?;
    let browser = media::find_browser()
        .ok_or_else(|| "Chrome ou Edge não encontrado no sistema".to_string())?
        .to_string_lossy()
        .into_owned();

    let routes = git_index::detect_routes(Path::new(&project.path));
    // Scripts reais e gestor de pacotes, lidos de disco (o snapshot pode estar velho).
    let script_pairs = git_index::package_scripts(Path::new(&project.path));
    let script_names: Vec<String> = script_pairs.iter().map(|(n, _)| n.clone()).collect();
    let scripts: Vec<String> = script_pairs
        .into_iter()
        .map(|(name, cmd)| format!("{name}: {cmd}"))
        .collect();
    let package_manager = git_index::package_manager(Path::new(&project.path)).to_owned();
    let key = state
        .secrets
        .get(&profile.key_alias)
        .await
        .map_err(|e| e.to_string())?;
    let provider = provider_for(&profile, key);

    let mut last_command: Option<String> = None;
    let mut last_output: Option<String> = None;
    let mut last_error: Option<String> = None;
    let mut base_url: Option<String> = None;
    let mut server: Option<media::DevServer> = None;
    // Trava de segurança global: o agente nunca passa de ~10 minutos no total.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);

    for attempt in 1..=8u32 {
        if std::time::Instant::now() > deadline {
            last_error = Some("tempo limite do agente (10 min) atingido".into());
            break;
        }
        let turn = llm::next_action(
            provider.as_ref(),
            &llm::AgentStep {
                project_name: &project.display_name,
                project_path: &project.path,
                stack: &snapshot.stack,
                run_hints: &snapshot.run_hints,
                scripts: &scripts,
                package_manager: &package_manager,
                routes: &routes,
                attempt,
                last_command: last_command.as_deref(),
                last_output: last_output.as_deref(),
                last_error: last_error.as_deref(),
            },
        )
        .await
        .map_err(|e| e.to_string())?;

        // Validação determinista: a LLM já escolheu `npm run preview` num projeto
        // sem esse script, e o gestor morreu com "Missing script" enquanto a app
        // esperava 60 s por uma porta. Se o comando corre um script que não
        // existe, falha já — e o erro volta à LLM para escolher outro.
        if let Some(script) = script_name_of(&turn.command)
            && !script_names.iter().any(|n| n == script)
        {
            let msg = format!(
                "o script \"{script}\" não existe neste projeto (disponíveis: {})",
                script_names.join(", ")
            );
            last_error = Some(msg.clone());
            last_command = Some(turn.command.join(" "));
            emit_step(
                &app,
                serde_json::json!({
                    "attempt": attempt,
                    "total": 8,
                    "command": turn.command.join(" "),
                    "kind": match turn.kind {
                        llm::CommandKind::Install => "install",
                        llm::CommandKind::Server => "server",
                    },
                    "why": turn.why,
                    "status": "failed",
                    "detail": msg,
                }),
            );
            continue;
        }

        // A UI mostra cada passo assim que a LLM o decide.
        emit_step(
            &app,
            serde_json::json!({
                "attempt": attempt,
                "total": 8,
                "command": turn.command.join(" "),
                "kind": match turn.kind {
                    llm::CommandKind::Install => "install",
                    llm::CommandKind::Server => "server",
                },
                "why": turn.why,
                "status": "running",
            }),
        );

        match turn.action {
            llm::AgentAction::Run => {
                last_error = None;
                last_command = Some(turn.command.join(" "));
                let mut step_ok = true;
                let mut detail = String::new();
                match turn.kind {
                    llm::CommandKind::Install => {
                        match media::run_to_completion(&turn.command, &project.path, 300).await {
                            Ok(out) => {
                                last_output = Some(out);
                                detail = "concluído".into();
                            }
                            Err(e) => {
                                last_error = Some(e.to_string());
                                detail = e.to_string();
                                step_ok = false;
                            }
                        }
                    }
                    llm::CommandKind::Server => {
                        match media::prepare_server(
                            &turn.command,
                            &project.path,
                            &state.data_dir,
                            60,
                        )
                        .await
                        {
                            Ok((srv, url)) => {
                                server = Some(srv);
                                base_url = Some(url.clone());
                                detail = format!("a servir em {url}");
                            }
                            Err(e) => {
                                last_error = Some(e.to_string());
                                last_output = None;
                                detail = e.to_string();
                                step_ok = false;
                            }
                        }
                    }
                }
                emit_step(
                    &app,
                    serde_json::json!({
                        "attempt": attempt,
                        "total": 8,
                        "command": turn.command.join(" "),
                        "kind": match turn.kind {
                            llm::CommandKind::Install => "install",
                            llm::CommandKind::Server => "server",
                        },
                        "why": turn.why,
                        "status": if step_ok { "ok" } else { "failed" },
                        "detail": tail_lines(&detail, 3),
                    }),
                );
                if base_url.is_some() {
                    break;
                }
            }
            llm::AgentAction::Capture => {
                // Só capturamos se o servidor estiver mesmo a correr; a porta
                // indicada pela LLM é apenas um refinamento do URL já detetado.
                if server.is_some() {
                    if let Some(port) = turn.port {
                        base_url = Some(format!("http://localhost:{port}"));
                    }
                    break;
                }
                last_error =
                    Some("agente pediu captura sem servidor pronto — inicia o servidor primeiro".into());
            }
            llm::AgentAction::GiveUp => {
                let msg = format!("agente desistiu: {}", turn.why);
                let _ = app.emit("agent:failed", serde_json::json!({ "message": msg }));
                return Err(msg);
            }
        }
    }

    let url = match base_url {
        Some(u) => u,
        None => {
            if let Some(s) = server {
                s.stop().await.map_err(|e| e.to_string())?;
            }
            let mut msg = "o agente não conseguiu pôr o projeto a servir".to_string();
            if let Some(e) = last_error {
                msg.push_str(&format!(": {e}"));
            }
            let _ = app.emit("agent:failed", serde_json::json!({ "message": msg }));
            return Err(msg);
        }
    };

    let _ = app.emit(
        "agent:capturing",
        serde_json::json!({ "url": url, "pages": routes.len() }),
    );

    let images = match media::screenshot_pages(
        &browser,
        &state.data_dir,
        &url,
        &routes,
        &[Viewport::Desktop],
        60,
    )
    .await
    {
        Ok(images) => images,
        Err(e) => {
            if let Some(s) = server {
                s.stop().await.map_err(|e| e.to_string())?;
            }
            let msg = e.to_string();
            let _ = app.emit("agent:failed", serde_json::json!({ "message": msg }));
            return Err(msg);
        }
    };

    // Deixa o servidor do projeto a correr até termos as imagens guardadas.
    let mut assets = Vec::new();
    for image in &images {
        assets.push(
            state
                .media
                .save(&snapshot_id, image, MediaKind::Screenshot)
                .await
                .map_err(|e| e.to_string())?,
        );
    }
    if let Some(s) = server {
        s.stop().await.map_err(|e| e.to_string())?;
    }

    let _ = app.emit(
        "agent:done",
        serde_json::json!({ "images": assets.len() }),
    );

    Ok(assets)
}

/// Últimas `lines` linhas de um texto, para os detalhes de um passo na UI.
fn tail_lines(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join(" · ")
}

/// Nome do script de um comando `<gestor> run <script>` (npm/bun/pnpm/yarn),
/// se for esse o formato. Devolve `None` para `npx vite`, `bun install`, etc.
fn script_name_of(command: &[String]) -> Option<&str> {
    let prog = command.first()?.as_str();
    let is_manager = matches!(
        prog.rsplit(['/', '\\']).next().unwrap_or(prog).trim_end_matches(".cmd"),
        "npm" | "bun" | "pnpm" | "yarn"
    );
    if is_manager && command.get(1).map(|s| s.as_str()) == Some("run") {
        return command.get(2).map(|s| s.as_str());
    }
    None
}

#[cfg(test)]
mod agent_tests {
    use super::script_name_of;

    fn cmd(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reconhece_script_de_npm_run() {
        assert_eq!(script_name_of(&cmd(&["npm", "run", "dev"])), Some("dev"));
        assert_eq!(
            script_name_of(&cmd(&["bun", "run", "dev", "--host"])),
            Some("dev")
        );
        assert_eq!(
            script_name_of(&cmd(&["C:\\npm.cmd", "run", "build"])),
            Some("build")
        );
    }

    #[test]
    fn ignora_comandos_sem_script() {
        assert_eq!(script_name_of(&cmd(&["bun", "install"])), None);
        assert_eq!(script_name_of(&cmd(&["npx", "vite"])), None);
        assert_eq!(script_name_of(&cmd(&["cargo", "run"])), None);
        assert_eq!(script_name_of(&[]), None);
    }
}

#[tauri::command]
async fn save_linkedin_app(
    client_id: String,
    client_secret: String,
    api_version: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if client_id.trim().is_empty() || client_secret.trim().is_empty() {
        return Err("client_id e client_secret são obrigatórios".into());
    }
    let path = state.data_dir.join("config.toml");
    {
        let mut settings = state.settings.lock().unwrap();
        settings.linkedin_client_id = client_id.trim().to_owned();
        settings.linkedin_api_version = api_version.trim().to_owned();
        settings.save(&path).map_err(|e| e.to_string())?;
    }
    state
        .secrets
        .put("linkedin-client-secret", client_secret.trim())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn linkedin_config_status(state: State<'_, AppState>) -> bool {
    !state.settings.lock().unwrap().linkedin_client_id.is_empty()
}

#[tauri::command]
async fn begin_linkedin_auth(state: State<'_, AppState>) -> Result<String, String> {
    let (client_id, api_version) = {
        let settings = state.settings.lock().unwrap();
        (
            settings.linkedin_client_id.clone(),
            settings.linkedin_api_version.clone(),
        )
    };
    if client_id.is_empty() {
        return Err("configura primeiro o client_id do LinkedIn".into());
    }
    let _ = api_version;

    let (redirect_uri, receiver) = begin_listener().await.map_err(|e| e.to_string())?;
    let verifier = random_token();
    let state_value = random_token();
    let url = authorization_url(&client_id, &redirect_uri, &verifier, &state_value);
    *state.pending_auth.lock().unwrap() = Some(PendingAuth {
        verifier,
        state: state_value,
        redirect_uri,
        receiver,
    });
    Ok(url)
}

#[tauri::command]
async fn complete_linkedin_auth(state: State<'_, AppState>) -> Result<LinkedInAccount, String> {
    let pending = state
        .pending_auth
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| "não há autorização pendente".to_string())?;
    let code = tokio::time::timeout(std::time::Duration::from_secs(180), pending.receiver)
        .await
        .map_err(|_| "a autorização demorou demais".to_string())?
        .map_err(|_| "callback cancelado".to_string())?
        .map_err(|e| e.to_string())?;

    let client_id = state.settings.lock().unwrap().linkedin_client_id.clone();
    let secret = state
        .secrets
        .get("linkedin-client-secret")
        .await
        .map_err(|e| e.to_string())?;
    let token = exchange_code(
        &client_id,
        &secret,
        &code,
        &pending.verifier,
        &pending.redirect_uri,
    )
    .await
    .map_err(|e| e.to_string())?;
    let (display_name, author_urn) = fetch_profile(&token.access_token)
        .await
        .map_err(|e| e.to_string())?;

    let id = new_id();
    let token_alias = format!("linkedin-token-{id}");
    state
        .secrets
        .put(&token_alias, &token.access_token)
        .await
        .map_err(|e| e.to_string())?;
    let account = LinkedInAccount {
        id,
        display_name,
        author_urn,
        token_alias,
        scopes: token
            .scope
            .unwrap_or_else(|| "w_member_social".to_owned())
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        expires_at: None,
        status: AccountStatus::Active,
    };
    state
        .accounts
        .upsert(&account)
        .await
        .map_err(|e| e.to_string())?;
    Ok(account)
}

#[tauri::command]
async fn list_accounts(state: State<'_, AppState>) -> Result<Vec<LinkedInAccount>, String> {
    ensure_ready(&state).await?;
    state.accounts.list().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn dry_run(draft_id: String, state: State<'_, AppState>) -> Result<String, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&draft_id).map_err(|e| e.to_string())?;
    let (draft, media, repo_ref, path, _) = draft_context(&state, &id).await?;
    let reference = repo_ref.as_post_text(&path).unwrap_or_default();
    let refs: Vec<String> = media
        .iter()
        .filter(|m| m.approved)
        .map(|m| format!("[{}] {}", m.alt_text, Path::new(&m.stored_path).display()))
        .collect();
    Ok(format!(
        "=== PRÉ-VISUALIZAÇÃO (não publicado) ===\n\n{}\n\n{}\n\n{}\n\nReferência: {}\nImagens aprovadas:\n{}\n\nModo: PREVIEW",
        draft.post.hook,
        draft.post.body,
        draft.post.hashtags.join(" "),
        if reference.is_empty() {
            "—"
        } else {
            reference.as_str()
        },
        if refs.is_empty() {
            "nenhuma".to_owned()
        } else {
            refs.join("\n")
        }
    ))
}

#[tauri::command]
async fn publish_draft(
    draft_id: String,
    account_id: String,
    mode: String,
    visibility: String,
    browser_consent: bool,
    state: State<'_, AppState>,
) -> Result<PublishJob, String> {
    ensure_ready(&state).await?;
    let draft_id = Uuid::parse_str(&draft_id).map_err(|e| e.to_string())?;
    let account_id = Uuid::parse_str(&account_id).map_err(|e| e.to_string())?;
    let publish_mode = match mode.as_str() {
        "legacy_api" => PublishMode::LegacyApi,
        "browser" => PublishMode::Browser,
        "dry_run" => PublishMode::DryRun,
        _ => PublishMode::Api,
    };
    let vis = if visibility == "CONNECTIONS" {
        Visibility::Connections
    } else {
        Visibility::Public
    };

    let (draft, media, _, _, _) = draft_context(&state, &draft_id).await?;
    confirm_publication(draft.status, publish_mode, browser_consent).map_err(|e| e.to_string())?;
    if state
        .jobs
        .succeeded_for_draft(&draft_id)
        .await
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err("este rascunho já foi publicado; não publiques outra vez".into());
    }
    let account = state
        .accounts
        .get(&account_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "conta não encontrada".to_string())?;

    let text = format!(
        "{}\n\n{}\n\n{}",
        draft.post.hook,
        draft.post.body,
        draft.post.hashtags.join(" ")
    );
    if text.chars().count() > 3_000 {
        return Err("o post ultrapassa 3000 caracteres do LinkedIn".into());
    }
    let approved: Vec<&MediaAsset> = media.iter().filter(|m| m.approved).collect();
    if approved.is_empty() {
        return Err("é necessária pelo menos uma imagem aprovada".into());
    }

    let mut job = PublishJob {
        id: new_id(),
        draft_id,
        account_id,
        mode: publish_mode,
        visibility: vis,
        idempotency_key: Uuid::now_v7().to_string(),
        status: PublishState::Running,
        attempts: 1,
        browser_consent,
        receipt: None,
        error: None,
        created_at: Utc::now(),
    };
    state.jobs.create(&job).await.map_err(|e| e.to_string())?;

    if publish_mode == PublishMode::Browser || publish_mode == PublishMode::DryRun {
        job.status = PublishState::Pending;
        state.jobs.update(&job).await.map_err(|e| e.to_string())?;
        return Ok(job);
    }

    let token = state
        .secrets
        .get(&account.token_alias)
        .await
        .map_err(|e| e.to_string())?;
    let api_version = state.settings.lock().unwrap().linkedin_api_version.clone();
    let publisher = LinkedInPublisher::new(
        LinkedInClient::new(token, api_version),
        account.author_urn.clone(),
        publish_mode == PublishMode::LegacyApi,
    );
    let request = PublishRequest {
        author_urn: account.author_urn,
        text,
        media_paths: approved.iter().map(|m| m.stored_path.clone()).collect(),
        media_alt: approved.iter().map(|m| m.alt_text.clone()).collect(),
        visibility: vis,
    };

    match publisher.publish(request).await {
        Ok(receipt) => {
            job.status = PublishState::Succeeded;
            job.receipt = Some(receipt);
        }
        Err(error) => {
            job.status = PublishState::Failed;
            job.error = Some(error.to_string());
            let _ = state.jobs.update(&job).await;
            return Err(error.to_string());
        }
    }
    state.jobs.update(&job).await.map_err(|e| e.to_string())?;
    Ok(job)
}

#[tauri::command]
async fn mark_manual_published(
    job_id: String,
    url: String,
    state: State<'_, AppState>,
) -> Result<PublishJob, String> {
    ensure_ready(&state).await?;
    let id = Uuid::parse_str(&job_id).map_err(|e| e.to_string())?;
    let mut job = state
        .jobs
        .get(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "job não encontrado".to_string())?;
    if job.mode != PublishMode::Browser {
        return Err("este job não é manual".into());
    }
    job.status = PublishState::Succeeded;
    job.receipt = Some(domain::PublishReceipt {
        id: "manual".to_owned(),
        url: Some(url),
    });
    state.jobs.update(&job).await.map_err(|e| e.to_string())?;
    Ok(job)
}

#[tauri::command]
async fn list_publish_jobs(state: State<'_, AppState>) -> Result<Vec<PublishJob>, String> {
    ensure_ready(&state).await?;
    state.jobs.list_recent(20).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn data_dir(state: State<'_, AppState>) -> String {
    state.data_dir.to_string_lossy().into_owned()
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_path = dir.join("app.db");
            // sqlx 0.9 spawns pool maintenance on creation and requires a current
            // Tokio context; the setup callback runs on the main thread, so enter
            // the Tauri runtime explicitly.
            let repo = tauri::async_runtime::block_on(async {
                SqliteProjectRepo::connect_lazy(&db_path.to_string_lossy())
            })?;
            let pool = repo.pool();
            let settings = Settings::load(&dir.join("config.toml"))?;
            app.manage(AppState {
                snapshots: SqliteSnapshotRepo::from_pool(pool.clone()),
                profiles: LlmProfileRepo::from_pool(pool.clone()),
                generations: GenerationRepo::from_pool(pool.clone()),
                media: MediaRepo::from_pool(pool.clone()),
                accounts: AccountRepo::from_pool(pool.clone()),
                jobs: PublishRepo::from_pool(pool),
                capture: ScreenshotCapture::new(dir.clone()),
                repo,
                secrets: KeyringSecretStore,
                settings: Mutex::new(settings),
                pending_auth: Mutex::new(None),
                data_dir: dir,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_projects,
            add_project,
            index_project,
            list_snapshots,
            get_snapshot,
            set_file_inclusion,
            list_llm_profiles,
            save_llm_profile,
            generate_draft,
            latest_draft,
            update_draft_text,
            check_draft,
            approve_draft,
            reopen_draft,
            detect_routes,
            capture_with_agent,
            capture_screenshots,
            import_media,
            list_media,
            update_media,
            delete_media,
            stop_capture,
            save_llm_profile,
            update_llm_profile,
            delete_llm_profile,
            save_linkedin_app,
            linkedin_config_status,
            begin_linkedin_auth,
            complete_linkedin_auth,
            list_accounts,
            dry_run,
            publish_draft,
            mark_manual_published,
            list_publish_jobs,
            get_settings,
            data_dir
        ])
        .run(tauri::generate_context!())
        .expect("falha ao iniciar a aplicação");
}
