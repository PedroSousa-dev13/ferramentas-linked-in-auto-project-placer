use std::path::PathBuf;

/// 🔎 ADR-010: usar o Chrome/Edge instalado, sem embedar Chromium no instalador.
const CANDIDATES: &[&str] = &[
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
];

pub fn find_browser() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("CHROME_PATH") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    CANDIDATES
        .iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procurar_browser_nao_panica() {
        let _ = find_browser();
    }
}
