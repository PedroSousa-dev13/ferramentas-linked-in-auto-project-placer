use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use domain::{CaptureRequest, CapturedImage, DomainError, MediaCapture};
use tokio::process::Command;
use tokio::time::timeout;

use crate::browser::find_browser;
use crate::pipeline::process_image;
use crate::runner::{DevServer, probe_ready};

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

#[async_trait]
impl MediaCapture for ScreenshotCapture {
    async fn capture(&self, request: CaptureRequest) -> Result<Vec<CapturedImage>, DomainError> {
        let browser = find_browser().ok_or_else(|| {
            DomainError::Capture("Chrome ou Edge não encontrado no sistema".into())
        })?;
        let server = DevServer::start(&request.run_command, &request.working_dir, &self.data_dir)?;
        *self.active_pid.lock().unwrap() = server.pid();

        let result = async {
            probe_ready(&request.url, request.timeout_secs).await?;

            let (width, height) = request.viewport.size();
            let shot = self
                .data_dir
                .join(format!("shot-{}.png", uuid::Uuid::now_v7()));
            let profile = tempfile::tempdir().map_err(|e| DomainError::Capture(e.to_string()))?;
            let budget_ms = (request.timeout_secs * 1000).min(10_000);

            let status = timeout(
                Duration::from_secs(request.timeout_secs),
                Command::new(&browser)
                    .arg("--headless")
                    .arg("--disable-gpu")
                    .arg("--hide-scrollbars")
                    .arg("--no-first-run")
                    .arg(format!("--user-data-dir={}", profile.path().display()))
                    .arg(format!("--window-size={width},{height}"))
                    .arg(format!("--virtual-time-budget={budget_ms}"))
                    .arg(format!("--screenshot={}", shot.display()))
                    .arg(&request.url)
                    .status(),
            )
            .await
            .map_err(|_| DomainError::Capture("o browser demorou demais".into()))?
            .map_err(|e| DomainError::Capture(e.to_string()))?;

            if !status.success() || !shot.is_file() {
                return Err(DomainError::Capture(
                    "o browser não produziu uma captura".into(),
                ));
            }
            process_image(&shot, &self.data_dir)
        }
        .await;

        // Garante que o dev server e os seus filhos terminam mesmo em caso de erro.
        server.stop().await?;
        *self.active_pid.lock().unwrap() = None;
        result.map(|image| vec![image])
    }
}
