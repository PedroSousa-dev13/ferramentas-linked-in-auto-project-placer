//! Indexação de repositórios locais: ficheiros, Git, manifests e segredos.

mod indexer;

pub use indexer::{GitIndexer, IndexOptions};
