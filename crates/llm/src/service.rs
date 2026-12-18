use domain::{
    Completion, CompletionRequest, DomainError, GeneratedPost, LlmProfile, LlmProvider, Usage,
};

/// Tenta novamente quando o provider devolve JSON inválido ou um rascunho vazio.
pub struct GenerationService {
    pub max_attempts: u32,
}

impl Default for GenerationService {
    fn default() -> Self {
        Self { max_attempts: 2 }
    }
}

impl GenerationService {
    pub async fn generate(
        &self,
        provider: &dyn LlmProvider,
        mut request: CompletionRequest,
    ) -> Result<(GeneratedPost, Completion), DomainError> {
        let mut last_error = DomainError::Provider("sem tentativas".into());

        for attempt in 1..=self.max_attempts {
            let completion = provider.complete(request.clone()).await?;
            match parse_and_check(&completion.text) {
                Ok(post) => return Ok((post, completion)),
                Err(error) => {
                    last_error = error;
                    if attempt < self.max_attempts {
                        request.user.push_str(&format!(
                            "\n\nTentativa {attempt} inválida: {last_error}. \
                             Corrige e responde apenas com o JSON válido pedido."
                        ));
                    }
                }
            }
        }
        Err(last_error)
    }
}

fn parse_and_check(raw: &str) -> Result<GeneratedPost, DomainError> {
    let post = crate::parse_generated(raw)?;
    if post.hook.trim().is_empty() || post.body.trim().is_empty() {
        return Err(DomainError::Provider("o rascunho gerado está vazio".into()));
    }
    Ok(post)
}

/// Preço opcional por 1 000 tokens, definido no perfil (o utilizador paga ao provider).
pub fn estimate_cost(profile: &LlmProfile, usage: Usage) -> Option<f64> {
    let pricing: serde_json::Value = serde_json::from_str(&profile.pricing_json).ok()?;
    let input = pricing.get("input")?.as_f64()?;
    let output = pricing.get("output")?.as_f64()?;
    Some(
        (usage.input_tokens as f64 / 1_000.0) * input
            + (usage.output_tokens as f64 / 1_000.0) * output,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use domain::{CompletionRequest, ProviderKind, new_id};
    use std::sync::Mutex;

    struct FakeProvider {
        calls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl LlmProvider for FakeProvider {
        fn id(&self) -> &str {
            "fake"
        }

        async fn complete(&self, request: CompletionRequest) -> Result<Completion, DomainError> {
            self.calls.lock().unwrap().push(request.user.clone());
            let text = if self.calls.lock().unwrap().len() == 1 {
                "resposta sem json".to_owned()
            } else {
                "{\"hook\":\"Título\",\"body\":\"Corpo\",\"hashtags\":[],\"suggested_alt_text\":[],\"warnings\":[]}"
                    .to_owned()
            };
            Ok(Completion {
                text,
                usage: Usage {
                    input_tokens: 1_000,
                    output_tokens: 500,
                },
            })
        }
    }

    #[tokio::test]
    async fn retry_recupera_de_json_invalido() {
        let provider = FakeProvider {
            calls: Mutex::new(Vec::new()),
        };
        let service = GenerationService::default();
        let request = CompletionRequest {
            system: "s".into(),
            user: "u".into(),
        };
        let (post, completion) = service.generate(&provider, request).await.unwrap();
        assert_eq!(post.hook, "Título");
        assert_eq!(provider.calls.lock().unwrap().len(), 2);
        assert!(provider.calls.lock().unwrap()[1].contains("inválida"));
        assert_eq!(completion.usage.input_tokens, 1_000);
    }

    #[test]
    fn custo_usa_preco_do_perfil() {
        let profile = LlmProfile {
            id: new_id(),
            name: "p".into(),
            provider_kind: ProviderKind::OpenAiCompatible,
            base_url: None,
            model: "m".into(),
            key_alias: "a".into(),
            max_tokens: 1024,
            temperature: 0.4,
            pricing_json: "{\"input\":0.01,\"output\":0.02}".into(),
        };
        let cost = estimate_cost(
            &profile,
            Usage {
                input_tokens: 1_000,
                output_tokens: 1_000,
            },
        )
        .unwrap();
        assert!((cost - 0.03).abs() < 1e-9);
    }
}
