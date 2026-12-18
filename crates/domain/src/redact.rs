//! Redação de segredos em texto livre (logs e diagnósticos).
//!
//! Cobre os formatos mais comuns de chaves de API. Não é uma garantia
//! absoluta — é uma rede de segurança para não gravar credenciais em disco
//! (nem enviá-las ao LLM) quando um diagnóstico inclui saída de comandos.

use std::sync::LazyLock;

use regex::Regex;

static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    let patterns: &[(&str, &str)] = &[
        (r"nvapi-[A-Za-z0-9_-]{10,}", "[REDACTED]"),
        (r"sk-[A-Za-z0-9_-]{10,}", "[REDACTED]"),
        (r"github_pat_[A-Za-z0-9_]{20,}", "[REDACTED]"),
        (r"gh[pousr]_[A-Za-z0-9]{20,}", "[REDACTED]"),
        (r"AKIA[0-9A-Z]{16}", "[REDACTED]"),
        (r"AIza[0-9A-Za-z_-]{20,}", "[REDACTED]"),
        (r"xox[baprs]-[A-Za-z0-9-]{10,}", "[REDACTED]"),
        (r"(?i)bearer\s+[A-Za-z0-9._~+/=-]{10,}", "Bearer [REDACTED]"),
        (
            r"(?i)(api[_-]?key|client[_-]?secret|access[_-]?token|auth[_-]?token|password|passwd|secret)(\s*[:=]\s*)\S+",
            "$1$2[REDACTED]",
        ),
    ];
    patterns
        .iter()
        .map(|(p, r)| (Regex::new(p).expect("regex de redação válido"), *r))
        .collect()
});

/// Substitui sequências com aspeto de segredo por `[REDACTED]`.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_owned();
    for (re, replacement) in PATTERNS.iter() {
        out = re.replace_all(&out, *replacement).into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redige_chaves_conhecidas() {
        let casos = [
            ("nvapi-abc123def456ghi789", "[REDACTED]"),
            ("sk-proj-abc123def456ghi", "[REDACTED]"),
            ("github_pat_11ABCDEFG0abcdefghij0123456789", "[REDACTED]"),
            ("ghp_abcdefghij0123456789abcd", "[REDACTED]"),
            ("AKIAIOSFODNN7EXAMPLE", "[REDACTED]"),
            ("AIzaSyA1234567890abcdefghijklmnopqrstu", "[REDACTED]"),
            ("xoxb-1234567890-abcdefghij", "[REDACTED]"),
            ("Bearer abcdef123456.token-part", "Bearer [REDACTED]"),
        ];
        for (segredo, esperado) in casos {
            let out = redact_secrets(&format!("erro com {segredo} no fim"));
            assert!(out.contains(esperado), "falhou para {segredo}: {out}");
            assert!(!out.contains(segredo), "segredo intacto: {out}");
        }
    }

    #[test]
    fn redige_pares_chave_valor() {
        let out = redact_secrets("config: api_key=segredo123 e password: hunter2");
        assert!(!out.contains("segredo123"));
        assert!(!out.contains("hunter2"));
        assert!(out.contains("api_key=[REDACTED]"));
    }

    #[test]
    fn texto_normal_nao_muda() {
        let normal = "npm run build concluiu em 12s; porta 5173 ocupada";
        assert_eq!(redact_secrets(normal), normal);
    }
}
