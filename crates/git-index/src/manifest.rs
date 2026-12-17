//! Leitura de manifestos do projeto — o que o agente de captura precisa de saber
//! para escolher o comando de arranque certo (os scripts existem de facto?).

use std::path::Path;

/// Scripts declarados no `package.json`, como pares `(nome, comando)`.
/// Devolve vazio se não houver package.json ou se não tiver `scripts`.
pub fn package_scripts(root: &Path) -> Vec<(String, String)> {
    let path = root.join("package.json");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return Vec::new();
    };
    value
        .get("scripts")
        .and_then(|s| s.as_object())
        .map(|obj| {
            obj.iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str().map(str::to_owned).unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// O gestor de pacotes pela lockfile: bun, pnpm, yarn ou npm (por omissão).
pub fn package_manager(root: &Path) -> &'static str {
    if root.join("bun.lock").is_file() || root.join("bun.lockb").is_file() {
        "bun"
    } else if root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if root.join("yarn.lock").is_file() {
        "yarn"
    } else {
        "npm"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, content: &str) {
        std::fs::write(dir.join(name), content).unwrap();
    }

    #[test]
    fn le_scripts_do_package_json() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"name":"x","scripts":{"dev":"vite","build":"vite build","preview":"vite preview"}}"#,
        );
        let scripts = package_scripts(dir.path());
        assert_eq!(scripts.len(), 3);
        assert!(scripts.iter().any(|(n, c)| n == "dev" && c == "vite"));
        assert!(scripts.iter().any(|(n, _)| n == "preview"));
    }

    #[test]
    fn sem_package_json_devolve_vazio() {
        let dir = tempfile::tempdir().unwrap();
        assert!(package_scripts(dir.path()).is_empty());
    }

    #[test]
    fn gestor_pela_lockfile() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(package_manager(dir.path()), "npm");
        write(dir.path(), "bun.lock", "");
        assert_eq!(package_manager(dir.path()), "bun");
        let dir2 = tempfile::tempdir().unwrap();
        write(dir2.path(), "pnpm-lock.yaml", "");
        assert_eq!(package_manager(dir2.path()), "pnpm");
    }
}