#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use chrono::Utc;
use domain::DomainError;
use tokio::process::{Child, Command};
use tokio::time::{Duration, sleep, timeout};

/// Processo do projeto. Nunca é usado `shell: true` (ADR-008 / gate G2).
#[derive(Debug)]
pub struct DevServer {
    child: Child,
    log_path: PathBuf,
    port: Option<u16>,
}

impl DevServer {
    pub fn start(
        command: &[String],
        working_dir: &str,
        data_dir: &Path,
    ) -> Result<Self, DomainError> {
        let (program, args) = command
            .split_first()
            .filter(|(program, _)| !program.trim().is_empty())
            .ok_or_else(|| DomainError::Capture("comando de arranque vazio".into()))?;

        let logs = data_dir.join("logs");
        std::fs::create_dir_all(&logs).map_err(|e| DomainError::Storage(e.to_string()))?;
        let log_path = logs.join(format!("capture-{}.log", Utc::now().timestamp_millis()));
        let stdout_log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let stderr_log = stdout_log
            .try_clone()
            .map_err(|e| DomainError::Storage(e.to_string()))?;

        // Tenta correr o binário diretamente. No Windows, ferramentas como npm/npx/yarn são
        // `.cmd`, que o CreateProcess não resolve ("program not found"); nesse caso
        // (NotFound) repetimos via `cmd /C`. O comando continua a ser o confirmado pelo
        // utilizador (gate G2 / ADR-008) — `cmd /C` é só o mecanismo para achar o `.cmd`.
        let child = match spawn_command(working_dir, &stdout_log, &stderr_log, program, args, false)
        {
            Ok(child) => child,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && cfg!(windows) => {
                spawn_command(working_dir, &stdout_log, &stderr_log, program, args, true).map_err(
                    |e| DomainError::Capture(format!("não foi possível arrancar {program}: {e}")),
                )?
            }
            Err(e) => {
                return Err(DomainError::Capture(format!(
                    "não foi possível arrancar {program}: {e}"
                )));
            }
        };

        Ok(Self {
            child,
            log_path,
            port: None,
        })
    }

    /// Regista a porta em que o servidor acabou por servir. Necessário para a
    /// paragem: gestores como o `bun` lançam o servidor como filho e, quando o
    /// pai morre, o servidor fica órfão — mata-se pelo listener da porta.
    pub fn remember_port(&mut self, port: u16) {
        self.port = Some(port);
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// `true` se o processo do servidor já terminou — o arranque falhou (ex.:
    /// `npm error Missing script`). Evita esperar o timeout todo por uma porta
    /// que nunca vai abrir.
    pub fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    /// Caminho do log de arranque deste dev server.
    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    /// Últimas `lines` linhas do log de arranque (para diagnóstico quando a captura falha).
    pub fn log_tail(&self, lines: usize) -> String {
        let content = std::fs::read_to_string(&self.log_path).unwrap_or_default();
        let all: Vec<&str> = content.lines().collect();
        let start = all.len().saturating_sub(lines);
        // Nunca devolver segredos que o processo possa ter imprimido.
        domain::redact_secrets(&all[start..].join("\n"))
    }

    /// Mata também os processos filhos (importante para `npm run dev` no Windows)
    /// e quem ficou a escutar a porta do projeto (filhos órfãos do gestor).
    pub async fn stop(mut self) -> Result<(), DomainError> {
        let pid = self.child.id();
        let _ = self.child.kill().await;
        if let Some(pid) = pid {
            let _ = hidden_tokio(kill_no_window(Command::new("taskkill").args([
                "/T",
                "/F",
                "/PID",
                &pid.to_string(),
            ])))
            .status()
            .await;
        }
        if let Some(port) = self.port
            && let Some(listener) = listener_pid(port)
            && Some(listener) != pid
        {
            let _ = hidden_tokio(kill_no_window(Command::new("taskkill").args([
                "/F",
                "/PID",
                &listener.to_string(),
            ])))
            .status()
            .await;
        }
        Ok(())
    }
}

/// Cria o processo do projeto. `via_cmd=true` prefixa `cmd /C` — necessário no Windows
/// para ferramentas distribuídas como `.cmd` (npm, npx, yarn…), que o CreateProcess não acha.
fn spawn_command(
    working_dir: &str,
    stdout_log: &std::fs::File,
    stderr_log: &std::fs::File,
    program: &str,
    args: &[String],
    via_cmd: bool,
) -> std::io::Result<Child> {
    let mut command = if via_cmd {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(program);
        c
    } else {
        Command::new(program)
    };
    command
        .args(args)
        .current_dir(working_dir)
        .stdout(Stdio::from(stdout_log.try_clone()?))
        .stderr(Stdio::from(stderr_log.try_clone()?))
        .kill_on_drop(true)
        .spawn()
}

/// Espera até o servidor responder 2xx, com timeout configurável.
pub async fn probe_ready(url: &str, timeout_secs: u64) -> Result<(), DomainError> {
    let client = reqwest::Client::new();
    let wait = timeout(Duration::from_secs(timeout_secs), async {
        loop {
            if let Ok(response) = client.get(url).send().await
                && response.status().is_success()
            {
                return;
            }
            sleep(Duration::from_millis(500)).await;
        }
    });
    wait.await
        .map_err(|_| DomainError::Capture(format!("o servidor em {url} não ficou pronto a tempo")))
}

/// Portas de dev mais comuns, para auto-detetar a URL quando o utilizador não a indica.
pub fn default_candidates() -> Vec<String> {
    [
        5173, 4173, 3000, 3001, 8080, 8000, 4200, 4321, 5000, 8001, 8888, 9000,
    ]
    .into_iter()
    .map(|port| format!("http://localhost:{port}"))
    .collect()
}

/// Corre as candidatas até uma responder 2xx — auto-detetar onde o projeto serviu.
pub async fn discover_url(candidates: &[String], timeout_secs: u64) -> Result<String, DomainError> {
    let client = reqwest::Client::new();
    let wait = timeout(Duration::from_secs(timeout_secs), async {
        loop {
            for url in candidates {
                if let Ok(response) = client.get(url).send().await
                    && response.status().is_success()
                {
                    return url.clone();
                }
            }
            sleep(Duration::from_millis(500)).await;
        }
    });
    wait.await.map_err(|_| {
        DomainError::Capture(format!(
            "não detetei a URL: nenhuma porta respondeu em {timeout_secs}s ({})",
            candidates.join(", ")
        ))
    })
}

/// Portas TCP já em escuta. Serve para a auto-deteçao de porta não confundir a app
/// anfitriã (que também corre em localhost) com o servidor do projeto capturado.
pub fn listening_ports() -> std::collections::BTreeSet<u16> {
    let mut set = std::collections::BTreeSet::new();
    if let Ok(out) = hidden_std(std::process::Command::new("netstat").arg("-ano")).output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4
                && (cols[0] == "TCP" || cols[0] == "TCP6")
                && let Some(addr) = cols.get(1)
                && let Some(port) = addr.rsplit(':').next()
                && let Ok(p) = port.parse::<u16>()
            {
                set.insert(p);
            }
        }
    }
    set
}

/// PID do processo que escuta numa porta (Windows: `netstat -ano`), se existir.
pub fn listener_pid(port: u16) -> Option<u32> {
    let out = hidden_std(std::process::Command::new("netstat").arg("-ano"))
        .output()
        .ok()?;
    let needle = format!(":{port}");
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4
            && (cols[0] == "TCP" || cols[0] == "TCP6")
            && let Some(addr) = cols.get(1)
            && addr.ends_with(&needle)
            && let Ok(pid) = cols[3].parse::<u32>()
        {
            return Some(pid);
        }
    }
    None
}

/// Comando sem janela de consola visível (CREATE_NO_WINDOW no Windows).
fn hidden_std(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    #[cfg(not(windows))]
    let _ = command;
    command
}

/// O mesmo, para comandos assíncronos.
fn hidden_tokio(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    #[cfg(not(windows))]
    let _ = command;
    command
}

/// `taskkill` sem stderr: o processo-mãe pode já ter saído e o erro não interessa.
fn kill_no_window(command: &mut Command) -> &mut Command {
    command.stderr(Stdio::null()).stdout(Stdio::null())
}

/// Remove sequências de escape ANSI de uma linha de log — o Vite colore a porta
/// (`http://localhost:\x1b[1m5368\x1b[22m/my_bands/`) e isso parte a leitura.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // Consumidores: ESC [ ... letrafinal (CSI) ou ESC ] ... BEL (OSC).
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if n.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if n == '\u{7}' {
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Procura no log do servidor a primeira URL local que ele anunciou. É a fonte
/// mais fiável: traz **a porta e o base path** (o Vite serve em
/// `http://localhost:5368/my_bands/`, o Next/CRA em `http://localhost:3000`).
pub fn url_from_log(path: &std::path::Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let text = strip_ansi(&content);
    // Ordem de preferência: localhost, 127.0.0.1, [::1].
    for host in ["localhost", "127.0.0.1", "[::1]"] {
        let mut rest = text.as_str();
        while let Some(idx) = rest.find(&format!("http://{host}")) {
            let tail = &rest[idx..];
            // A URL vai até ao primeiro espaço/newline/caractere de controlo.
            let end = tail.find(|c: char| c.is_whitespace()).unwrap_or(tail.len());
            let candidate = &tail[..end];
            // Tem de ter porta; se não tiver, não serve nada.
            let after = &candidate[format!("http://{host}").len()..];
            if after.starts_with(':')
                && after[1..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .count()
                    > 0
            {
                return Some(candidate.to_owned());
            }
            rest = &tail[1..];
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn comando_vazio_e_recusado() {
        let dir = tempfile::tempdir().unwrap();
        let err = DevServer::start(&[], dir.path().to_str().unwrap(), dir.path()).unwrap_err();
        assert!(err.to_string().contains("vazio"));
    }

    #[test]
    fn le_url_com_porta_e_base_path_do_log_do_vite() {
        // O Vite colore a porta com ANSI — o parser tem de limpar isso.
        let raw = "\u{1b}[32m\u{1b}[1mVITE\u{1b}[22m v8.3.8\u{1b}[39m ready\n\n  \u{1b}[32m➜\u{1b}[39m  \u{1b}[1mLocal\u{1b}[22m:   \u{1b}[36mhttp://localhost:\u{1b}[1m5368\u{1b}[22m/my_bands/\u{1b}[39m\n";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture-test.log");
        std::fs::write(&path, raw).unwrap();
        assert_eq!(
            url_from_log(&path).as_deref(),
            Some("http://localhost:5368/my_bands/")
        );
    }

    #[test]
    fn le_url_simples_do_next_e_cra() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture-test.log");
        std::fs::write(&path, "- Local:        http://localhost:3000\n").unwrap();
        assert_eq!(
            url_from_log(&path).as_deref(),
            Some("http://localhost:3000")
        );
    }

    #[test]
    fn log_sem_url_devolve_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capture-test.log");
        std::fs::write(&path, "a compilar...\nainda nada\n").unwrap();
        assert_eq!(url_from_log(&path), None);
    }
}
