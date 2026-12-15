use async_trait::async_trait;
use domain::{Completion, CompletionRequest, DomainError, LlmProvider, Usage};
use reqwest::StatusCode;
use serde_json::{Value, json};

fn provider_error(context: &str, error: impl std::fmt::Display) -> DomainError {
    DomainError::Provider(format!("{context}: {error}"))
}

fn http_error(status: StatusCode, body: &str) -> DomainError {
    let excerpt: String = body.chars().take(400).collect();
    DomainError::Provider(format!("HTTP {status}: {excerpt}"))
}

async fn send(request: reqwest::RequestBuilder) -> Result<String, DomainError> {
    let response = request
        .send()
        .await
        .map_err(|e| provider_error("rede", e))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| provider_error("resposta", e))?;
    if !status.is_success() {
        return Err(http_error(status, &body));
    }
    Ok(body)
}

fn usage_from(value: &Value, input: &[&str], output: &[&str]) -> Usage {
    let lookup = |key: &str| -> Option<&Value> {
        key.split('.')
            .try_fold(value, |current, part| current.get(part))
    };
    let get = |keys: &[&str]| -> u64 {
        keys.iter()
            .find_map(|key| lookup(key).and_then(Value::as_u64))
            .unwrap_or(0)
    };
    Usage {
        input_tokens: get(input),
        output_tokens: get(output),
    }
}

/// Chat completions compatível com OpenAI. Cobre NVIDIA NIM, OpenAI, DeepSeek,
/// Together, Groq e Ollama — basta mudar `base_url`, `model` e a chave.
pub struct OpenAiCompatibleProvider {
    base_url: String,
    model: String,
    key: String,
    client: reqwest::Client,
    json_mode: bool,
}

impl OpenAiCompatibleProvider {
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        key: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            key: key.into(),
            client: reqwest::Client::new(),
            json_mode: true,
        }
    }

    /// 🔎 NIM: `https://integrate.api.nvidia.com/v1` com Bearer `nvapi-...`.
    pub fn nim(model: impl Into<String>, key: impl Into<String>) -> Self {
        Self::new("https://integrate.api.nvidia.com/v1", model, key)
    }

    pub fn with_json_mode(mut self, enabled: bool) -> Self {
        self.json_mode = enabled;
        self
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatibleProvider {
    fn id(&self) -> &str {
        &self.model
    }

    async fn complete(&self, request: CompletionRequest) -> Result<Completion, DomainError> {
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut body = json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.user }
            ],
            "temperature": 0.4,
            "max_tokens": 2048
        });
        if self.json_mode {
            body["response_format"] = json!({ "type": "json_object" });
        }

        let raw = send(self.client.post(url).bearer_auth(&self.key).json(&body)).await?;
        let value: Value = serde_json::from_str(&raw).map_err(|e| provider_error("JSON", e))?;
        let text = value
            .get("choices")
            .and_then(|v| v.get(0))
            .and_then(|v| v.get("message"))
            .and_then(|v| v.get("content"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let usage = usage_from(
            &value,
            &["usage.prompt_tokens", "prompt_tokens"],
            &["usage.completion_tokens", "completion_tokens"],
        );
        Ok(Completion { text, usage })
    }
}

pub struct AnthropicProvider {
    base_url: String,
    model: String,
    key: String,
    client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        key: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            key: key.into(),
            client: reqwest::Client::new(),
        }
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn id(&self) -> &str {
        &self.model
    }

    async fn complete(&self, request: CompletionRequest) -> Result<Completion, DomainError> {
        let url = format!("{}/messages", self.base_url.trim_end_matches('/'));
        let body = json!({
            "model": self.model,
            "max_tokens": 2048,
            "temperature": 0.4,
            "system": request.system,
            "messages": [{ "role": "user", "content": request.user }]
        });
        let raw = send(
            self.client
                .post(url)
                .header("x-api-key", &self.key)
                .header("anthropic-version", "2023-06-01")
                .json(&body),
        )
        .await?;
        let value: Value = serde_json::from_str(&raw).map_err(|e| provider_error("JSON", e))?;
        let text = value
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let usage = usage_from(
            &value,
            &["usage.input_tokens", "input_tokens"],
            &["usage.output_tokens", "output_tokens"],
        );
        Ok(Completion { text, usage })
    }
}

pub struct GeminiProvider {
    base_url: String,
    model: String,
    key: String,
    client: reqwest::Client,
}

impl GeminiProvider {
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        key: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            key: key.into(),
            client: reqwest::Client::new(),
        }
    }
}

#[async_trait]
impl LlmProvider for GeminiProvider {
    fn id(&self) -> &str {
        &self.model
    }

    async fn complete(&self, request: CompletionRequest) -> Result<Completion, DomainError> {
        let url = format!(
            "{}/models/{}:generateContent",
            self.base_url.trim_end_matches('/'),
            self.model
        );
        let body = json!({
            "contents": [{
                "role": "user",
                "parts": [{ "text": format!("{}\n\n{}", request.system, request.user) }]
            }],
            "generationConfig": {
                "temperature": 0.4,
                "maxOutputTokens": 2048,
                "responseMimeType": "application/json"
            }
        });
        let raw = send(
            self.client
                .post(url)
                .header("x-goog-api-key", &self.key)
                .json(&body),
        )
        .await?;
        let value: Value = serde_json::from_str(&raw).map_err(|e| provider_error("JSON", e))?;
        let text = value
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("content"))
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array)
            .and_then(|parts| parts.first())
            .and_then(|part| part.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let usage = usage_from(
            &value,
            &["usageMetadata.promptTokenCount", "promptTokenCount"],
            &["usageMetadata.candidatesTokenCount", "candidatesTokenCount"],
        );
        Ok(Completion { text, usage })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, method, path},
    };

    #[tokio::test]
    async fn openai_compatible_envia_bearer_e_le_usage() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(header("authorization", "Bearer nvapi-teste"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "choices": [{ "message": { "content": "{\"hook\":\"h\"}" } }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 7 }
            })))
            .expect(1)
            .mount(&server)
            .await;

        let provider = OpenAiCompatibleProvider::new(
            format!("{}/v1", server.uri()),
            "modelo-teste",
            "nvapi-teste",
        );
        let result = provider
            .complete(CompletionRequest {
                system: "s".into(),
                user: "u".into(),
            })
            .await
            .unwrap();
        assert_eq!(result.text, "{\"hook\":\"h\"}");
        assert_eq!(result.usage.input_tokens, 12);
        assert_eq!(result.usage.output_tokens, 7);
    }

    #[tokio::test]
    async fn anthropic_usa_header_proprio() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .and(header("x-api-key", "sk-ant-teste"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "content": [{ "type": "text", "text": "{\"hook\":\"h\"}" }],
                "usage": { "input_tokens": 20, "output_tokens": 9 }
            })))
            .mount(&server)
            .await;

        let provider = AnthropicProvider::new(
            format!("{}/v1", server.uri()),
            "claude-teste",
            "sk-ant-teste",
        );
        let result = provider
            .complete(CompletionRequest {
                system: "s".into(),
                user: "u".into(),
            })
            .await
            .unwrap();
        assert_eq!(result.usage.input_tokens, 20);
    }

    #[tokio::test]
    async fn gemini_usa_generate_content() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1beta/models/gemini-teste:generateContent"))
            .and(header("x-goog-api-key", "chave-teste"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "candidates": [{ "content": { "parts": [{ "text": "{\"hook\":\"h\"}" }] } }],
                "usageMetadata": { "promptTokenCount": 30, "candidatesTokenCount": 11 }
            })))
            .mount(&server)
            .await;

        let provider = GeminiProvider::new(
            format!("{}/v1beta", server.uri()),
            "gemini-teste",
            "chave-teste",
        );
        let result = provider
            .complete(CompletionRequest {
                system: "s".into(),
                user: "u".into(),
            })
            .await
            .unwrap();
        assert_eq!(result.usage.output_tokens, 11);
    }

    #[tokio::test]
    async fn erro_http_e_devolvido_com_estado() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(429).set_body_string("quota excedida"))
            .mount(&server)
            .await;
        let provider = OpenAiCompatibleProvider::new(server.uri(), "m", "k");
        let err = provider
            .complete(CompletionRequest {
                system: "s".into(),
                user: "u".into(),
            })
            .await
            .unwrap_err();
        assert!(err.to_string().contains("429"));
    }
}
