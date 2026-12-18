use async_trait::async_trait;
use domain::{DomainError, PublishMode, PublishReceipt, PublishRequest, Publisher, Visibility};

use crate::linkedin::LinkedInClient;

pub struct LinkedInPublisher {
    client: LinkedInClient,
    author_urn: String,
    legacy: bool,
}

impl LinkedInPublisher {
    pub fn new(client: LinkedInClient, author_urn: impl Into<String>, legacy: bool) -> Self {
        Self {
            client,
            author_urn: author_urn.into(),
            legacy,
        }
    }
}

#[async_trait]
impl Publisher for LinkedInPublisher {
    fn mode(&self) -> PublishMode {
        if self.legacy {
            PublishMode::LegacyApi
        } else {
            PublishMode::Api
        }
    }

    async fn publish(&self, request: PublishRequest) -> Result<PublishReceipt, DomainError> {
        let alts = request
            .media_alt
            .iter()
            .map(String::as_str)
            .chain(std::iter::repeat(""));
        let mut media = Vec::new();

        for (path, alt) in request.media_paths.iter().zip(alts) {
            let bytes = std::fs::read(path)
                .map_err(|e| DomainError::Provider(format!("imagem {path}: {e}")))?;
            let content_type = if path.to_ascii_lowercase().ends_with(".png") {
                "image/png"
            } else if path.to_ascii_lowercase().ends_with(".webp") {
                "image/webp"
            } else {
                "image/jpeg"
            };
            let urn = self
                .client
                .upload_image(&self.author_urn, bytes, content_type)
                .await?;
            media.push((urn, alt.to_owned()));
        }

        let visibility = match request.visibility {
            Visibility::Public => "PUBLIC",
            Visibility::Connections => "CONNECTIONS",
        };
        self.client
            .create_post(
                &self.author_urn,
                &request.text,
                &media,
                visibility,
                self.legacy,
            )
            .await
    }
}
