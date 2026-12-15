//! Tauri app: comandos tipados, sem shell/fs expostos ao frontend.

use std::path::{Path, PathBuf};

use chrono::Utc;
use config::Settings;
use domain::{
    CaptureRequest, Draft, DraftEvent, DraftState, Generation, InclusionPlan, LlmProfile,
    LlmProvider, MediaAsset, MediaCapture, MediaKind, PostDraft, Project, ProjectIndexer,
    ProviderKind, RepoReference, SecretStore, Snapshot, Viewport, new_id, validate_for_review,
};
use git_index::GitIndexer;
use llm::{
    AnthropicProvider, GeminiProvider, GenerationService, OpenAiCompatibleProvider, TEMPLATE_NAME,
    TEMPLATE_VERSION, build_request, estimate_cost,
};
use media::{ScreenshotCapture, process_image};
use storage::{
    GenerationRepo, KeyringSecretStore, LlmProfileRepo, MediaRepo, SqliteProjectRepo,
    SqliteSnapshotRepo,
};
use tauri::{Manager, State};
use uuid::Uuid;

struct AppState {
    repo: SqliteProjectRepo,
    snapshots: SqliteSnapshotRepo,
    profiles: LlmProfileRepo,
    generations: GenerationRepo,
    media: MediaRepo,
    capture: ScreenshotCapture,
    secrets: KeyringSecretStore,
    settings: Settings,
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

#[tauri::command]
async fn capture_screenshots(
    snapshot_id: String,
    run_command: Vec<String>,
    url: String,
    viewport: String,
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
        viewport: parse_viewport(&viewport)?,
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

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.clone()
}

#[tauri::command]
fn data_dir(state: State<'_, AppState>) -> String {
    state.data_dir.to_string_lossy().into_owned()
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_path = dir.join("app.db");
            let repo = SqliteProjectRepo::connect_lazy(&db_path.to_string_lossy())?;
            let pool = repo.pool();
            let settings = Settings::load(&dir.join("config.toml"))?;
            app.manage(AppState {
                snapshots: SqliteSnapshotRepo::from_pool(pool.clone()),
                profiles: LlmProfileRepo::from_pool(pool.clone()),
                generations: GenerationRepo::from_pool(pool.clone()),
                media: MediaRepo::from_pool(pool),
                capture: ScreenshotCapture::new(dir.clone()),
                repo,
                secrets: KeyringSecretStore,
                settings,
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
            capture_screenshots,
            import_media,
            list_media,
            update_media,
            delete_media,
            stop_capture,
            get_settings,
            data_dir
        ])
        .run(tauri::generate_context!())
        .expect("falha ao iniciar a aplicação");
}
