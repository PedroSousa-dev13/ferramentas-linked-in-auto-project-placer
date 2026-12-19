use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use domain::{CaptureRequest, CapturedImage, DomainError, MediaCapture, Viewport};
use tokio::process::Command;
use tokio::time::timeout;

use crate::browser::find_browser;
use crate::pipeline::process_image;
use crate::runner::{
    DevServer, default_candidates, discover_url, listening_ports, probe_ready, url_from_log,
};

pub struct ScreenshotCapture {
    data_dir: PathBuf,
    active_pid: Arc<Mutex<Option<u32>>>,
}

impl ScreenshotCapture {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            active_pid: Arc::new(Mutex::new(None)),
        }
    }

    /// PID do dev server atual, para o botão "Parar".
    pub fn active_pid(&self) -> Option<u32> {
        *self.active_pid.lock().unwrap()
    }
}

/// Arranca o servidor do projeto e descobre onde é que ele serve. A ordem de
/// descoberta importa: (1) o **log do servidor** — o Vite/Next/CRA anunciam a
/// porta e o base path (`http://localhost:5368/my_bands/`); (2) uma **porta nova**
/// que apareceu desde o arranque; (3) a lista fixa de portas de dev comuns.
/// Devolve (servidor, URL base); o chamador é dono do servidor e deve pará-lo.
pub async fn prepare_server(
    run_command: &[String],
    working_dir: &str,
    data_dir: &Path,
    timeout_secs: u64,
) -> Result<(DevServer, String), DomainError> {
    let pre = listening_ports();
    let mut server = DevServer::start(run_command, working_dir, data_dir)?;

    let candidates: Vec<String> = default_candidates()
        .into_iter()
        .filter(|c| {
            c.rsplit(':')
                .next()
                .and_then(|p| p.parse::<u16>().ok())
                .is_none_or(|port| !pre.contains(&port))
        })
        .collect();

    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut url: Option<String> = None;
    loop {
        // (0) Se o processo morreu, não há porta a esperar — falha já, com o log.
        // É o caso de `npm error Missing script`: o comando estava errado.
        if server.has_exited() {
            break;
        }
        // (1) O que o servidor anunciou no log — vem com porta E base path.
        if let Some(from_log) = url_from_log(server.log_path()) {
            url = Some(from_log);
            break;
        }
        // (2) Porta nova em localhost desde que arrancámos.
        let new_ports: Vec<u16> = listening_ports()
            .into_iter()
            .filter(|p| !pre.contains(p))
            .collect();
        if !new_ports.is_empty() {
            let probes: Vec<String> = new_ports
                .iter()
                .map(|p| format!("http://localhost:{p}"))
                .collect();
            if let Ok(found) = discover_url(&probes, 5).await {
                url = Some(found);
                break;
            }
        }
        // (3) Lista fixa.
        if let Ok(found) = discover_url(&candidates, 1).await {
            url = Some(found);
            break;
        }
        if std::time::Instant::now() > deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    match url {
        Some(url) => {
            // Registo da porta para a paragem poder matar o listener órfã.
            if let Some(port) = port_of(&url) {
                server.remember_port(port);
            }
            probe_ready(&url, timeout_secs).await?;
            Ok((server, url))
        }
        None => {
            let tail = server.log_tail(30);
            let died = server.has_exited();
            server.stop().await?;
            let reason = if died {
                "o comando de arranque terminou sozinho (comando errado?)".to_owned()
            } else {
                format!(
                    "nenhuma porta respondeu em {timeout_secs}s ({})",
                    candidates.join(", ")
                )
            };
            Err(DomainError::Capture(format!(
                "{reason}\n\n--- últimas linhas do arranque do projeto ---\n{tail}"
            )))
        }
    }
}

/// Extrai a porta de um URL `http(s)://host:porta/...`.
fn port_of(url: &str) -> Option<u16> {
    let after_scheme = url.split("://").nth(1)?;
    let host_port = after_scheme.split('/').next()?;
    let port = host_port.rsplit(':').next()?;
    port.parse::<u16>().ok()
}

/// Corre um comando até ao fim (passos de "install") e devolve o output (stdout+stderr)
/// truncado, para realimentar o agente. Trata npm/npx (`.cmd`) via `cmd /C` no Windows.
/// É `async` para não bloquear o runtime em instalações longas. Tem um teto de
/// tempo por comando, para um install encalhado nunca parar o agente.
pub async fn run_to_completion(
    command: &[String],
    working_dir: &str,
    max_secs: u64,
) -> Result<String, DomainError> {
    let (program, args) = command
        .split_first()
        .filter(|(p, _)| !p.trim().is_empty())
        .ok_or_else(|| DomainError::Capture("comando vazio".into()))?;
    let output = match timeout(
        Duration::from_secs(max_secs),
        spawn_output(program, args, working_dir),
    )
    .await
    {
        Ok(res) => res
            .map_err(|e| DomainError::Capture(format!("não foi possível correr {program}: {e}")))?,
        Err(_) => {
            return Err(DomainError::Capture(format!(
                "o comando {program} excedeu {max_secs}s e foi interrompido"
            )));
        }
    };
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    if !output.stderr.is_empty() {
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    text = domain::redact_secrets(&text);
    if text.len() > 8000 {
        let mut end = 8000;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n[output truncado]");
    }
    Ok(text)
}

async fn spawn_output(
    program: &str,
    args: &[String],
    working_dir: &str,
) -> std::io::Result<std::process::Output> {
    let direct = Command::new(program)
        .args(args)
        .current_dir(working_dir)
        .output()
        .await;
    match direct {
        Ok(o) => Ok(o),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && cfg!(windows) => {
            Command::new("cmd")
                .arg("/C")
                .arg(program)
                .args(args)
                .current_dir(working_dir)
                .output()
                .await
        }
        Err(e) => Err(e),
    }
}

/// Tira um print de cada página/viewport, com o URL já resolvido e o servidor já a correr.
pub async fn screenshot_pages(
    browser: &str,
    data_dir: &Path,
    base_url: &str,
    pages: &[String],
    viewports: &[Viewport],
    timeout_secs: u64,
) -> Result<Vec<CapturedImage>, DomainError> {
    // Um perfil de browser é reutilizado por todos os viewports desta corrida.
    let profile = tempfile::tempdir().map_err(|e| DomainError::Capture(e.to_string()))?;
    let budget_ms = (timeout_secs * 1000).min(10_000);
    let viewports = if viewports.is_empty() {
        vec![Viewport::Desktop]
    } else {
        viewports.to_vec()
    };
    // Páginas/rotas a captar; vazio => apenas a home.
    let pages = if pages.is_empty() {
        vec![String::new()]
    } else {
        pages.to_vec()
    };
    let base = base_url.trim_end_matches('/');
    // A home precisa da barra final: com base path (`/my_bands/`) o servidor
    // recusa `.../my_bands` e responde "did you mean to visit /my_bands/?".
    let with_slash = format!("{base}/");

    let mut images = Vec::new();
    for page in &pages {
        let page_url = if page.trim().is_empty() {
            with_slash.clone()
        } else {
            format!("{base}{page}")
        };
        for viewport in &viewports {
            let (width, height) = viewport.size();
            let shot = data_dir.join(format!("shot-{}.png", uuid::Uuid::now_v7()));

            // Uma página que falha não invalida as restantes (a captura é multi-página).
            let ok = match timeout(
                Duration::from_secs(timeout_secs.saturating_add(60)),
                Command::new(browser)
                    .arg("--headless=new")
                    .arg("--no-sandbox")
                    .arg("--disable-gpu")
                    .arg("--disable-dev-shm-usage")
                    .arg("--hide-scrollbars")
                    .arg("--no-first-run")
                    .arg("--run-all-compositor-stages-before-draw")
                    .arg("--disable-translate")
                    .arg(format!("--user-data-dir={}", profile.path().display()))
                    .arg(format!("--window-size={width},{height}"))
                    .arg(format!("--virtual-time-budget={budget_ms}"))
                    .arg(format!("--screenshot={}", shot.display()))
                    .arg(&page_url)
                    .status(),
            )
            .await
            {
                Ok(Ok(status)) => status.success() && shot.is_file(),
                _ => false,
            };

            if ok {
                images.push(process_image(&shot, data_dir)?);
            }
        }
    }
    if images.is_empty() {
        return Err(DomainError::Capture(
            "nenhuma imagem foi produzida (o browser não capturou nenhuma página)".into(),
        ));
    }
    Ok(images)
}

#[async_trait]
impl MediaCapture for ScreenshotCapture {
    async fn capture(&self, request: CaptureRequest) -> Result<Vec<CapturedImage>, DomainError> {
        let browser = find_browser()
            .ok_or_else(|| DomainError::Capture("Chrome ou Edge não encontrado no sistema".into()))?
            .to_string_lossy()
            .into_owned();
        // Portas já em escuta antes de arrancar o projeto: não devem ser confundidas com o
        // servidor do projeto capturado (a própria app corre em localhost).
        let pre = listening_ports();
        let server = DevServer::start(&request.run_command, &request.working_dir, &self.data_dir)?;
        *self.active_pid.lock().unwrap() = server.pid();

        let result = async {
            // URL automática: se o utilizador não indicou a URL, deteta a porta NOVA do projeto.
            let url = if request.url.trim().is_empty() {
                let candidates: Vec<String> = default_candidates()
                    .into_iter()
                    .filter(|c| {
                        c.rsplit(':')
                            .next()
                            .and_then(|p| p.parse::<u16>().ok())
                            .is_none_or(|port| !pre.contains(&port))
                    })
                    .collect();
                match discover_url(&candidates, request.timeout_secs).await {
                    Ok(u) => u,
                    Err(e) => {
                        let tail = server.log_tail(30);
                        return Err(DomainError::Capture(format!(
                            "{e}\n\n--- últimas linhas do arranque do projeto ---\n{tail}"
                        )));
                    }
                }
            } else {
                request.url.clone()
            };
            probe_ready(&url, request.timeout_secs).await?;

            screenshot_pages(
                &browser,
                &self.data_dir,
                &url,
                &request.pages,
                &request.viewports,
                request.timeout_secs,
            )
            .await
        }
        .await;

        // Garante que o dev server e os seus filhos terminam mesmo em caso de erro.
        server.stop().await?;
        *self.active_pid.lock().unwrap() = None;
        result
    }
}
