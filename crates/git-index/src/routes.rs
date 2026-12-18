//! Deteção heurística de rotas/páginas de um projeto web, a partir da estrutura de
//! ficheiros (Next.js/Remix/Astro/Gatsby — file-based) e de definições de router em
//! código (React Router, Vue Router). Não substitui a inspeção manual: a lista vem
//! sempre editável na UI.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use ignore::WalkBuilder;
use regex::Regex;

fn route_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:path|createRoute|redirect)\s*[:=]\s*["'](/[^"'\r\n]{0,120})["']"#)
            .expect("regex de rotas válida")
    })
}

const CODE_EXTS: &[&str] = &[".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".vue"];

/// Devolve as rotas detetadas (sempre inclui "/"), sem extensão.
pub fn detect_routes(root: &Path) -> Vec<String> {
    let mut routes: BTreeSet<String> = BTreeSet::new();
    routes.insert("/".to_string());

    for entry in WalkBuilder::new(root)
        .standard_filters(true)
        .hidden(true)
        .build()
        .flatten()
    {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();
        let rel = match path.strip_prefix(root) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        let lower = rel.to_lowercase();

        // File-based routing (Next.js / Remix / Gatsby / Astro)
        if let Some(route) = route_from_path(&rel) {
            routes.insert(route);
        }

        // Router em código (React Router / Vue Router) — só ficheiros de código, com limite de tamanho.
        if CODE_EXTS.iter().any(|e| lower.ends_with(e))
            && path
                .metadata()
                .map(|m| m.len() < 1_000_000)
                .unwrap_or(false)
            && let Ok(content) = std::fs::read_to_string(path)
        {
            for cap in route_re().captures_iter(&content) {
                if let Some(m) = cap.get(1) {
                    routes.insert(normalize(m.as_str()));
                }
            }
        }
    }

    // "/" primeiro, depois por comprimento (páginas principais antes de sub-rotas).
    let mut out: Vec<String> = routes.into_iter().collect();
    out.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    out
}

/// Converte um caminho de ficheiro Next.js/Remix em rota quando aplicável.
fn route_from_path(rel: &str) -> Option<String> {
    // App router: app/**/page.* | src/app/**/page.*
    for prefix in ["app/", "src/app/"] {
        if let Some(rest) = rel.strip_prefix(prefix) {
            let fname = rest.rsplit('/').next().unwrap_or("");
            if matches!(strip_ext(fname), "page" | "route") {
                let dir = &rest[..rest.len() - fname.len()];
                let cleaned: Vec<&str> = dir
                    .trim_matches('/')
                    .split('/')
                    .filter(|s| !s.is_empty() && !(s.starts_with('(') && s.ends_with(')')))
                    .collect();
                return Some(normalize(&format!("/{}", cleaned.join("/"))));
            }
        }
    }
    // Pages router: pages/** | src/pages/**
    for prefix in ["pages/", "src/pages/"] {
        if let Some(rest) = rel.strip_prefix(prefix)
            && has_ext(rest)
        {
            return Some(normalize(&format!("/{}", strip_ext(rest))));
        }
    }
    None
}

fn strip_ext(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) => &name[..dot],
        None => name,
    }
}

fn has_ext(name: &str) -> bool {
    match name.rfind('.') {
        Some(dot) => {
            let ext = &name[dot..];
            CODE_EXTS.contains(&ext) || matches!(ext, ".mdx" | ".md")
        }
        None => false,
    }
}

fn normalize(route: &str) -> String {
    let mut r = route.trim().trim_end_matches('/');
    if r.is_empty() {
        return "/".to_string();
    }
    r = r.trim_start_matches('/');
    if r.is_empty() || r == "index" {
        return "/".to_string();
    }
    if let Some(stripped) = r.strip_suffix("/index") {
        r = stripped.trim_start_matches('/');
    }
    if r.is_empty() {
        "/".to_string()
    } else {
        format!("/{r}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_index_e_barras() {
        assert_eq!(normalize("/"), "/");
        assert_eq!(normalize("/index"), "/");
        assert_eq!(normalize("about"), "/about");
        assert_eq!(normalize("/about/"), "/about");
    }

    #[test]
    fn deteta_rotas_nextjs_por_ficheiro() {
        let dir = tempfile::tempdir().unwrap();
        let pages = dir.path().join("pages");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::write(pages.join("index.tsx"), "").unwrap();
        std::fs::write(pages.join("about.tsx"), "").unwrap();
        let app = dir.path().join("app").join("dashboard");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("page.tsx"), "").unwrap();

        let routes = detect_routes(dir.path());
        assert!(routes.contains(&"/".to_string()));
        assert!(routes.contains(&"/about".to_string()));
        assert!(routes.contains(&"/dashboard".to_string()));
    }

    #[test]
    fn deteta_rotas_react_router_em_codigo() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("App.tsx"),
            r#"<Route path="/" element={<Home/>}/><Route path='/settings' element={<S/>}/>"#,
        )
        .unwrap();
        let routes = detect_routes(dir.path());
        assert!(routes.contains(&"/".to_string()));
        assert!(routes.contains(&"/settings".to_string()));
    }
}
