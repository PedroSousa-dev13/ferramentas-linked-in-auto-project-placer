//! Captura de ecrã e processamento de imagens (F4).

mod browser;
mod capture;
mod pipeline;
mod runner;
mod static_site;

pub use browser::find_browser;
pub use capture::{
    ScreenshotCapture, prepare_server, run_to_completion, screenshot_pages,
};
pub use pipeline::process_image;
pub use runner::{
    DevServer, default_candidates, discover_url, listener_pid, listening_ports, probe_ready,
    url_from_log,
};
pub use static_site::StaticSite;
