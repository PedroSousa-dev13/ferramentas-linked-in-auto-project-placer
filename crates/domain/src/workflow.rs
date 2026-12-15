use serde::{Deserialize, Serialize};

use crate::{DomainError, MediaAsset, PostDraft, RepoReference, ValidationReport};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftState {
    Gerando,
    EmRevisao,
    Aprovado,
    APublicar,
    Publicado,
    FalhaGeracao,
    FalhaPublicacao,
    AguardandoFallback,
    Arquivado,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftEvent {
    GenerationSucceeded,
    GenerationFailed,
    Retry,
    Edit,
    Approve,
    PublishClicked,
    PublishSucceeded,
    PublishFailed,
    FallbackOffered,
    FallbackAccepted,
    FallbackDeclined,
    Archive,
}

impl DraftState {
    pub fn apply(self, event: DraftEvent) -> Result<Self, DomainError> {
        use DraftEvent as E;
        use DraftState as S;

        let next = match (self, event) {
            (S::Gerando, E::GenerationSucceeded) => S::EmRevisao,
            (S::Gerando, E::GenerationFailed) => S::FalhaGeracao,
            (S::FalhaGeracao, E::Retry) => S::Gerando,
            (S::EmRevisao, E::Edit) => S::EmRevisao,
            (S::EmRevisao, E::Approve) => S::Aprovado,
            (S::Aprovado, E::Edit) => S::EmRevisao,
            (S::Aprovado, E::PublishClicked) => S::APublicar,
            (S::APublicar, E::PublishSucceeded) => S::Publicado,
            (S::APublicar, E::PublishFailed) => S::FalhaPublicacao,
            (S::APublicar, E::FallbackOffered) => S::AguardandoFallback,
            (S::FalhaPublicacao, E::Retry) => S::APublicar,
            (S::AguardandoFallback, E::FallbackAccepted) => S::APublicar,
            (S::AguardandoFallback, E::FallbackDeclined) => S::Aprovado,
            (S::Publicado, E::Archive) => S::Arquivado,
            _ => return Err(DomainError::InvalidTransition { from: self, event }),
        };
        Ok(next)
    }

    pub fn is_approved(&self) -> bool {
        *self == DraftState::Aprovado
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PublishMode {
    Api,
    LegacyApi,
    Browser,
    DryRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    Public,
    Connections,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PublishState {
    Pending,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Gate G3 completo: texto, imagens, capa e referência do projeto.
pub fn validate_for_review(
    draft: &PostDraft,
    media: &[MediaAsset],
    repo_ref: &RepoReference,
    project_path: &str,
) -> ValidationReport {
    let mut errors = draft.validate().errors;

    if media.is_empty() {
        errors.push("é necessária pelo menos uma imagem aprovada".to_owned());
    }
    if !media.is_empty() && !media.iter().any(|m| m.approved) {
        errors.push("nenhuma imagem foi aprovada".to_owned());
    }
    if !media.is_empty() && !media.iter().any(|m| m.is_cover) {
        errors.push("escolha uma imagem de capa".to_owned());
    }
    if let Some(cover) = media.iter().find(|m| m.is_cover)
        && cover.alt_text.trim().is_empty()
    {
        errors.push("a capa precisa de texto alternativo".to_owned());
    }
    if repo_ref.needs_url() {
        errors.push("a referência remota precisa de uma URL confirmada".to_owned());
    }
    if repo_ref.as_post_text(project_path).is_none() && !matches!(repo_ref, RepoReference::None) {
        errors.push("não foi possível determinar a referência do projeto".to_owned());
    }

    ValidationReport { errors }
}

/// Gate G4 + G5: só um rascunho aprovado pode publicar; browser exige consentimento.
pub fn confirm_publication(
    state: DraftState,
    mode: PublishMode,
    browser_consent: bool,
) -> Result<(), DomainError> {
    if !state.is_approved() {
        return Err(DomainError::InvalidDraft(
            "o rascunho ainda não foi aprovado".to_owned(),
        ));
    }
    if mode == PublishMode::Browser && !browser_consent {
        return Err(DomainError::ConsentRequired(mode));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MediaKind, new_id};
    use chrono::Utc;

    fn media(cover: bool, approved: bool) -> MediaAsset {
        MediaAsset {
            id: new_id(),
            snapshot_id: new_id(),
            draft_id: Some(new_id()),
            kind: MediaKind::Screenshot,
            stored_path: "media/abc.png".into(),
            sha256: "abc".into(),
            width: 1200,
            height: 627,
            bytes: 1000,
            alt_text: if cover {
                "Painel da app".into()
            } else {
                String::new()
            },
            is_cover: cover,
            order_index: 0,
            approved,
        }
    }

    fn draft() -> PostDraft {
        PostDraft {
            hook: "Uma ferramenta que faltava".into(),
            body: "Descreve o projeto e o que aprendi.".into(),
            hashtags: vec!["#rust".into()],
            warnings: vec![],
        }
    }

    #[test]
    fn maquina_de_estados_respeita_portoes() {
        let s = DraftState::Gerando
            .apply(DraftEvent::GenerationSucceeded)
            .unwrap()
            .apply(DraftEvent::Approve)
            .unwrap()
            .apply(DraftEvent::PublishClicked)
            .unwrap();
        assert_eq!(s, DraftState::APublicar);
        assert_eq!(
            s.apply(DraftEvent::GenerationSucceeded),
            Err(DomainError::InvalidTransition {
                from: DraftState::APublicar,
                event: DraftEvent::GenerationSucceeded
            })
        );
    }

    #[test]
    fn aprovacao_exige_imagem_capa_e_alt_text() {
        let d = draft();
        let report = validate_for_review(&d, &[], &RepoReference::Local, "C:/proj/app");
        assert!(!report.is_ok());

        let report = validate_for_review(
            &d,
            &[media(true, true)],
            &RepoReference::Remote(String::new()),
            "C:/proj/app",
        );
        assert!(report.errors.iter().any(|e| e.contains("URL confirmada")));
    }

    #[test]
    fn publicar_em_browser_exige_consentimento() {
        assert_eq!(
            confirm_publication(DraftState::Aprovado, PublishMode::Browser, false),
            Err(DomainError::ConsentRequired(PublishMode::Browser))
        );
        assert!(confirm_publication(DraftState::Aprovado, PublishMode::Browser, true).is_ok());
        assert!(confirm_publication(DraftState::EmRevisao, PublishMode::Api, true).is_err());
    }

    #[test]
    fn referencia_local_pode_ser_publicada_sem_url() {
        let report = validate_for_review(
            &draft(),
            &[media(true, true)],
            &RepoReference::Local,
            "C:/proj/app",
        );
        assert!(report.is_ok(), "{:?}", report.errors);
    }

    #[test]
    fn estados_de_publicacao_sao_seriais() {
        let json = serde_json::to_string(&PublishState::Succeeded).unwrap();
        assert_eq!(json, "\"Succeeded\"");
    }

    #[test]
    fn timestamp_e_id_compilam_juntos() {
        let _ = Utc::now();
        assert!(new_id().get_version().is_some());
    }
}
