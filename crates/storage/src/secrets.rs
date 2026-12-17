use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use domain::{DomainError, SecretStore};

/// Implementação real: Windows Credential Manager. A DB guarda só o alias.
pub struct KeyringSecretStore;

const SERVICE: &str = "ferramentas-linkedin";

fn entry(alias: &str) -> Result<keyring::Entry, DomainError> {
    keyring::Entry::new(SERVICE, alias).map_err(|e| DomainError::Storage(e.to_string()))
}

#[async_trait]
impl SecretStore for KeyringSecretStore {
    async fn get(&self, alias: &str) -> Result<String, DomainError> {
        entry(alias)?
            .get_password()
            .map_err(|e| DomainError::Storage(e.to_string()))
    }

    async fn put(&self, alias: &str, secret: &str) -> Result<(), DomainError> {
        entry(alias)?
            .set_password(secret)
            .map_err(|e| DomainError::Storage(e.to_string()))
    }

    async fn delete(&self, alias: &str) -> Result<(), DomainError> {
        entry(alias)?
            .delete_credential()
            .map_err(|e| DomainError::Storage(e.to_string()))
    }
}

/// Backend apenas para testes; nunca usado em produção.
#[derive(Default)]
pub struct InMemorySecretStore {
    values: Mutex<HashMap<String, String>>,
}

#[async_trait]
impl SecretStore for InMemorySecretStore {
    async fn get(&self, alias: &str) -> Result<String, DomainError> {
        self.values
            .lock()
            .unwrap()
            .get(alias)
            .cloned()
            .ok_or_else(|| DomainError::Storage(format!("alias inexistente: {alias}")))
    }

    async fn put(&self, alias: &str, secret: &str) -> Result<(), DomainError> {
        self.values
            .lock()
            .unwrap()
            .insert(alias.to_owned(), secret.to_owned());
        Ok(())
    }

    async fn delete(&self, alias: &str) -> Result<(), DomainError> {
        self.values.lock().unwrap().remove(alias);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keyring_em_memoria_guarda_e_apaga() {
        let store = InMemorySecretStore::default();
        store.put("nvim-key", "nvapi-segredo").await.unwrap();
        assert_eq!(store.get("nvim-key").await.unwrap(), "nvapi-segredo");
        store.delete("nvim-key").await.unwrap();
        assert!(store.get("nvim-key").await.is_err());
    }

    /// Valida o backend real (Windows Credential Manager). Ignorado por defeito;
    /// correr com `cargo test -p storage -- --ignored`.
    #[tokio::test]
    #[ignore = "toca no keyring real do sistema"]
    async fn keyring_real_guarda_le_e_apaga() {
        let store = KeyringSecretStore;
        let alias = "f1-validacao-real";
        store.put(alias, "segredo-de-teste").await.unwrap();
        assert_eq!(store.get(alias).await.unwrap(), "segredo-de-teste");
        store.delete(alias).await.unwrap();
        assert!(store.get(alias).await.is_err());
    }
}
