//! Indexação de repositórios locais: ficheiros, Git, manifests e segredos.

mod indexer;
mod manifest;
mod project;
mod routes;

pub use indexer::{GitIndexer, IndexOptions};
pub use manifest::{package_manager, package_scripts};
pub use project::{ProjectFacts, ProjectKind, existing_static_dir, inspect};
pub use routes::detect_routes;
