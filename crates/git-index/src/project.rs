//! Inspeção do projeto em disco, no momento da captura (ADR-020): tipo de
//! projeto, scripts, gestor de pacotes, output servível e README — lidos agora,
//! não do snapshot da indexação (que pode estar velho).

use std::path::Path;

use crate::manifest::{package_manager, package_scripts};

/// Pastas de output estático, por ordem de preferência.
const STATIC_DIRS: &[&str] = &["dist", "build", "out", "public", "docs"];

/// Scripts que arrancam um servidor de desenvolvimento.
const SERVER_SCRIPTS: &[&str] = &["dev", "start", "serve"];

/// Tipo de projeto, derivado dos dados vivos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    /// Tem script de servidor de desenvolvimento (dev/start/serve).
    WebApp,
    /// Sem servidor de dev, mas com output servível: já existe em disco ou
    /// resulta de um script de build.
    StaticSite,
    /// Extensão, biblioteca, CLI — nada para servir.
    Other,
}

impl ProjectKind {
    /// Rótulo em PT-PT para o contexto do agente e para a mensagem final.
    pub fn label(self) -> &'static str {
        match self {
            Self::WebApp => "web app (tem servidor de desenvolvimento)",
            Self::StaticSite => "site estático (tem output servível, sem servidor de dev)",
            Self::Other => "extensão/biblioteca/CLI (nada para servir como web)",
        }
    }
}

/// Factos do projeto lidos de disco no instante da captura.
#[derive(Debug, Clone)]
pub struct ProjectFacts {
    pub kind: ProjectKind,
    /// Sugestões de arranque dos manifestos, sem as tags do git (ruído).
    pub run_hints: Vec<String>,
    /// Scripts do `package.json` como pares `(nome, comando)`.
    pub scripts: Vec<(String, String)>,
    /// Gestor de pacotes pela lockfile (bun/pnpm/yarn/npm).
    pub package_manager: &'static str,
    /// Pasta de output servível que existe agora em disco.
    pub static_dir: Option<&'static str>,
    /// Script que constrói o output estático, quando a pasta ainda não existe.
    pub build_script: Option<String>,
    /// Início do README, para dar contexto ao agente.
    pub readme_head: Option<String>,
}

impl ProjectFacts {
    /// `true` se há um comando de servidor de desenvolvimento conhecido.
    pub fn has_server_script(&self) -> bool {
        matches!(self.kind, ProjectKind::WebApp)
    }
}

/// Primeira pasta de output servível que existe em disco (ordem de preferência:
/// `dist`, `build`, `out`, `public`, `docs`).
pub fn existing_static_dir(root: &Path) -> Option<&'static str> {
    STATIC_DIRS
        .iter()
        .find(|dir| root.join(dir).is_dir())
        .copied()
}

/// Lê o projeto em disco e deriva os factos para o agente de captura.
pub fn inspect(root: &Path) -> ProjectFacts {
    let scripts = package_scripts(root);
    let package_manager = package_manager(root);
    let server_script = scripts
        .iter()
        .find(|(name, _)| SERVER_SCRIPTS.contains(&name.as_str()));
    let build_script = scripts
        .iter()
        .find(|(name, _)| name == "build")
        .map(|(name, _)| name.clone());
    let static_dir = existing_static_dir(root);

    let kind = if server_script.is_some() {
        ProjectKind::WebApp
    } else if static_dir.is_some() || build_script.is_some() {
        ProjectKind::StaticSite
    } else {
        ProjectKind::Other
    };

    let mut run_hints = Vec::new();
    if let Some((name, _)) = server_script {
        run_hints.push(format!("{package_manager} run {name}"));
    }
    if let Some(build) = &build_script {
        run_hints.push(format!(
            "{package_manager} run {build} (constrói o output; não é um servidor)"
        ));
    }
    run_hints.extend(manifest_hints(root));

    ProjectFacts {
        kind,
        run_hints,
        scripts,
        package_manager,
        static_dir,
        build_script,
        readme_head: readme_head(root),
    }
}

/// Sugestões dos manifestos que não são Node (o que o indexador também sabe).
fn manifest_hints(root: &Path) -> Vec<String> {
    let mut hints = Vec::new();
    if root.join("Cargo.toml").is_file() {
        hints.push("cargo run".to_owned());
    }
    if root.join("go.mod").is_file() {
        hints.push("go run .".to_owned());
    }
    if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
        hints.push("python -m main".to_owned());
    }
    if root.join("Makefile").is_file() || root.join("makefile").is_file() {
        hints.push("make dev".to_owned());
    }
    if root.join("docker-compose.yml").is_file() || root.join("docker-compose.yaml").is_file() {
        hints.push("docker compose up".to_owned());
    }
    hints
}

/// Primeiros ~1500 caracteres do README da raiz, se existir.
fn readme_head(root: &Path) -> Option<String> {
    let entry = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.to_ascii_lowercase().starts_with("readme"))
        })?;
    let text = std::fs::read_to_string(&entry).ok()?;
    let head: String = text.chars().take(1500).collect();
    (!head.trim().is_empty()).then_some(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, content: &str) {
        let target = dir.join(name);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    #[test]
    fn web_app_tem_script_de_servidor() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"scripts":{"dev":"vite","build":"vite build"}}"#,
        );
        let facts = inspect(dir.path());
        assert_eq!(facts.kind, ProjectKind::WebApp);
        assert!(facts.has_server_script());
        assert_eq!(facts.run_hints[0], "npm run dev");
    }

    #[test]
    fn site_estatico_so_tem_build() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"scripts":{"build":"vite build"}}"#,
        );
        let facts = inspect(dir.path());
        assert_eq!(facts.kind, ProjectKind::StaticSite);
        assert_eq!(facts.build_script.as_deref(), Some("build"));
        assert_eq!(facts.static_dir, None);
        assert!(facts.run_hints.iter().any(|h| h.contains("npm run build")));
    }

    #[test]
    fn site_estatico_com_output_existente() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "package.json", r#"{"scripts":{"build":"x"}}"#);
        std::fs::create_dir_all(dir.path().join("dist")).unwrap();
        let facts = inspect(dir.path());
        assert_eq!(facts.kind, ProjectKind::StaticSite);
        assert_eq!(facts.static_dir, Some("dist"));
    }

    #[test]
    fn extensao_sem_servidor_nem_output_e_outro() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"name":"ext","scripts":{"lint":"eslint"}}"#,
        );
        let facts = inspect(dir.path());
        assert_eq!(facts.kind, ProjectKind::Other);
        assert!(facts.static_dir.is_none());
        assert!(facts.build_script.is_none());
    }

    #[test]
    fn prefere_dist_a_public_na_ordem_das_pastas() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "package.json", r#"{"scripts":{"build":"x"}}"#);
        std::fs::create_dir_all(dir.path().join("public")).unwrap();
        assert_eq!(inspect(dir.path()).static_dir, Some("public"));
        std::fs::create_dir_all(dir.path().join("dist")).unwrap();
        assert_eq!(inspect(dir.path()).static_dir, Some("dist"));
    }

    #[test]
    fn le_o_inicio_do_readme() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "README.md",
            "# Extensao\n\nBloqueia sites maliciosos.\n",
        );
        let facts = inspect(dir.path());
        assert!(facts.readme_head.unwrap().contains("Bloqueia sites"));
    }

    #[test]
    fn hints_vivos_sem_tags_do_git() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Cargo.toml", "[package]\nname=\"x\"\n");
        let facts = inspect(dir.path());
        assert_eq!(facts.kind, ProjectKind::Other);
        assert_eq!(facts.run_hints, vec!["cargo run".to_string()]);
        assert!(facts.run_hints.iter().all(|h| !h.starts_with("tag:")));
    }

    #[test]
    fn gestor_bun_aparece_no_hint() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "package.json", r#"{"scripts":{"dev":"vite"}}"#);
        write(dir.path(), "bun.lock", "");
        let facts = inspect(dir.path());
        assert_eq!(facts.run_hints[0], "bun run dev");
    }
}
