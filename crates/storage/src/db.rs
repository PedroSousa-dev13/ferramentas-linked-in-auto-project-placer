use chrono::{DateTime, Utc};
use domain::{DomainError, Project, RepoReference};
use sqlx::FromRow;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use uuid::Uuid;

const MIGRATION: &str = include_str!("../migrations/0001_init.sql");

pub async fn run_migrations(pool: &SqlitePool) -> Result<(), DomainError> {
    sqlx::raw_sql(MIGRATION)
        .execute(pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct SqliteProjectRepo {
    pool: SqlitePool,
}

impl SqliteProjectRepo {
    pub async fn connect(url: &str) -> Result<Self, DomainError> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect(url)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        run_migrations(&pool).await?;
        Ok(Self { pool })
    }

    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> SqlitePool {
        self.pool.clone()
    }

    pub async fn find_by_id(&self, id: &Uuid) -> Result<Option<Project>, DomainError> {
        let row = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, path, display_name, repo_url, repo_ref_kind, created_at, last_indexed_at, snapshot_hash
             FROM projects WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        row.map(ProjectRow::into_project).transpose()
    }

    /// Cria o pool sem I/O, para uso no setup síncrono do Tauri.
    ///
    /// O sqlx NÃO cria o ficheiro por defeito (`create_if_missing = false`), pelo que
    /// abrir um `app.db` inexistente falharia com `SQLITE_CANTOPEN` (code 14). Ativamos
    /// `create_if_missing` para que o ficheiro seja criado na primeira execução.
    pub fn connect_lazy(url: &str) -> Result<Self, DomainError> {
        let options = url
            .parse::<SqliteConnectOptions>()
            .map_err(|e| DomainError::Storage(e.to_string()))?
            .create_if_missing(true);
        let pool = SqlitePool::connect_lazy_with(options);
        Ok(Self { pool })
    }

    /// Idempotente: o SQL usa CREATE TABLE IF NOT EXISTS.
    pub async fn ensure_migrated(&self) -> Result<(), DomainError> {
        run_migrations(&self.pool).await
    }

    pub async fn upsert(&self, project: &Project) -> Result<(), DomainError> {
        let (kind, url) = match &project.repo_ref {
            RepoReference::Remote(url) => ("remote", Some(url.clone())),
            RepoReference::Local => ("local", None),
            RepoReference::None => ("none", None),
        };
        let created = project.created_at.to_rfc3339();
        let indexed = project.last_indexed_at.map(|d| d.to_rfc3339());

        sqlx::query(
            "INSERT INTO projects
                (id, path, display_name, repo_url, repo_ref_kind, created_at, last_indexed_at, snapshot_hash, settings_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '{\"schema_version\":1}')
             ON CONFLICT(id) DO UPDATE SET
                display_name = excluded.display_name,
                repo_url = excluded.repo_url,
                repo_ref_kind = excluded.repo_ref_kind,
                last_indexed_at = excluded.last_indexed_at,
                snapshot_hash = excluded.snapshot_hash",
        )
        .bind(project.id.to_string())
        .bind(&project.path)
        .bind(&project.display_name)
        .bind(url)
        .bind(kind)
        .bind(created)
        .bind(indexed)
        .bind(project.snapshot_hash.clone())
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn list(&self) -> Result<Vec<Project>, DomainError> {
        let rows = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, path, display_name, repo_url, repo_ref_kind, created_at, last_indexed_at, snapshot_hash
             FROM projects ORDER BY created_at",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;

        rows.into_iter().map(ProjectRow::into_project).collect()
    }

    pub async fn find_by_path(&self, path: &str) -> Result<Option<Project>, DomainError> {
        let row = sqlx::query_as::<_, ProjectRow>(
            "SELECT id, path, display_name, repo_url, repo_ref_kind, created_at, last_indexed_at, snapshot_hash
             FROM projects WHERE path = ?1",
        )
        .bind(path)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        row.map(ProjectRow::into_project).transpose()
    }
}

#[derive(Debug, FromRow)]
struct ProjectRow {
    id: String,
    path: String,
    display_name: String,
    repo_url: Option<String>,
    repo_ref_kind: String,
    created_at: String,
    last_indexed_at: Option<String>,
    snapshot_hash: Option<String>,
}

impl ProjectRow {
    fn into_project(self) -> Result<Project, DomainError> {
        let id = Uuid::parse_str(&self.id).map_err(|e| DomainError::Storage(e.to_string()))?;
        let created_at = DateTime::parse_from_rfc3339(&self.created_at)
            .map_err(|e| DomainError::Storage(e.to_string()))?
            .with_timezone(&Utc);
        let last_indexed_at = self
            .last_indexed_at
            .as_deref()
            .map(|s| {
                DateTime::parse_from_rfc3339(s)
                    .map(|d| d.with_timezone(&Utc))
                    .map_err(|e| DomainError::Storage(e.to_string()))
            })
            .transpose()?;

        let repo_ref = match self.repo_ref_kind.as_str() {
            "remote" => RepoReference::Remote(self.repo_url.unwrap_or_default()),
            "local" => RepoReference::Local,
            _ => RepoReference::None,
        };

        Ok(Project {
            id,
            path: self.path,
            display_name: self.display_name,
            repo_ref,
            created_at,
            last_indexed_at,
            snapshot_hash: self.snapshot_hash,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::new_id;

    #[tokio::test]
    async fn migrações_criam_tabelas_e_upsert_preserva_id() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let id = new_id();
        let project = Project {
            id,
            path: "C:/projetos/app".into(),
            display_name: "App".into(),
            repo_ref: RepoReference::Local,
            created_at: Utc::now(),
            last_indexed_at: None,
            snapshot_hash: None,
        };
        repo.upsert(&project).await.unwrap();

        let list = repo.list().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
        assert_eq!(list[0].repo_ref, RepoReference::Local);

        let found = repo.find_by_path("C:/projetos/app").await.unwrap().unwrap();
        assert_eq!(found.display_name, "App");
    }

    #[tokio::test]
    async fn connect_lazy_cria_o_ficheiro_se_nao_existir() {
        // Regressão para "falha de persistência: ... (code: 14) unable to open
        // database file": o sqlx NÃO cria o ficheiro por defeito, pelo que abrir um
        // `app.db` inexistente falhava na primeira query (a migration).
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("app.db");
        assert!(!db_path.exists());

        let repo = SqliteProjectRepo::connect_lazy(&db_path.to_string_lossy()).unwrap();
        repo.ensure_migrated().await.unwrap();

        assert!(db_path.exists(), "app.db deveria ter sido criado");
    }

    #[tokio::test]
    async fn referencia_remota_preserva_url() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let project = Project {
            id: new_id(),
            path: "C:/projetos/lib".into(),
            display_name: "Lib".into(),
            repo_ref: RepoReference::Remote("https://github.com/user/lib".into()),
            created_at: Utc::now(),
            last_indexed_at: None,
            snapshot_hash: None,
        };
        repo.upsert(&project).await.unwrap();
        let found = repo.list().await.unwrap().remove(0);
        assert_eq!(
            found.repo_ref,
            RepoReference::Remote("https://github.com/user/lib".into())
        );
    }
}
