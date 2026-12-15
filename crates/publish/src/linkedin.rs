use domain::{DomainError, PublishReceipt};
use serde_json::{Value, json};

pub struct LinkedInClient {
    token: String,
    api_version: String,
    base_url: String,
    client: reqwest::Client,
}

impl LinkedInClient {
    pub fn new(token: impl Into<String>, api_version: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            api_version: api_version.into(),
            base_url: "https://api.linkedin.com".to_owned(),
            client: reqwest::Client::new(),
        }
    }

    /// Usado apenas em testes contra um servidor local.
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    async fn checked(response: reqwest::Response, context: &str) -> Result<String, DomainError> {
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| DomainError::Provider(format!("{context}: {e}")))?;
        if !status.is_success() {
            return Err(DomainError::Provider(format!(
                "{context} HTTP {status}: {}",
                body.chars().take(400).collect::<String>()
            )));
        }
        Ok(body)
    }

    /// Passo 1+2 do upload: registar o asset e enviar o binário para o `uploadUrl`.
    pub async fn upload_image(
        &self,
        owner_urn: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<String, DomainError> {
        let response = self
            .client
            .post(self.endpoint("/v2/assets?action=registerUpload"))
            .bearer_auth(&self.token)
            .header("X-Restli-Protocol-Version", "2.0.0")
            .json(&json!({
                "registerUploadRequest": {
                    "recipes": ["urn:li:digitalmediaRecipe:feedshare-image"],
                    "owner": owner_urn,
                    "serviceRelationships": [{
                        "relationshipType": "OWNER",
                        "identifier": "urn:li:userGeneratedContent"
                    }]
                }
            }))
            .send()
            .await
            .map_err(|e| DomainError::Provider(format!("registo de imagem: {e}")))?;
        let body = Self::checked(response, "registerUpload").await?;
        let value: Value = serde_json::from_str(&body)
            .map_err(|e| DomainError::Provider(format!("upload JSON: {e}")))?;
        let upload_url = value
            .get("value")
            .and_then(|v| v.get("uploadMechanism"))
            .and_then(|v| v.get("com.linkedin.digitalmedia.uploading.MediaUploadHttpRequest"))
            .and_then(|v| v.get("uploadUrl"))
            .and_then(Value::as_str)
            .ok_or_else(|| DomainError::Provider("registerUpload sem uploadUrl".into()))?
            .to_owned();
        let asset = value
            .get("value")
            .and_then(|v| v.get("asset"))
            .and_then(Value::as_str)
            .ok_or_else(|| DomainError::Provider("registerUpload sem asset".into()))?
            .to_owned();

        let response = self
            .client
            .put(&upload_url)
            .header("Content-Type", content_type)
            .body(bytes)
            .send()
            .await
            .map_err(|e| DomainError::Provider(format!("envio de imagem: {e}")))?;
        if !response.status().is_success() {
            return Err(DomainError::Provider(format!(
                "envio de imagem HTTP {}",
                response.status()
            )));
        }
        Ok(asset)
    }

    /// Posts API (`/rest/posts`) por omissão; `/v2/ugcPosts` quando `legacy`.
    pub async fn create_post(
        &self,
        author_urn: &str,
        text: &str,
        media: &[(String, String)],
        visibility: &str,
        legacy: bool,
    ) -> Result<PublishReceipt, DomainError> {
        let media_array: Vec<Value> = media
            .iter()
            .map(|(urn, alt)| {
                json!({
                    "status": "READY",
                    "description": { "text": alt },
                    "title": { "text": "" },
                    "media": urn
                })
            })
            .collect();
        let category = if media.is_empty() { "NONE" } else { "IMAGE" };
        let body = json!({
            "author": author_urn,
            "lifecycleState": "PUBLISHED",
            "specificContent": {
                "com.linkedin.ugc.ShareContent": {
                    "shareCommentary": { "text": text },
                    "shareMediaCategory": category,
                    "media": media_array
                }
            },
            "visibility": {
                "com.linkedin.ugc.MemberNetworkVisibility": visibility
            }
        });

        let path = if legacy {
            "/v2/ugcPosts"
        } else {
            "/rest/posts"
        };
        let mut request = self
            .client
            .post(self.endpoint(path))
            .bearer_auth(&self.token)
            .header("X-Restli-Protocol-Version", "2.0.0")
            .json(&body);
        if !legacy {
            request = request.header("Linkedin-Version", &self.api_version);
        }

        let response = request
            .send()
            .await
            .map_err(|e| DomainError::Provider(format!("publicação: {e}")))?;
        if !response.status().is_success() {
            return Err(DomainError::Provider(format!(
                "publicação HTTP {}",
                response.status()
            )));
        }
        let id = response
            .headers()
            .get("X-RestLi-Id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
            .unwrap_or_default();
        if id.is_empty() {
            return Err(DomainError::Provider("publicação sem X-RestLi-Id".into()));
        }
        let urn = if id.starts_with("urn:") {
            id.clone()
        } else {
            format!("urn:li:ugcPost:{id}")
        };
        Ok(PublishReceipt {
            id,
            url: Some(format!("https://www.linkedin.com/feed/update/{urn}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, method, path, query_param},
    };

    #[tokio::test]
    async fn publica_pela_posts_api_com_version() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/rest/posts"))
            .and(header("Linkedin-Version", "202512"))
            .and(header("authorization", "Bearer token-teste"))
            .respond_with(
                ResponseTemplate::new(201)
                    .insert_header("X-RestLi-Id", "12345")
                    .set_body_json(json!({})),
            )
            .expect(1)
            .mount(&server)
            .await;

        let client = LinkedInClient::new("token-teste", "202512").with_base_url(server.uri());
        let receipt = client
            .create_post("urn:li:person:1", "Texto", &[], "PUBLIC", false)
            .await
            .unwrap();
        assert_eq!(receipt.id, "12345");
        assert!(receipt.url.unwrap().contains("12345"));
    }

    #[tokio::test]
    async fn registo_e_upload_devolvem_asset() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v2/assets"))
            .and(query_param("action", "registerUpload"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "value": {
                    "uploadMechanism": {
                        "com.linkedin.digitalmedia.uploading.MediaUploadHttpRequest": {
                            "uploadUrl": format!("{}/upload", server.uri())
                        }
                    },
                    "asset": "urn:li:digitalmediaAsset:abc"
                }
            })))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/upload"))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;

        let client = LinkedInClient::new("t", "202512").with_base_url(server.uri());
        let asset = client
            .upload_image("urn:li:person:1", vec![1, 2, 3], "image/png")
            .await
            .unwrap();
        assert_eq!(asset, "urn:li:digitalmediaAsset:abc");
    }

    #[tokio::test]
    async fn erro_http_e_propogado() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/rest/posts"))
            .respond_with(ResponseTemplate::new(403).set_body_string("sem permissao"))
            .mount(&server)
            .await;
        let client = LinkedInClient::new("t", "202512").with_base_url(server.uri());
        let err = client
            .create_post("urn:li:person:1", "x", &[], "PUBLIC", false)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("403"));
    }
}
