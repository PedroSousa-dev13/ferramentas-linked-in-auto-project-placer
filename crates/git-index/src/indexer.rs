use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{DomainError, FileEntry, ProjectId, ProjectIndexer, Snapshot, new_id};
use git2::Sort;
use ignore::WalkBuilder;
use regex::RegexSet;
use sha2::{Digest, Sha256};

fn secret_patterns() -> &'static RegexSet {
    static PATTERNS: OnceLock<RegexSet> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        RegexSet::new([
            r"sk-[A-Za-z0-9]{16,}",
            r"nvapi-[A-Za-z0-9_-]{16,}",
            r"ghp_[A-Za-z0-9]{20,}",
            r"AKIA[0-9A-Z]{16}",
            r"AIza[0-9A-Za-z_-]{30,}",
            r#"(?i)(api[_-]?key|password|secret)\s*=\s*['"][^'"]{8,}['"]"#,
        ])
        .expect("padrões de segredos válidos")
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexOptions {
    pub max_files: usize,
    pub max_context_bytes: u64,
    pub max_file_bytes: u64,
}

impl Default for IndexOptions {
    fn default() -> Self {
        Self {
            max_files: 5_000,
            max_context_bytes: 5_000_000,
            max_file_bytes: 1_000_000,
        }
    }
}

type WalkResult = (Vec<FileEntry>, Vec<String>, Vec<String>);

#[derive(Debug, Default)]
pub struct GitIndexer {
    options: IndexOptions,
}

impl GitIndexer {
    pub fn new(options: IndexOptions) -> Self {
        Self { options }
    }

    fn git_info(&self, root: &Path) -> (Vec<String>, Vec<String>) {
        let mut commits = Vec::new();
        let mut tags = Vec::new();

        let Ok(repo) = git2::Repository::open(root) else {
            return (commits, tags);
        };

        if let Ok(names) = repo.tag_names(None) {
            for tag in names.iter().flatten().take(10) {
                tags.push(tag.to_owned());
            }
        }

        if let Ok(mut walk) = repo.revwalk()
            && walk.push_head().is_ok()
        {
            let _ = walk.set_sorting(Sort::TIME);
            for oid in walk.take(10).flatten() {
                if let Ok(commit) = repo.find_commit(oid) {
                    let short = commit.id().to_string()[..7].to_owned();
                    let when = DateTime::from_timestamp(commit.time().seconds(), 0)
                        .unwrap_or_else(Utc::now)
                        .to_rfc3339();
                    let summary = commit.summary().unwrap_or("").to_owned();
                    commits.push(format!("{short} {when} {summary}"));
                }
            }
        }

        (commits, tags)
    }

    fn walk(&self, root: &Path) -> Result<WalkResult, DomainError> {
        let mut files = Vec::new();
        let mut stack = BTreeSet::new();
        let mut hints = BTreeSet::new();
        let mut used_bytes = 0u64;

        let walker = WalkBuilder::new(root)
            .standard_filters(true)
            .hidden(false)
            .git_ignore(true)
            .git_exclude(true)
            .parents(true)
            .max_depth(Some(8))
            .build();

        for entry in walker {
            if files.len() >= self.options.max_files {
                break;
            }
            let entry = entry.map_err(|e| DomainError::Storage(e.to_string()))?;
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }

            let path = entry.path();
            let rel = path.strip_prefix(root).unwrap_or(path);
            let rel_string = rel.to_string_lossy().replace('\\', "/");
            if rel.components().any(|c| c.as_os_str() == ".git") {
                continue;
            }

            let name = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let lower = name.to_ascii_lowercase();
            let mut reason: Option<String> = None;
            let mut blocked = false;

            if lower.starts_with(".env") {
                blocked = true;
                reason = Some("ficheiro de ambiente: nunca incluir".to_owned());
            }

            let size = entry.metadata().ok().map(|m| m.len()).unwrap_or(0);
            let mut excerpt: Option<String> = None;
            if !blocked && size <= self.options.max_file_bytes {
                if let Ok(bytes) = std::fs::read(path) {
                    let sample = &bytes[..bytes.len().min(65_536)];
                    if sample.contains(&0) {
                        reason = Some("binário: sem excerpt".to_owned());
                    } else {
                        let text = String::from_utf8_lossy(sample).into_owned();
                        if secret_patterns().is_match(&text) {
                            blocked = true;
                            reason = Some("possível segredo detetado".to_owned());
                        } else {
                            excerpt = Some(text);
                        }
                    }
                }
            } else if size > self.options.max_file_bytes {
                reason = Some("ficheiro acima do limite de inclusão".to_owned());
            }

            let mut included = !blocked && excerpt.is_some();
            if included && used_bytes + size > self.options.max_context_bytes {
                included = false;
                excerpt = None;
                reason = Some("limite de contexto atingido".to_owned());
            }
            if included {
                used_bytes += size;
            }

            self.detect_manifest(&lower, excerpt.as_deref(), &mut stack, &mut hints);

            files.push(FileEntry {
                path: rel_string,
                language: language_of(name),
                size_bytes: size,
                excerpt,
                rank: rank_path(rel, name, lower.as_str()),
                included,
                blocked,
                reason,
            });
        }

        Ok((
            files,
            stack.into_iter().collect(),
            hints.into_iter().collect(),
        ))
    }

    fn detect_manifest(
        &self,
        lower: &str,
        content: Option<&str>,
        stack: &mut BTreeSet<String>,
        hints: &mut BTreeSet<String>,
    ) {
        match lower {
            "cargo.toml" => {
                stack.insert("Rust".into());
                hints.insert("cargo run".into());
            }
            "package.json" => {
                stack.insert("JavaScript/TypeScript".into());
                let scripts = content
                    .and_then(|c| serde_json::from_str::<serde_json::Value>(c).ok())
                    .and_then(|v| v.get("scripts").cloned());
                // Sem dev/start/serve, "npm install" era um hint enganador (ADR-020):
                // reflecte a realidade — o build se existir, ou nada.
                let command = ["dev", "start", "serve"]
                    .into_iter()
                    .find(|key| scripts.as_ref().and_then(|s| s.get(*key)).is_some())
                    .map(|key| format!("npm run {key}"))
                    .or_else(|| {
                        scripts
                            .as_ref()
                            .and_then(|s| s.get("build"))
                            .map(|_| "npm run build".to_owned())
                    });
                if let Some(command) = command {
                    hints.insert(command);
                }
            }
            "pyproject.toml" => {
                stack.insert("Python".into());
                let name = content
                    .and_then(|c| c.parse::<toml::Value>().ok())
                    .and_then(|v| {
                        v.get("project")
                            .and_then(|p| p.get("name"))
                            .and_then(|n| n.as_str())
                            .map(str::to_owned)
                    });
                hints.insert(
                    name.map(|n| format!("python -m {n}"))
                        .unwrap_or_else(|| "python -m main".to_owned()),
                );
            }
            "requirements.txt" => {
                stack.insert("Python".into());
                hints.insert("python -m main".into());
            }
            "go.mod" => {
                stack.insert("Go".into());
                hints.insert("go run .".into());
            }
            "makefile" => {
                hints.insert("make dev".into());
            }
            "docker-compose.yml" | "docker-compose.yaml" => {
                stack.insert("Docker".into());
                hints.insert("docker compose up".into());
            }
            _ => {
                if lower.ends_with(".rs") {
                    stack.insert("Rust".into());
                } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
                    stack.insert("TypeScript".into());
                } else if lower.ends_with(".py") {
                    stack.insert("Python".into());
                }
            }
        }
    }
}

fn language_of(name: &str) -> Option<String> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    let language = match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" => "javascript",
        "py" => "python",
        "go" => "go",
        "toml" | "yml" | "yaml" | "json" => "config",
        "md" => "markdown",
        _ => "outro",
    };
    Some(language.to_owned())
}

fn rank_path(rel: &Path, name: &str, lower: &str) -> i32 {
    if lower.starts_with("readme") {
        return 100;
    }
    if matches!(
        lower,
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "go.mod"
            | "makefile"
            | "docker-compose.yml"
            | "requirements.txt"
    ) {
        return 90;
    }
    let in_src = rel.components().any(|c| c.as_os_str() == "src");
    if in_src && matches!(lower, "main.rs" | "lib.rs" | "index.ts" | "main.py") {
        return 80;
    }
    if lower.contains("test") || rel.components().any(|c| c.as_os_str() == "tests") {
        return 30;
    }
    if lower.contains("lock") {
        return 20;
    }
    match name.rsplit_once('.').map(|(_, e)| e) {
        Some("rs" | "ts" | "tsx" | "js" | "py" | "go") => 60,
        _ => 10,
    }
}

#[async_trait]
impl ProjectIndexer for GitIndexer {
    async fn index(&self, project_id: ProjectId, path: &str) -> Result<Snapshot, DomainError> {
        let root = Path::new(path);
        if !root.is_dir() {
            return Err(DomainError::Storage(format!("pasta inexistente: {path}")));
        }

        let (mut files, stack, mut hints) = self.walk(root)?;
        let (commits, tags) = self.git_info(root);
        hints.extend(tags.into_iter().map(|t| format!("tag: {t}")));
        files.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.path.cmp(&b.path)));

        let mut hasher = Sha256::new();
        for file in files.iter().filter(|f| f.included && !f.blocked) {
            hasher.update(file.path.as_bytes());
            if let Some(excerpt) = &file.excerpt {
                hasher.update(excerpt.as_bytes());
            }
        }
        let hash: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();

        Ok(Snapshot {
            id: new_id(),
            project_id,
            hash,
            created_at: Utc::now(),
            stack,
            run_hints: hints,
            commits_json: commits.join("\n"),
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, name: &str, content: &str) {
        let target = path.join(name);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, content).unwrap();
    }

    fn init_repo(dir: &Path) {
        let repo = git2::Repository::init(dir).unwrap();
        let mut index = repo.index().unwrap();
        index
            .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "commit inicial", &tree, &[])
            .unwrap();
    }

    #[tokio::test]
    async fn indexa_repo_com_manifests_segredos_e_historico() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "README.md", "# Demo\n\nUma ferramenta de teste.\n");
        write(
            root,
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        write(root, "src/main.rs", "fn main() { println!(\"ola\"); }\n");
        write(root, ".gitignore", "node_modules/\n");
        write(root, "node_modules/grande.js", "console.log('ignorado');\n");
        write(
            root,
            ".env",
            "NVIDIA_API_KEY=nvapi-abcdefghijklmnopqrstuvwxyz1234567890\n",
        );
        init_repo(root);

        let id = new_id();
        let snapshot = GitIndexer::default()
            .index(id, root.to_str().unwrap())
            .await
            .unwrap();

        assert_eq!(snapshot.project_id, id);
        assert!(snapshot.stack.iter().any(|s| s == "Rust"));
        assert!(snapshot.run_hints.iter().any(|h| h == "cargo run"));
        assert!(snapshot.commits_json.contains("commit inicial"));
        assert_eq!(snapshot.hash.len(), 64);

        assert!(snapshot.files.iter().any(|f| f.rank == 100 && f.included));
        assert!(snapshot.files.iter().any(|f| f.path == ".env" && f.blocked));
        assert!(
            !snapshot
                .files
                .iter()
                .any(|f| f.path.contains("node_modules"))
        );
    }

    #[tokio::test]
    async fn hash_e_estavel_para_o_mesmo_conteudo() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "README.md", "# igual\n");
        let id = new_id();
        let indexer = GitIndexer::default();
        let a = indexer
            .index(id, dir.path().to_str().unwrap())
            .await
            .unwrap();
        let b = indexer
            .index(id, dir.path().to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(a.hash, b.hash);
    }

    #[tokio::test]
    async fn package_json_sem_servidor_nao_ganha_hint_npm_install() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "package.json",
            r#"{"name":"extensao","scripts":{"lint":"eslint"}}"#,
        );
        init_repo(root);
        let snap = GitIndexer::default()
            .index(new_id(), root.to_str().unwrap())
            .await
            .unwrap();
        assert!(!snap.run_hints.iter().any(|h| h == "npm install"));
        assert!(
            snap.run_hints.is_empty(),
            "sem comando real, nenhum hint: {:?}",
            snap.run_hints
        );
    }

    #[tokio::test]
    async fn package_json_so_com_build_sugere_o_build() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "package.json",
            r#"{"name":"site","scripts":{"build":"vite build"}}"#,
        );
        init_repo(root);
        let snap = GitIndexer::default()
            .index(new_id(), root.to_str().unwrap())
            .await
            .unwrap();
        assert!(snap.run_hints.iter().any(|h| h == "npm run build"));
    }

    #[tokio::test]
    async fn limite_de_ficheiros_e_respeitado() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..12 {
            write(dir.path(), &format!("ficheiro_{i}.txt"), "conteudo\n");
        }
        let indexer = GitIndexer::new(IndexOptions {
            max_files: 5,
            ..IndexOptions::default()
        });
        let snap = indexer
            .index(new_id(), dir.path().to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(snap.files.len(), 5);
    }
}
