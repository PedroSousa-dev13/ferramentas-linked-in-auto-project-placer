use async_trait::async_trait;

use crate::{
    CaptureRequest, CapturedImage, Completion, CompletionRequest, DomainError, ProjectId,
    PublishMode, PublishReceipt, Snapshot, Visibility,
};

#[async_trait]
pub trait ProjectIndexer: Send + Sync {
    async fn index(&self, project_id: ProjectId, path: &str) -> Result<Snapshot, DomainError>;
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn id(&self) -> &str;
    async fn complete(&self, request: CompletionRequest) -> Result<Completion, DomainError>;
}

#[async_trait]
pub trait MediaCapture: Send + Sync {
    async fn capture(&self, request: CaptureRequest) -> Result<Vec<CapturedImage>, DomainError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishRequest {
    pub author_urn: String,
    pub text: String,
    pub media_paths: Vec<String>,
    pub media_alt: Vec<String>,
    pub visibility: Visibility,
}

#[async_trait]
pub trait Publisher: Send + Sync {
    fn mode(&self) -> PublishMode;
    async fn publish(&self, request: PublishRequest) -> Result<PublishReceipt, DomainError>;
}

#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn get(&self, alias: &str) -> Result<String, DomainError>;
    async fn put(&self, alias: &str, secret: &str) -> Result<(), DomainError>;
    async fn delete(&self, alias: &str) -> Result<(), DomainError>;
}
