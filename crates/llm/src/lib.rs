//! Integração com LLMs BYOK: adaptadores, prompts e validação de saída.

mod prompt;
mod providers;
mod service;

pub use prompt::{TEMPLATE_NAME, TEMPLATE_VERSION, build_request, parse_generated};
pub use providers::{AnthropicProvider, GeminiProvider, OpenAiCompatibleProvider};
pub use service::{GenerationService, estimate_cost};
