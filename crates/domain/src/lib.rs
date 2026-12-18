//! Núcleo sem I/O do projeto: tipos, invariantes e traits.
//!Esta crate não depende de tokio, sqlx, reqwest nem tauri.

pub mod error;
pub mod model;
pub mod redact;
pub mod traits;
pub mod workflow;

pub use error::DomainError;
pub use model::*;
pub use redact::redact_secrets;
pub use traits::{
    LlmProvider, MediaCapture, ProjectIndexer, PublishRequest, Publisher, SecretStore,
};
pub use workflow::{
    DraftEvent, DraftState, PublishMode, PublishState, Visibility, confirm_publication,
    validate_for_review,
};
