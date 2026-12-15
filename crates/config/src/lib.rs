//! Configuração local sem segredos. Chaves ficam no keyring (ADR-006).

use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("falha de I/O na configuração: {0}")]
    Io(#[from] std::io::Error),
    #[error("configuração inválida: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("falha ao serializar configuração: {0}")]
    Serialize(#[from] toml::ser::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    /// PT-PT por omissão (ADR-013).
    pub language: String,
    pub default_voice: String,
    pub max_files: usize,
    pub max_context_bytes: u64,
    pub capture_timeout_secs: u64,
    /// api | legacy_api | browser | dry_run
    pub preferred_publish_mode: String,
    /// Client ID da app LinkedIn criada pelo utilizador. O segredo vai ao keyring.
    pub linkedin_client_id: String,
    /// Versão da API enviada no header `Linkedin-Version` (formato YYYYMM).
    pub linkedin_api_version: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            language: "pt-pt".to_owned(),
            default_voice: "técnico, direto, sem hype".to_owned(),
            max_files: 5_000,
            max_context_bytes: 5_000_000,
            capture_timeout_secs: 60,
            preferred_publish_mode: "api".to_owned(),
            linkedin_client_id: String::new(),
            linkedin_api_version: "202512".to_owned(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&raw)?)
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let raw = toml::to_string_pretty(self)?;
        std::fs::write(path, raw)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omissoes_sao_pt_pt_e_limitadas() {
        let s = Settings::default();
        assert_eq!(s.language, "pt-pt");
        assert_eq!(s.max_files, 5_000);
        assert_eq!(s.preferred_publish_mode, "api");
    }

    #[test]
    fn campos_desconhecidos_nao_bloqueiam_carregamento() {
        let raw = "language = 'pt-pt'\ncampo_futuro = 42\n";
        let parsed: Settings = toml::from_str(raw).unwrap();
        assert_eq!(parsed.language, "pt-pt");
        assert_eq!(parsed.max_files, 5_000);
    }
}
