use thiserror::Error;

use crate::workflow::{DraftEvent, DraftState, PublishMode};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DomainError {
    #[error("o plano de inclusão não tem ficheiros autorizados")]
    EmptyInclusion,

    #[error("o ficheiro '{0}' está bloqueado por suspeita de segredo")]
    BlockedFile(String),

    #[error("transição inválida: {from:?} --{event:?}-->")]
    InvalidTransition { from: DraftState, event: DraftEvent },

    #[error("o rascunho não pode ser publicado: {0}")]
    InvalidDraft(String),

    #[error("o modo de publicação {0:?} exige consentimento explícito")]
    ConsentRequired(PublishMode),

    #[error("falha na captura: {0}")]
    Capture(String),

    #[error("falha de persistência: {0}")]
    Storage(String),

    #[error("falha ao comunicar com o provider: {0}")]
    Provider(String),
}
