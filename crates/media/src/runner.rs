use std::path::Path;
use std::process::Stdio;

use chrono::Utc;
use domain::DomainError;
use tokio::process::{Child, Command};
use tokio::time::{Duration, sleep, timeout};

/// Processo do projeto. Nunca é usado `shell: true` (ADR-008 / gate G2).
#[derive(Debug)]
pub struct DevServer {
    child: Child,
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

        let child = Command::new(program)
            .args(args)
            .current_dir(working_dir)
            .stdout(Stdio::from(stdout_log))
            .stderr(Stdio::from(stderr_log))
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                DomainError::Capture(format!("não foi possível arrancar {program}: {e}"))
            })?;

        Ok(Self { child })
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// Mata também os processos filhos (importante para `npm run dev` no Windows).
    pub async fn stop(mut self) -> Result<(), DomainError> {
        let pid = self.child.id();
        let _ = self.child.kill().await;
        if let Some(pid) = pid {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .status()
                .await;
        }
        Ok(())
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn comando_vazio_e_recusado() {
        let dir = tempfile::tempdir().unwrap();
        let err = DevServer::start(&[], dir.path().to_str().unwrap(), dir.path()).unwrap_err();
        assert!(err.to_string().contains("vazio"));
    }
}
