//! Persistência local: SQLite, ficheiros e keyring do Windows.

pub mod audit;
pub mod db;
pub mod llm_repo;
pub mod media_repo;
pub mod publish_repo;
pub mod secrets;
pub mod snapshot_repo;

pub use audit::{AuditEvent, AuditRepo};
pub use db::{SqliteProjectRepo, run_migrations};
pub use llm_repo::{GenerationRepo, LlmProfileRepo};
pub use media_repo::MediaRepo;
pub use publish_repo::{AccountRepo, PublishRepo};
pub use secrets::{InMemorySecretStore, KeyringSecretStore};
pub use snapshot_repo::SqliteSnapshotRepo;
