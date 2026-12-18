//! Agente de captura: pergunta a uma LLM qual é o próximo passo para deixar um
//! projeto de software a servir em localhost (instalar deps, escolher o comando
//! de arranque), observando o output de cada passo. O contexto vem de dados
//! lidos de disco no momento da captura (ADR-020), não do snapshot da indexação.

use domain::{CompletionRequest, DomainError, LlmProvider};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentAction {
    Run,
    Capture,
    GiveUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Install,
    Server,
}

/// Uma decisão do agente para o passo corrente.
#[derive(Debug, Clone)]
pub struct AgentTurn {
    pub action: AgentAction,
    pub command: Vec<String>,
    pub kind: CommandKind,
    pub port: Option<u16>,
    pub why: String,
}

/// Contexto do projeto e histórico, para uma iteração do agente. Tudo o que
/// descreve o projeto é lido de disco no instante da captura — o snapshot da
/// indexação pode estar velho e as suas dicas chegam a ser ruído.
pub struct AgentStep<'a> {
    pub project_name: &'a str,
    pub project_path: &'a str,
    pub stack: &'a [String],
    /// Tipo de projeto pelos dados vivos: rótulo de `git_index::ProjectKind`.
    pub project_kind: &'a str,
    /// Sugestões de arranque dos manifestos, lidas agora (sem tags do git).
    pub run_hints: &'a [String],
    /// Scripts do `package.json` já formatados: `"dev: vite --host 0.0.0.0"`.
    pub scripts: &'a [String],
    /// Gestor de pacotes pela lockfile (bun/pnpm/yarn/npm).
    pub package_manager: &'a str,
    /// Output estático servível: `"dist/ (existe)"`, `"build/ (após npm run build)"`.
    pub static_output: Option<&'a str>,
    /// Início do README, para contexto.
    pub readme_head: Option<&'a str>,
    pub routes: &'a [String],
    pub attempt: u32,
    pub total: u32,
    pub last_command: Option<&'a str>,
    pub last_output: Option<&'a str>,
    pub last_error: Option<&'a str>,
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join("\n")
}

/// Pede à LLM o próximo passo; devolve `AgentTurn`.
pub async fn next_action(
    provider: &dyn LlmProvider,
    step: &AgentStep<'_>,
) -> Result<AgentTurn, DomainError> {
    let system = "És um agente de DevOps. Objetivo: deixar um projeto de software a servir um site \
        em localhost para se tirarem screenshots. Recebes a descrição do projeto, o tipo de projeto \
        lido de disco, os scripts do package.json, o histórico de comandos e os seus outputs. \
        Decide o PRÓXIMO passo. \
        Responde APENAS com JSON válido, sem markdown, com as chaves: action, command, kind, port, why. \
        \"action\": \"run\" | \"capture\" | \"give_up\". \
        \"command\" (se action=run): array de strings (ex.: [\"bun\",\"install\",\"--force\"]). \
        \"kind\" (se action=run): \"install\" (comando que termina) ou \"server\" (comando que fica a \
        correr). \
        \"port\" (opcional): porta onde o servidor servirá. \
        \"why\": justificação curta em português. \
        Regras: \
        (1) o servidor tem de ser o de DESENVOLVIMENTO: usa o script \"dev\" do package.json que te é \
        dado (\"start\" serve se iniciar um servidor de desenvolvimento); NUNCA uses \"preview\", \
        \"test\" nem um script que não exista na lista — um script inexistente faz o gestor morrer \
        com \"Missing script\" e a captura falha; \
        (2) o script \"build\" só é permitido quando o tipo de projeto for \"site estático\", sempre \
        com kind \"install\" — um build não é um servidor, apenas produz o output servível; \
        (3) se o projeto não tem node_modules ou o erro indicar deps em falta, corre a instalação \
        primeiro; \
        (4) escolhe o gestor de pacotes pela lockfile (bun.lock=>bun, pnpm-lock=>pnpm, yarn.lock=>yarn, \
        senão npm) — se um comando com npm falhar por ser projeto bun/pnpm, troca o gestor antes de \
        desistir; \
        (5) se o log mostrar que o processo morreu (\"error\", \"not found\", \"Missing script\"), o \
        comando está errado: escolhe outro, não repitas o mesmo; \
        (6) para servidores, sugere a porta esperada (Vite 5173/4173, Next 3000, Create-React-App 3000, \
        Vue CLI 8080, Angular 4200), mas admite que o servidor possa ter subido noutra porta; \
        (7) nunca repitas um comando que já falhou com o mesmo erro duas vezes — muda de abordagem; \
        (8) o tipo de projeto decide o que faz sentido: \"web app\" → arranca o servidor de dev; \
        \"site estático\" → a app serve o output localmente, só corre um build se o output ainda não \
        existir; \"extensão/biblioteca/CLI\" → não há nada para servir na web, tenta apenas comandos \
        que arranquem um servidor local de facto (cargo run, python -m ..., go run .); \
        (9) \"give_up\" só quando não há caminho viável — explica no \"why\" o que bloqueou, em \
        português, porque essa justificação é mostrada ao utilizador."
        .to_string();

    let mut user = format!(
        "Projeto: {}\nCaminho: {}\nStack: {}\nTipo de projeto (lido de disco): {}\nGestor de pacotes (lockfile): {}\n",
        step.project_name,
        step.project_path,
        step.stack.join(", "),
        step.project_kind,
        step.package_manager,
    );
    if !step.run_hints.is_empty() {
        user.push_str(&format!(
            "Sugestões dos manifestos (lidas agora): {}\n",
            step.run_hints.join(" | ")
        ));
    }
    if !step.scripts.is_empty() {
        user.push_str(&format!(
            "Scripts do package.json (usa um destes, não inventes): {}\n",
            step.scripts.join(" | ")
        ));
    } else {
        user.push_str("Scripts do package.json: nenhum (não é projeto Node).\n");
    }
    if let Some(output) = step.static_output {
        user.push_str(&format!("Output estático servível: {output}\n"));
    }
    if let Some(readme) = step.readme_head {
        user.push_str(&format!("Resumo do README: {}\n", tail(readme, 30)));
    }
    user.push_str(&format!(
        "Páginas/rotas-alvo: {}\nPasso {} de {}\n",
        step.routes.join(", "),
        step.attempt,
        step.total,
    ));
    if let Some(cmd) = &step.last_command {
        user.push_str(&format!("Último comando executado: {}\n", cmd));
    }
    if let Some(out) = &step.last_output {
        user.push_str(&format!(
            "--- output do último comando (fim) ---\n{}\n",
            tail(out, 40)
        ));
    }
    if let Some(err) = &step.last_error {
        user.push_str(&format!("--- erro de execução ---\n{}\n", tail(err, 40)));
    }
    user.push_str("\nDecide o próximo passo e responde só com o JSON pedido.");

    let completion = provider
        .complete(CompletionRequest { system, user })
        .await?;
    parse_turn(&completion.text)
}

fn parse_turn(raw: &str) -> Result<AgentTurn, DomainError> {
    let start = raw.find('{');
    let end = raw.rfind('}');
    let slice = match (start, end) {
        (Some(a), Some(b)) if b > a => &raw[a..=b],
        _ => return Err(DomainError::Provider("agente não devolveu JSON".into())),
    };
    let v: serde_json::Value = serde_json::from_str(slice)
        .map_err(|e| DomainError::Provider(format!("JSON do agente inválido: {e}")))?;

    let action = match v.get("action").and_then(|a| a.as_str()) {
        Some("run") => AgentAction::Run,
        Some("capture") => AgentAction::Capture,
        _ => AgentAction::GiveUp,
    };
    let command = v
        .get("command")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let kind = match v.get("kind").and_then(|k| k.as_str()) {
        Some("server") => CommandKind::Server,
        _ => CommandKind::Install,
    };
    let port = v.get("port").and_then(|p| p.as_u64()).map(|p| p as u16);
    let why = v
        .get("why")
        .and_then(|w| w.as_str())
        .unwrap_or("")
        .to_string();

    Ok(AgentTurn {
        action,
        command,
        kind,
        port,
        why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpenAiCompatibleProvider;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_string_contains, method},
    };

    #[test]
    fn parse_acao_run_install() {
        let raw = r#"```json
{"action":"run","command":["bun","install","--force"],"kind":"install","why":"deps em falta"}
```"#;
        let turn = parse_turn(raw).unwrap();
        assert_eq!(turn.action, AgentAction::Run);
        assert_eq!(turn.command, vec!["bun", "install", "--force"]);
        assert_eq!(turn.kind, CommandKind::Install);
    }

    #[test]
    fn parse_acao_run_server_com_porta() {
        let raw = r#"{"action":"run","command":["npm","run","dev"],"kind":"server","port":5173}"#;
        let turn = parse_turn(raw).unwrap();
        assert_eq!(turn.action, AgentAction::Run);
        assert_eq!(turn.kind, CommandKind::Server);
        assert_eq!(turn.port, Some(5173));
    }

    #[test]
    fn parse_give_up_quando_sem_json() {
        assert!(matches!(parse_turn("nope"), Err(DomainError::Provider(_))));
        assert_eq!(
            parse_give_up(r#"{"action":"give_up","why":"não dá"}"#)
                .unwrap()
                .action,
            AgentAction::GiveUp
        );
    }

    /// O contexto enviado à LLM tem de ser o que foi lido de disco agora
    /// (ADR-020): tipo de projeto, output servível, README e sugestões vivas.
    /// Se algum destes factos faltar no pedido, o mock não casa e a LLM
    /// devolve 404 — o `unwrap` falha e o teste apanha a regressão.
    #[tokio::test]
    async fn envia_contexto_vivo_do_projeto() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(body_string_contains("site estático"))
            .and(body_string_contains("dist/ (existe)"))
            .and(body_string_contains("bloqueia sites maliciosos"))
            .and(body_string_contains("bun run build"))
            .and(body_string_contains("Passo 1 de 9"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{ "message": { "content": "{\"action\":\"run\",\"command\":[\"bun\",\"run\",\"build\"],\"kind\":\"install\",\"why\":\"falta o output\"}" } }]
            })))
            .mount(&server)
            .await;

        let provider = OpenAiCompatibleProvider::new(format!("{}/v1", server.uri()), "m", "k");
        let step = AgentStep {
            project_name: "CensuraAi",
            project_path: "/tmp/censura",
            stack: &["JavaScript/TypeScript".to_string()],
            project_kind: "site estático (tem output servível, sem servidor de dev)",
            run_hints: &["bun run build (constrói o output; não é um servidor)".to_string()],
            scripts: &["build: bun run build".to_string()],
            package_manager: "bun",
            static_output: Some("dist/ (existe)"),
            readme_head: Some("# CensuraAi\n\nExtensão que bloqueia sites maliciosos.\n"),
            routes: &["/".to_string()],
            attempt: 1,
            total: 9,
            last_command: None,
            last_output: None,
            last_error: None,
        };
        let turn = next_action(&provider, &step).await.unwrap();
        assert_eq!(turn.command, vec!["bun", "run", "build"]);
    }

    fn parse_give_up(raw: &str) -> Result<AgentTurn, DomainError> {
        let start = raw.find('{');
        let end = raw.rfind('}');
        let slice = &raw[start.unwrap()..=end.unwrap()];
        let v: serde_json::Value = serde_json::from_str(slice).unwrap();
        Ok(AgentTurn {
            action: match v["action"].as_str() {
                Some("give_up") => AgentAction::GiveUp,
                _ => AgentAction::Run,
            },
            command: vec![],
            kind: CommandKind::Install,
            port: None,
            why: String::new(),
        })
    }
}
