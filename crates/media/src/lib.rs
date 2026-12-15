//! Captura de ecrã e processamento de imagens (F4).

mod browser;
mod capture;
mod pipeline;
mod runner;

pub use browser::find_browser;
pub use capture::ScreenshotCapture;
pub use pipeline::process_image;
pub use runner::{DevServer, probe_ready};
