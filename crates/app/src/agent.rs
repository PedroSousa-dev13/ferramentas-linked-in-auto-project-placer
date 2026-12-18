//! Piloto automático da captura (ADR-018/020): a LLM conduz o arranque do
//! projeto dentro de limites seguros; antes de qualquer desistência, a app
//! tenta vias deterministas — servir o output estático do projeto (construindo-o
//! primeiro se preciso). Cada passo fica registado em `logs/agent-*.jsonl` e os
//! eventos `agent:*` mantêm a UI informada.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::Utc;
use domain::{LlmProvider, MediaAsset, MediaKind, Project, Snapshot, Viewport};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use storage::MediaRepo;

/// Passos máximos dados à LLM (ADR-018).
const MAX_LLM_STEPS: u32 = 8;
/// Trava global: o agente nunca passa de ~10 minutos no total (ADR-018).
const TOTAL_BUDGET_SECS: u64 = 600;
/// Tempo à espera que um servidor comece a serve (ADR-018).
const SERVER_TIMEOUT_SECS: u64 = 60;
/// Teto por comando de instalação/build (ADR-018).
const COMMAND_TIMEOUT_SECS: u64 = 300;

/// Ambiente da captura: browser e pasta de dados da app.
struct CaptureEnv<'a> {
    browser: &'a str,
    data_dir: &'a Path,
}

/// Um passo já tentado, para a mensagem final de desistência.
struct TriedStep {
    command: String,
    outcome: String,
}

/// Servidor do projeto enquanto capturamos: o de desenvolvimento (gerido pela
/// LLM) ou o servidor estático determinista.
enum Servable {
    Dev(Box<media::DevServer>),
    Static(media::StaticSite),
}

impl Servable {
    async fn stop(self) -> Result<(), String> {
        match self {
            Self::Dev(server) => server.stop().await.map_err(|e| e.to_string()),
            // O servidor estático não tem processo: largar o valor aborta o accept.
            Self::Static(site) => {
                drop(site);
                Ok(())
            }
        }
    }
}

/// Registo diagnosticável dos passos do agente: uma linha JSON por passo em
/// `data_dir/logs/agent-<timestamp>.jsonl` (ADR-020).
struct AgentLog {
    file: std::fs::File,
}

#[derive(Serialize)]
struct AgentLogEntry {
    attempt: u32,
    command: String,
    kind: String,
    why: String,
    status: String,
    detail: String,
    timestamp: String,
}

impl AgentLog {
    /// Cria o ficheiro do agente; `None` se o disco não deixar (a captura
    /// continua — o log é diagnóstico, não pré-requisito).
    fn create(data_dir: &Path) -> Option<Self> {
        let logs = data_dir.join("logs");
        std::fs::create_dir_all(&logs).ok()?;
        let path = logs.join(format!("agent-{}.jsonl", Utc::now().timestamp_millis()));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(Self { file })
    }

    fn record(&self, entry: &AgentLogEntry) {
        if let Ok(line) = serde_json::to_string(entry) {
            let _ = writeln!(&self.file, "{line}");
        }
    }
}

/// Corre o piloto automático completo e devolve as imagens guardadas.
pub async fn run_capture_agent(
    app: &AppHandle,
    project: &Project,
    snapshot: &Snapshot,
    provider: &dyn LlmProvider,
    media: &MediaRepo,
    browser: &str,
    data_dir: &Path,
) -> Result<Vec<MediaAsset>, String> {
    fn emit_step(app: &AppHandle, payload: serde_json::Value) {
        let _ = app.emit("agent:step", payload);
    }

    let root = Path::new(&project.path);
    // Factos lidos de disco AGORA (ADR-020): o snapshot pode estar velho.
    let facts = git_index::inspect(root);
    let routes = git_index::detect_routes(root);
    let script_names: Vec<String> = facts.scripts.iter().map(|(n, _)| n.clone()).collect();
    let scripts: Vec<String> = facts
        .scripts
        .iter()
        .map(|(name, cmd)| format!("{name}: {cmd}"))
        .collect();
    let static_output = facts
        .static_dir
        .map(|dir| format!("{dir}/ (existe)"))
        .or_else(|| {
            facts.build_script.as_ref().map(|script| {
                format!(
                    "{} run {script} constrói o output estático",
                    facts.package_manager
                )
            })
        });

    let log = AgentLog::create(data_dir);
    let deadline = Instant::now() + Duration::from_secs(TOTAL_BUDGET_SECS);

    let mut steps: Vec<TriedStep> = Vec::new();
    let mut attempt = 0u32;
    let mut total = MAX_LLM_STEPS;
    let mut static_route_tried = false;
    let mut build_tried = false;
    let mut last_command: Option<String> = None;
    let mut last_output: Option<String> = None;
    let mut last_error: Option<String> = None;

    // Regista e mostra um passo (UI + jsonl).
    let record = |attempt: u32,
                  total: u32,
                  command: String,
                  kind: &str,
                  why: String,
                  status: &str,
                  detail: String| {
        // Nunca gravar segredos em disco nem emitir para a UI (T10).
        let command = domain::redact_secrets(&command);
        let why = domain::redact_secrets(&why);
        let detail = domain::redact_secrets(&detail);
        if let Some(log) = &log {
            log.record(&AgentLogEntry {
                attempt,
                command: command.clone(),
                kind: kind.to_owned(),
                why: why.clone(),
                status: status.to_owned(),
                detail: detail.clone(),
                timestamp: Utc::now().to_rfc3339(),
            });
        }
        emit_step(
            app,
            serde_json::json!({
                "attempt": attempt,
                "total": total,
                "command": command,
                "kind": kind,
                "why": why,
                "status": status,
                "detail": detail,
            }),
        );
    };

    // === Escada determinista (1): projeto sem servidor de dev = serve-se o
    // output estático, construindo-o primeiro se ainda não existe. ===
    let mut base_url: Option<String> = None;
    let mut server: Option<Servable> = None;
    if !facts.has_server_script() {
        if let Some(dir) = facts.static_dir {
            attempt += 1;
            total += 1;
            let command = format!("servir {dir}/ localmente");
            record(
                attempt,
                total,
                command.clone(),
                "static",
                "projeto sem servidor de dev; output servível em disco".into(),
                "running",
                String::new(),
            );
            match serve_static(root, dir).await {
                Ok((site, url)) => {
                    record(
                        attempt,
                        total,
                        command.clone(),
                        "static",
                        "projeto sem servidor de dev; output servível em disco".into(),
                        "ok",
                        format!("a servir em {url}"),
                    );
                    steps.push(TriedStep {
                        command,
                        outcome: format!("servido em {url}"),
                    });
                    base_url = Some(url);
                    server = Some(Servable::Static(site));
                }
                Err(e) => {
                    record(
                        attempt,
                        total,
                        command.clone(),
                        "static",
                        "projeto sem servidor de dev".into(),
                        "failed",
                        e.to_string(),
                    );
                    steps.push(TriedStep {
                        command,
                        outcome: format!("falhou: {e}"),
                    });
                    static_route_tried = true;
                }
            }
        } else if let Some(script) = &facts.build_script {
            attempt += 1;
            total += 1;
            let command = vec![
                facts.package_manager.to_string(),
                "run".to_string(),
                script.clone(),
            ];
            let label = command.join(" ");
            record(
                attempt,
                total,
                label.clone(),
                "install",
                "o output estático ainda não existe; o build cria-o".into(),
                "running",
                String::new(),
            );
            build_tried = true;
            match media::run_to_completion(&command, &project.path, COMMAND_TIMEOUT_SECS).await {
                Ok(out) => match git_index::existing_static_dir(root) {
                    Some(dir) => match serve_static(root, dir).await {
                        Ok((site, url)) => {
                            record(
                                attempt,
                                total,
                                label.clone(),
                                "static",
                                "output construído e servido localmente".into(),
                                "ok",
                                format!("a servir em {url}"),
                            );
                            steps.push(TriedStep {
                                command: label,
                                outcome: format!("construiu o output e serviu {dir}/ em {url}"),
                            });
                            base_url = Some(url);
                            server = Some(Servable::Static(site));
                        }
                        Err(e) => {
                            record(
                                attempt,
                                total,
                                label.clone(),
                                "static",
                                "output construído".into(),
                                "failed",
                                e.to_string(),
                            );
                            steps.push(TriedStep {
                                command: label,
                                outcome: format!("construiu o output mas não serviu: {e}"),
                            });
                            static_route_tried = true;
                        }
                    },
                    None => {
                        let detail = "o build correu mas não produziu pasta servível (dist/, build/, out/, public/, docs/)".to_string();
                        record(
                            attempt,
                            total,
                            label.clone(),
                            "install",
                            "build do output estático".into(),
                            "ok",
                            detail.clone(),
                        );
                        steps.push(TriedStep {
                            command: label.clone(),
                            outcome: detail.clone(),
                        });
                        last_command = Some(label);
                        last_output = Some(out);
                        last_error = Some(detail);
                    }
                },
                Err(e) => {
                    record(
                        attempt,
                        total,
                        label.clone(),
                        "install",
                        "build do output estático".into(),
                        "failed",
                        e.to_string(),
                    );
                    steps.push(TriedStep {
                        command: label.clone(),
                        outcome: format!("falhou: {e}"),
                    });
                    last_command = Some(label);
                    last_error = Some(e.to_string());
                }
            }
        }
    }

    // === Laço da LLM: só corre se a escada determinista não resolveu. ===
    if base_url.is_none() {
        for _ in 0..MAX_LLM_STEPS {
            if Instant::now() > deadline {
                steps.push(TriedStep {
                    command: "limites do agente".into(),
                    outcome: "tempo limite (10 min) atingido".into(),
                });
                break;
            }
            attempt += 1;
            let turn = llm::next_action(
                provider,
                &llm::AgentStep {
                    project_name: &project.display_name,
                    project_path: &project.path,
                    stack: &snapshot.stack,
                    project_kind: facts.kind.label(),
                    run_hints: &facts.run_hints,
                    scripts: &scripts,
                    package_manager: facts.package_manager,
                    static_output: static_output.as_deref(),
                    readme_head: facts.readme_head.as_deref(),
                    routes: &routes,
                    attempt,
                    total,
                    last_command: last_command.as_deref(),
                    last_output: last_output.as_deref(),
                    last_error: last_error.as_deref(),
                },
            )
            .await
            .map_err(|e| e.to_string())?;

            // Validação determinista: a LLM já escolheu `npm run preview` num
            // projeto sem esse script e o gestor morreu com "Missing script"
            // enquanto a app esperava por uma porta. Recusar o passo já.
            if let Some(script) = script_name_of(&turn.command)
                && !script_names.iter().any(|n| n == script)
            {
                let detail = format!(
                    "o script \"{script}\" não existe neste projeto (disponíveis: {})",
                    script_names.join(", ")
                );
                last_error = Some(detail.clone());
                last_command = Some(turn.command.join(" "));
                steps.push(TriedStep {
                    command: turn.command.join(" "),
                    outcome: format!("recusado: {detail}"),
                });
                record(
                    attempt,
                    total,
                    turn.command.join(" "),
                    kind_label(turn.kind),
                    turn.why.clone(),
                    "failed",
                    detail,
                );
                continue;
            }

            let kind = kind_label(turn.kind);
            let label = turn.command.join(" ");
            record(
                attempt,
                total,
                label.clone(),
                kind,
                turn.why.clone(),
                "running",
                String::new(),
            );

            match turn.action {
                llm::AgentAction::Run => {
                    last_error = None;
                    last_command = Some(label.clone());
                    let (status, detail) = match turn.kind {
                        llm::CommandKind::Install => {
                            if is_build_command(&turn.command, &facts) {
                                build_tried = true;
                            }
                            match media::run_to_completion(
                                &turn.command,
                                &project.path,
                                COMMAND_TIMEOUT_SECS,
                            )
                            .await
                            {
                                Ok(out) => {
                                    last_output = Some(out);
                                    ("ok", "concluído".to_owned())
                                }
                                Err(e) => {
                                    last_error = Some(e.to_string());
                                    ("failed", e.to_string())
                                }
                            }
                        }
                        llm::CommandKind::Server => {
                            match media::prepare_server(
                                &turn.command,
                                &project.path,
                                data_dir,
                                SERVER_TIMEOUT_SECS,
                            )
                            .await
                            {
                                Ok((srv, url)) => {
                                    server = Some(Servable::Dev(Box::new(srv)));
                                    base_url = Some(url.clone());
                                    ("ok", format!("a servir em {url}"))
                                }
                                Err(e) => {
                                    last_error = Some(e.to_string());
                                    last_output = None;
                                    ("failed", e.to_string())
                                }
                            }
                        }
                    };
                    steps.push(TriedStep {
                        command: label.clone(),
                        outcome: outcome_of(status, &detail),
                    });
                    record(
                        attempt,
                        total,
                        label,
                        kind,
                        turn.why,
                        status,
                        tail_lines(&detail, 3),
                    );
                    if base_url.is_some() {
                        break;
                    }
                }
                llm::AgentAction::Capture => {
                    // Só capturamos com o servidor a correr; a porta da LLM é
                    // apenas um refinamento do URL já detetado.
                    if server.is_some() {
                        if let Some(port) = turn.port {
                            base_url = Some(format!("http://localhost:{port}"));
                        }
                        steps.push(TriedStep {
                            command: "capturar as páginas".into(),
                            outcome: "servidor a correr".into(),
                        });
                        break;
                    }
                    let detail =
                        "agente pediu captura sem servidor pronto — inicia o servidor primeiro"
                            .to_string();
                    last_error = Some(detail.clone());
                    steps.push(TriedStep {
                        command: "capturar as páginas".into(),
                        outcome: detail.clone(),
                    });
                    record(attempt, total, label, kind, turn.why, "failed", detail);
                }
                llm::AgentAction::GiveUp => {
                    steps.push(TriedStep {
                        command: "o agente desistiu".into(),
                        outcome: turn.why.clone(),
                    });
                    record(
                        attempt,
                        total,
                        "o agente desistiu".into(),
                        "give_up",
                        turn.why.clone(),
                        "give_up",
                        String::new(),
                    );
                    break;
                }
            }
        }
    }

    // === Escada determinista (2): vias que ficaram por tentar (o LLM pode ter
    // construído o output entretanto; um projeto web pode ter dist/ esquecido). ===
    if base_url.is_none()
        && !static_route_tried
        && let Some(dir) = git_index::existing_static_dir(root)
    {
        attempt += 1;
        total += 1;
        let command = format!("servir {dir}/ localmente");
        record(
            attempt,
            total,
            command.clone(),
            "static",
            "output servível encontrado em disco".into(),
            "running",
            String::new(),
        );
        match serve_static(root, dir).await {
            Ok((site, url)) => {
                record(
                    attempt,
                    total,
                    command.clone(),
                    "static",
                    "output servível encontrado em disco".into(),
                    "ok",
                    format!("a servir em {url}"),
                );
                steps.push(TriedStep {
                    command,
                    outcome: format!("servido em {url}"),
                });
                base_url = Some(url);
                server = Some(Servable::Static(site));
            }
            Err(e) => {
                record(
                    attempt,
                    total,
                    command.clone(),
                    "static",
                    "output servível encontrado em disco".into(),
                    "failed",
                    e.to_string(),
                );
                steps.push(TriedStep {
                    command,
                    outcome: format!("falhou: {e}"),
                });
            }
        }
    }
    if base_url.is_none()
        && !build_tried
        && let Some(script) = &facts.build_script
    {
        attempt += 1;
        total += 1;
        let command = vec![
            facts.package_manager.to_string(),
            "run".to_string(),
            script.clone(),
        ];
        let label = command.join(" ");
        record(
            attempt,
            total,
            label.clone(),
            "install",
            "construir o output estático e servir".into(),
            "running",
            String::new(),
        );
        match media::run_to_completion(&command, &project.path, COMMAND_TIMEOUT_SECS).await {
            Ok(_) => {
                if let Some(dir) = git_index::existing_static_dir(root) {
                    match serve_static(root, dir).await {
                        Ok((site, url)) => {
                            record(
                                attempt,
                                total,
                                label.clone(),
                                "static",
                                "output construído e servido localmente".into(),
                                "ok",
                                format!("a servir em {url}"),
                            );
                            steps.push(TriedStep {
                                command: label,
                                outcome: format!("construiu o output e serviu {dir}/ em {url}"),
                            });
                            base_url = Some(url);
                            server = Some(Servable::Static(site));
                        }
                        Err(e) => {
                            record(
                                attempt,
                                total,
                                label.clone(),
                                "static",
                                "output construído".into(),
                                "failed",
                                e.to_string(),
                            );
                            steps.push(TriedStep {
                                command: label,
                                outcome: format!("construiu o output mas não serviu: {e}"),
                            });
                        }
                    }
                } else {
                    let detail = "o build correu mas não produziu pasta servível (dist/, build/, out/, public/, docs/)".to_string();
                    record(
                        attempt,
                        total,
                        label.clone(),
                        "install",
                        "construir o output estático".into(),
                        "ok",
                        detail.clone(),
                    );
                    steps.push(TriedStep {
                        command: label,
                        outcome: detail,
                    });
                }
            }
            Err(e) => {
                record(
                    attempt,
                    total,
                    label.clone(),
                    "install",
                    "construir o output estático".into(),
                    "failed",
                    e.to_string(),
                );
                steps.push(TriedStep {
                    command: label,
                    outcome: format!("falhou: {e}"),
                });
            }
        }
    }

    let Some(url) = base_url else {
        if let Some(server) = server {
            let _ = server.stop().await;
        }
        let msg = give_up_message(facts.kind.label(), &steps);
        let _ = app.emit("agent:failed", serde_json::json!({ "message": msg }));
        return Err(msg);
    };

    let env = CaptureEnv { browser, data_dir };
    finish_capture(app, media, &snapshot.id, &env, &url, &routes, server).await
}

/// Tira os prints das rotas detetadas e guarda-os na galeria (fluxo normal).
async fn finish_capture(
    app: &AppHandle,
    media: &MediaRepo,
    snapshot_id: &Uuid,
    env: &CaptureEnv<'_>,
    url: &str,
    routes: &[String],
    server: Option<Servable>,
) -> Result<Vec<MediaAsset>, String> {
    let _ = app.emit(
        "agent:capturing",
        serde_json::json!({ "url": url, "pages": routes.len() }),
    );

    let result = media::screenshot_pages(
        env.browser,
        env.data_dir,
        url,
        routes,
        &[Viewport::Desktop],
        SERVER_TIMEOUT_SECS,
    )
    .await;
    // Deixa o servidor a correr até termos as imagens guardadas.
    let images = match result {
        Ok(images) => images,
        Err(e) => {
            if let Some(server) = server {
                let _ = server.stop().await;
            }
            let msg = e.to_string();
            let _ = app.emit("agent:failed", serde_json::json!({ "message": msg }));
            return Err(msg);
        }
    };

    let mut assets = Vec::new();
    for image in &images {
        assets.push(
            media
                .save(snapshot_id, image, MediaKind::Screenshot)
                .await
                .map_err(|e| e.to_string())?,
        );
    }
    if let Some(server) = server {
        server.stop().await?;
    }

    let _ = app.emit("agent:done", serde_json::json!({ "images": assets.len() }));
    Ok(assets)
}

/// Serve uma pasta de output estático do projeto em localhost.
async fn serve_static(
    root: &Path,
    dir: &str,
) -> Result<(media::StaticSite, String), domain::DomainError> {
    media::StaticSite::serve(&root.join(dir)).await
}

/// `true` se o comando é o script de build do projeto.
fn is_build_command(command: &[String], facts: &git_index::ProjectFacts) -> bool {
    facts.build_script.as_deref() == script_name_of(command)
}

/// Resumo curto do resultado de um passo, para a mensagem final.
fn outcome_of(status: &str, detail: &str) -> String {
    match status {
        "ok" => {
            if detail.is_empty() {
                "concluído".to_owned()
            } else {
                detail.to_owned()
            }
        }
        _ => format!("falhou: {detail}"),
    }
}

/// Mensagem final de desistência (PT-PT): tipo de projeto, o que foi tentado
/// passo a passo e o caminho recomendado (ADR-020) — nunca uma desistência sem
/// explicação utilizável.
fn give_up_message(kind: &str, steps: &[TriedStep]) -> String {
    let mut msg = format!(
        "Não consegui capturar este projeto automaticamente.\nTipo de projeto detetado: {kind}.\nO que foi tentado:"
    );
    if steps.is_empty() {
        msg.push_str("\n- nenhum passo foi necessário ou possível (limites do agente esgotados)");
    }
    for (i, step) in steps.iter().enumerate() {
        msg.push_str(&format!("\n{}. {} — {}", i + 1, step.command, step.outcome));
    }
    msg.push_str(
        "\nCaminho recomendado: use a captura manual — indique o comando de arranque e o URL, \
         ou importe as suas próprias imagens em «Importar fotos».",
    );
    msg
}

fn kind_label(kind: llm::CommandKind) -> &'static str {
    match kind {
        llm::CommandKind::Install => "install",
        llm::CommandKind::Server => "server",
    }
}

/// Últimas `lines` linhas de um texto, para os detalhes de um passo na UI.
fn tail_lines(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join(" · ")
}

/// Nome do script de um comando `<gestor> run <script>` (npm/bun/pnpm/yarn),
/// se for esse o formato. Devolve `None` para `npx vite`, `bun install`, etc.
fn script_name_of(command: &[String]) -> Option<&str> {
    let prog = command.first()?.as_str();
    let is_manager = matches!(
        prog.rsplit(['/', '\\'])
            .next()
            .unwrap_or(prog)
            .trim_end_matches(".cmd"),
        "npm" | "bun" | "pnpm" | "yarn"
    );
    if is_manager && command.get(1).map(|s| s.as_str()) == Some("run") {
        return command.get(2).map(|s| s.as_str());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reconhece_script_de_npm_run() {
        assert_eq!(script_name_of(&cmd(&["npm", "run", "dev"])), Some("dev"));
        assert_eq!(
            script_name_of(&cmd(&["bun", "run", "dev", "--host"])),
            Some("dev")
        );
        assert_eq!(
            script_name_of(&cmd(&["C:\\npm.cmd", "run", "build"])),
            Some("build")
        );
    }

    #[test]
    fn ignora_comandos_sem_script() {
        assert_eq!(script_name_of(&cmd(&["bun", "install"])), None);
        assert_eq!(script_name_of(&cmd(&["npx", "vite"])), None);
        assert_eq!(script_name_of(&cmd(&["cargo", "run"])), None);
        assert_eq!(script_name_of(&[]), None);
    }

    #[test]
    fn build_do_projeto_e_reconhecido() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"scripts":{"build":"vite build"}}"#,
        )
        .unwrap();
        let facts = git_index::inspect(dir.path());
        assert!(is_build_command(&cmd(&["npm", "run", "build"]), &facts));
        assert!(!is_build_command(&cmd(&["npm", "run", "dev"]), &facts));
        assert!(!is_build_command(&cmd(&["npm", "install"]), &facts));
    }

    #[test]
    fn mensagem_de_desistida_tem_tipo_passos_e_recomendacao() {
        let steps = vec![
            TriedStep {
                command: "npm run dev".into(),
                outcome: "recusado: o script \"dev\" não existe (disponíveis: build)".into(),
            },
            TriedStep {
                command: "npm run build".into(),
                outcome: "concluído, construiu dist/ e serviu em http://127.0.0.1:54321".into(),
            },
            TriedStep {
                command: "o agente desistiu".into(),
                outcome: "não há servidor web neste projeto".into(),
            },
        ];
        let msg = give_up_message(
            "extensão/biblioteca/CLI (nada para servir como web)",
            &steps,
        );
        assert!(msg.contains("Tipo de projeto detetado: extensão/biblioteca/CLI"));
        assert!(msg.contains("1. npm run dev — recusado"));
        assert!(msg.contains("2. npm run build — concluído"));
        assert!(msg.contains("3. o agente desistiu — não há servidor web"));
        assert!(msg.contains("Caminho recomendado: use a captura manual"));
        assert!(msg.contains("Importar fotos"));
    }

    #[test]
    fn mensagem_de_desistida_sem_passos_assume_o_limite() {
        let msg = give_up_message(
            "site estático (tem output servível, sem servidor de dev)",
            &[],
        );
        assert!(msg.contains("nenhum passo foi necessário ou possível"));
        assert!(msg.contains("Tipo de projeto detetado: site estático"));
    }

    #[test]
    fn escreve_o_registo_jsonl_dos_passos() {
        let dir = tempfile::tempdir().unwrap();
        let log = AgentLog::create(dir.path()).expect("log criado");
        log.record(&AgentLogEntry {
            attempt: 1,
            command: "npm run build".into(),
            kind: "install".into(),
            why: "falta o output".into(),
            status: "ok".into(),
            detail: "concluído".into(),
            timestamp: "2026-12-17T18:00:00Z".into(),
        });
        log.record(&AgentLogEntry {
            attempt: 2,
            command: "servir dist/ localmente".into(),
            kind: "static".into(),
            why: "output servível".into(),
            status: "ok".into(),
            detail: "a servir em http://127.0.0.1:50000".into(),
            timestamp: "2026-12-17T18:00:01Z".into(),
        });

        let path = dir.path().join("logs").join(
            std::fs::read_dir(dir.path().join("logs"))
                .unwrap()
                .flatten()
                .next()
                .unwrap()
                .file_name(),
        );
        let content = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2, "uma linha JSON por passo");
        let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(first["attempt"], 1);
        assert_eq!(first["command"], "npm run build");
        assert_eq!(first["kind"], "install");
        assert_eq!(first["status"], "ok");
        let second: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(second["kind"], "static");
        assert!(second["timestamp"].as_str().unwrap().contains("18:00:01"));
        assert!(path.to_string_lossy().contains("agent-"));
    }
}
