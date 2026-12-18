use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type ProjectId = Uuid;
pub type SnapshotId = Uuid;
pub type MediaId = Uuid;

/// UUIDv7: ordenável por tempo, estável como texto.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

/// Referência ao projeto que vai para o post (ADR-014, Q-03).
/// `Remote` exige URL confirmada pelo utilizador; `Local` nunca gera link público.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoReference {
    Remote(String),
    Local,
    None,
}

impl RepoReference {
    pub fn as_post_text(&self, local_path: &str) -> Option<String> {
        match self {
            Self::Remote(url) if !url.trim().is_empty() => Some(url.trim().to_owned()),
            Self::Remote(_) => None,
            Self::Local => Some(format!(
                "projeto local: {}",
                Path::new(local_path).display()
            )),
            Self::None => None,
        }
    }

    pub fn needs_url(&self) -> bool {
        matches!(self, Self::Remote(url) if url.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub path: String,
    pub display_name: String,
    pub repo_ref: RepoReference,
    pub created_at: DateTime<Utc>,
    pub last_indexed_at: Option<DateTime<Utc>>,
    pub snapshot_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub language: Option<String>,
    pub size_bytes: u64,
    pub excerpt: Option<String>,
    pub rank: i32,
    pub included: bool,
    pub blocked: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: SnapshotId,
    pub project_id: ProjectId,
    pub hash: String,
    pub created_at: DateTime<Utc>,
    pub stack: Vec<String>,
    pub run_hints: Vec<String>,
    pub commits_json: String,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderKind {
    /// OpenAI-compatible: NVIDIA NIM, OpenAI, DeepSeek, Together, Ollama...
    OpenAiCompatible,
    Anthropic,
    Gemini,
}

impl ProviderKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenAiCompatible => "openai_compatible",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LlmProfile {
    pub id: Uuid,
    pub name: String,
    pub provider_kind: ProviderKind,
    pub base_url: Option<String>,
    pub model: String,
    /// Alias no keyring; a chave nunca entra na DB.
    pub key_alias: String,
    pub max_tokens: u32,
    pub temperature: f32,
    /// `{ "input": usd_por_1k, "output": usd_por_1k }`
    pub pricing_json: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

/// Aceita um campo que o LLM pode devolver como string isolada ou como array
/// (evita "invalid type: string ..., expected a sequence").
fn one_or_many<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(s) => vec![s],
        OneOrMany::Many(v) => v,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneratedPost {
    pub hook: String,
    pub body: String,
    #[serde(default, deserialize_with = "one_or_many")]
    pub hashtags: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    pub suggested_alt_text: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    pub warnings: Vec<String>,
}

impl GeneratedPost {
    pub fn into_draft(self) -> PostDraft {
        PostDraft {
            hook: self.hook,
            body: self.body,
            hashtags: self.hashtags,
            warnings: self.warnings,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub id: Uuid,
    pub generation_id: Uuid,
    pub post: PostDraft,
    pub status: crate::workflow::DraftState,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Generation {
    pub id: Uuid,
    pub snapshot_id: SnapshotId,
    pub profile_id: Uuid,
    pub prompt_name: String,
    pub prompt_version: u32,
    pub voice: String,
    pub language: String,
    pub status: String,
    pub request_json: String,
    pub response_json: Option<String>,
    pub usage: Usage,
    pub cost_estimate: Option<f64>,
    pub error_json: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Gate G1: o utilizador decide quais ficheiros saem da máquina.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InclusionPlan {
    pub files: Vec<FileEntry>,
}

impl InclusionPlan {
    pub fn new(snapshot: &Snapshot) -> Self {
        Self {
            files: snapshot.files.clone(),
        }
    }

    pub fn set_included(&mut self, path: &str, included: bool) -> Result<(), crate::DomainError> {
        let file = self
            .files
            .iter_mut()
            .find(|f| f.path == path)
            .ok_or_else(|| crate::DomainError::Storage(format!("ficheiro desconhecido: {path}")))?;

        if included && file.blocked {
            return Err(crate::DomainError::BlockedFile(path.to_owned()));
        }
        file.included = included;
        Ok(())
    }

    /// Consome o plano e devolve um valor que só existe após confirmação.
    pub fn confirm(self) -> Result<ConfirmedInclusion, crate::DomainError> {
        let files: Vec<FileEntry> = self
            .files
            .into_iter()
            .filter(|f| f.included && !f.blocked)
            .collect();

        if files.is_empty() {
            return Err(crate::DomainError::EmptyInclusion);
        }
        Ok(ConfirmedInclusion { files })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedInclusion {
    pub files: Vec<FileEntry>,
}

impl ConfirmedInclusion {
    pub fn estimated_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostDraft {
    pub hook: String,
    pub body: String,
    pub hashtags: Vec<String>,
    pub warnings: Vec<String>,
}

impl PostDraft {
    /// Gate G3 (parte textual). A validação de imagens é feita no workflow.
    pub fn validate(&self) -> ValidationReport {
        let mut errors = Vec::new();

        if self.hook.trim().is_empty() {
            errors.push("o gancho não pode estar vazio".to_owned());
        }
        if self.body.trim().is_empty() {
            errors.push("o corpo não pode estar vazio".to_owned());
        }
        if self.hook.chars().count() > 300 {
            errors.push("o gancho ultrapassa 300 caracteres".to_owned());
        }
        if self.body.chars().count() > 3000 {
            errors.push("o corpo ultrapassa 3000 caracteres".to_owned());
        }
        if self.hashtags.len() > 10 {
            errors.push("máximo de 10 hashtags".to_owned());
        }
        if self
            .hashtags
            .iter()
            .any(|tag| !tag.starts_with('#') || tag.len() < 2)
        {
            errors.push("hashtags devem começar por '#'".to_owned());
        }
        if self.body.contains("{{") || self.body.contains("}}") {
            errors.push("o corpo contém marcadores de template por preencher".to_owned());
        }

        ValidationReport { errors }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    pub errors: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Screenshot,
    Upload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Viewport {
    Desktop,
    Laptop,
    Mobile,
}

impl Viewport {
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Desktop => (1440, 900),
            Self::Laptop => (1280, 800),
            Self::Mobile => (390, 844),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Laptop => "laptop",
            Self::Mobile => "mobile",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRequest {
    /// Lista de argumentos: nunca se usa `shell: true` (ADR-008 / G2).
    pub run_command: Vec<String>,
    pub working_dir: String,
    /// URL base. Vazia => a app deteta a porta de dev automaticamente.
    pub url: String,
    /// Páginas/rotas a captar (ex.: ["/", "/about"]); "" ou "/" = home.
    pub pages: Vec<String>,
    /// Um ou mais viewports capturados por página (ADR-008/G2).
    pub viewports: Vec<Viewport>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapturedImage {
    pub stored_path: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: MediaId,
    pub snapshot_id: SnapshotId,
    pub draft_id: Option<Uuid>,
    pub kind: MediaKind,
    pub stored_path: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub alt_text: String,
    pub is_cover: bool,
    pub order_index: u32,
    pub approved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostEstimate {
    pub amount_usd: f64,
    pub estimated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub system: String,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub text: String,
    pub usage: Usage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishReceipt {
    pub id: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountStatus {
    Active,
    Expired,
    Disconnected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedInAccount {
    pub id: Uuid,
    pub display_name: String,
    pub author_urn: String,
    pub token_alias: String,
    pub scopes: Vec<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub status: AccountStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishJob {
    pub id: Uuid,
    pub draft_id: Uuid,
    pub account_id: Uuid,
    pub mode: crate::workflow::PublishMode,
    pub visibility: crate::workflow::Visibility,
    pub idempotency_key: String,
    pub status: crate::workflow::PublishState,
    pub attempts: u32,
    pub browser_consent: bool,
    pub receipt: Option<PublishReceipt>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn file(path: &str, blocked: bool, included: bool) -> FileEntry {
        FileEntry {
            path: path.to_owned(),
            language: Some("rust".to_owned()),
            size_bytes: 100,
            excerpt: None,
            rank: 1,
            included,
            blocked,
            reason: None,
        }
    }

    #[test]
    fn g1_confirmacao_recusa_ficheiro_bloqueado() {
        let mut plan = InclusionPlan {
            files: vec![file("src/main.rs", false, true), file(".env", true, false)],
        };
        assert!(matches!(
            plan.set_included(".env", true),
            Err(crate::DomainError::BlockedFile(_))
        ));
        let confirmed = plan.confirm().unwrap();
        assert_eq!(confirmed.files.len(), 1);
        assert_eq!(confirmed.estimated_bytes(), 100);
    }

    #[test]
    fn g1_confirmacao_recusa_plano_vazio() {
        let plan = InclusionPlan {
            files: vec![file("src/main.rs", false, false)],
        };
        assert_eq!(plan.confirm(), Err(crate::DomainError::EmptyInclusion));
    }

    #[test]
    fn referencia_local_nao_inventa_url() {
        let local = RepoReference::Local.as_post_text("C:/projetos/app");
        assert_eq!(local.as_deref(), Some("projeto local: C:/projetos/app"));
        assert_eq!(
            RepoReference::Remote(String::new()).as_post_text("ignorado"),
            None
        );
        assert!(RepoReference::Remote(String::new()).needs_url());
    }

    #[test]
    fn validacao_texto_apanha_placeholders_e_hashtags() {
        let draft = PostDraft {
            hook: "Título".into(),
            body: "Texto com {{variavel}}".into(),
            hashtags: vec!["sem-hash".into()],
            warnings: vec![],
        };
        let report = draft.validate();
        assert!(!report.is_ok());
        assert!(report.errors.iter().any(|e| e.contains("marcadores")));
        assert!(report.errors.iter().any(|e| e.contains("hashtags")));
    }

    #[test]
    fn snapshot_e_id_ordenavel() {
        let a = new_id();
        let b = new_id();
        assert!(a < b);
        let snap = Snapshot {
            id: new_id(),
            project_id: new_id(),
            hash: "abc".into(),
            created_at: Utc::now(),
            stack: vec!["rust".into()],
            run_hints: vec![],
            commits_json: String::new(),
            files: vec![],
        };
        assert_eq!(snap.hash, "abc");
    }
}
