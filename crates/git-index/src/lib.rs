//! Indexação de repositórios locais: ficheiros, Git, manifests e segredos.

mod indexer;
mod manifest;
mod routes;

pub use indexer::{GitIndexer, IndexOptions};
pub use manifest::{package_manager, package_scripts};
pub use routes::detect_routes;
