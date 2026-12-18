use chrono::{DateTime, Utc};
use domain::{DomainError, FileEntry, Snapshot, new_id};
use sqlx::FromRow;
use sqlx::sqlite::SqlitePool;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct SqliteSnapshotRepo {
    pool: SqlitePool,
}

impl SqliteSnapshotRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn save(&self, snapshot: &Snapshot) -> Result<(), DomainError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;

        sqlx::query(
            "INSERT INTO snapshots
                (id, project_id, hash, created_at, stack_json, commits_json, run_hints_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(snapshot.id.to_string())
        .bind(snapshot.project_id.to_string())
        .bind(&snapshot.hash)
        .bind(snapshot.created_at.to_rfc3339())
        .bind(json_array(&snapshot.stack))
        .bind(&snapshot.commits_json)
        .bind(json_array(&snapshot.run_hints))
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;

        for file in &snapshot.files {
            sqlx::query(
                "INSERT INTO file_entries
                    (id, snapshot_id, path, language, size_bytes, excerpt, rank, included, blocked, reason_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )
            .bind(new_id().to_string())
            .bind(snapshot.id.to_string())
            .bind(&file.path)
            .bind(&file.language)
            .bind(file.size_bytes as i64)
            .bind(&file.excerpt)
            .bind(file.rank)
            .bind(i64::from(file.included))
            .bind(i64::from(file.blocked))
            .bind(&file.reason)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        }

        tx.commit()
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))
    }

    pub async fn list_for_project(&self, project_id: &Uuid) -> Result<Vec<Snapshot>, DomainError> {
        let rows = sqlx::query_as::<_, SnapshotRow>(
            "SELECT id, project_id, hash, created_at, stack_json, commits_json, run_hints_json
             FROM snapshots WHERE project_id = ?1 ORDER BY created_at DESC",
        )
        .bind(project_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(self.hydrate(row).await?);
        }
        Ok(out)
    }

    pub async fn get(&self, id: &Uuid) -> Result<Option<Snapshot>, DomainError> {
        let row = sqlx::query_as::<_, SnapshotRow>(
            "SELECT id, project_id, hash, created_at, stack_json, commits_json, run_hints_json
             FROM snapshots WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        match row {
            Some(row) => self.hydrate(row).await.map(Some),
            None => Ok(None),
        }
    }

    /// Gate G1 na persistência: um ficheiro bloqueado nunca é marcado como incluído.
    pub async fn set_included(
        &self,
        snapshot_id: &Uuid,
        path: &str,
        included: bool,
    ) -> Result<(), DomainError> {
        let blocked: Option<i64> = sqlx::query_scalar(
            "SELECT blocked FROM file_entries WHERE snapshot_id = ?1 AND path = ?2",
        )
        .bind(snapshot_id.to_string())
        .bind(path)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;

        match blocked {
            None => Err(DomainError::Storage(format!(
                "ficheiro desconhecido no snapshot: {path}"
            ))),
            Some(1) if included => Err(DomainError::BlockedFile(path.to_owned())),
            _ => {
                sqlx::query(
                    "UPDATE file_entries SET included = ?3
                     WHERE snapshot_id = ?1 AND path = ?2",
                )
                .bind(snapshot_id.to_string())
                .bind(path)
                .bind(i64::from(included))
                .execute(&self.pool)
                .await
                .map_err(|e| DomainError::Storage(e.to_string()))?;
                Ok(())
            }
        }
    }

    async fn hydrate(&self, row: SnapshotRow) -> Result<Snapshot, DomainError> {
        let file_rows = sqlx::query_as::<_, FileRow>(
            "SELECT path, language, size_bytes, excerpt, rank, included, blocked, reason_json
             FROM file_entries WHERE snapshot_id = ?1 ORDER BY rank DESC, path",
        )
        .bind(&row.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;

        let files = file_rows
            .into_iter()
            .map(|f| FileEntry {
                path: f.path,
                language: f.language,
                size_bytes: f.size_bytes as u64,
                excerpt: f.excerpt,
                rank: f.rank,
                included: f.included == 1,
                blocked: f.blocked == 1,
                reason: f.reason_json,
            })
            .collect();

        Ok(Snapshot {
            id: parse_uuid(&row.id)?,
            project_id: parse_uuid(&row.project_id)?,
            hash: row.hash,
            created_at: parse_date(&row.created_at)?,
            stack: parse_array(&row.stack_json),
            run_hints: parse_array(&row.run_hints_json),
            commits_json: row.commits_json,
            files,
        })
    }
}

fn parse_uuid(value: &str) -> Result<Uuid, DomainError> {
    Uuid::parse_str(value).map_err(|e| DomainError::Storage(e.to_string()))
}

fn parse_date(value: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| DomainError::Storage(e.to_string()))
}

fn parse_array(value: &str) -> Vec<String> {
    serde_json::from_str(value).unwrap_or_default()
}

fn json_array(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_owned())
}

#[derive(Debug, FromRow)]
struct SnapshotRow {
    id: String,
    project_id: String,
    hash: String,
    created_at: String,
    stack_json: String,
    commits_json: String,
    run_hints_json: String,
}

#[derive(Debug, FromRow)]
struct FileRow {
    path: String,
    language: Option<String>,
    size_bytes: i64,
    excerpt: Option<String>,
    rank: i32,
    included: i64,
    blocked: i64,
    reason_json: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqliteProjectRepo;
    use domain::{Project, RepoReference};

    async fn seed_project(repo: &SqliteProjectRepo, id: Uuid) {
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
    }

    fn snapshot(project_id: Uuid) -> Snapshot {
        let mut normal = FileEntry {
            path: "README.md".into(),
            language: Some("markdown".into()),
            size_bytes: 42,
            excerpt: Some("# Demo".into()),
            rank: 100,
            included: true,
            blocked: false,
            reason: None,
        };
        let mut secret = normal.clone();
        secret.path = ".env".into();
        secret.rank = 10;
        secret.included = false;
        secret.blocked = true;
        secret.reason = Some("segredo".into());
        normal.size_bytes = 42;

        Snapshot {
            id: new_id(),
            project_id,
            hash: "abc123".into(),
            created_at: Utc::now(),
            stack: vec!["Rust".into()],
            run_hints: vec!["cargo run".into()],
            commits_json: "abc1234 commit inicial".into(),
            files: vec![normal, secret],
        }
    }

    #[tokio::test]
    async fn guarda_e_recupera_snapshot_com_ficheiros() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let snapshots = SqliteSnapshotRepo::from_pool(repo.pool());
        let snap = snapshot(new_id());
        seed_project(&repo, snap.project_id).await;
        snapshots.save(&snap).await.unwrap();

        let loaded = snapshots.get(&snap.id).await.unwrap().unwrap();
        assert_eq!(loaded.hash, "abc123");
        assert_eq!(loaded.files.len(), 2);
        assert_eq!(loaded.stack, vec!["Rust".to_owned()]);
        assert!(loaded.files.iter().any(|f| f.path == ".env" && f.blocked));

        let list = snapshots.list_for_project(&snap.project_id).await.unwrap();
        assert_eq!(list.len(), 1);
    }

    #[tokio::test]
    async fn path_desconhecido_em_set_included_da_erro() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let snapshots = SqliteSnapshotRepo::from_pool(repo.pool());
        let snap = snapshot(new_id());
        seed_project(&repo, snap.project_id).await;
        snapshots.save(&snap).await.unwrap();

        let err = snapshots
            .set_included(&snap.id, "nao-existe.rs", true)
            .await
            .unwrap_err();
        assert!(matches!(err, DomainError::Storage(_)));
    }

    #[tokio::test]
    async fn lista_snapshots_do_mais_recente_para_o_mais_antigo() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let snapshots = SqliteSnapshotRepo::from_pool(repo.pool());
        let project_id = new_id();
        seed_project(&repo, project_id).await;

        for (i, hash) in ["aaa", "bbb", "ccc"].iter().enumerate() {
            let mut snap = snapshot(project_id);
            snap.hash = (*hash).to_string();
            snap.created_at = Utc::now() + chrono::Duration::seconds(i as i64);
            snapshots.save(&snap).await.unwrap();
        }

        let list = snapshots.list_for_project(&project_id).await.unwrap();
        let hashes: Vec<&str> = list.iter().map(|s| s.hash.as_str()).collect();
        assert_eq!(hashes, ["ccc", "bbb", "aaa"]);
    }

    #[tokio::test]
    async fn nao_permite_incluir_ficheiro_bloqueado() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let snapshots = SqliteSnapshotRepo::from_pool(repo.pool());
        let snap = snapshot(new_id());
        seed_project(&repo, snap.project_id).await;
        snapshots.save(&snap).await.unwrap();

        assert_eq!(
            snapshots.set_included(&snap.id, ".env", true).await,
            Err(DomainError::BlockedFile(".env".into()))
        );
        snapshots
            .set_included(&snap.id, "README.md", false)
            .await
            .unwrap();
        let loaded = snapshots.get(&snap.id).await.unwrap().unwrap();
        assert!(
            !loaded
                .files
                .iter()
                .any(|f| f.path == "README.md" && f.included)
        );
    }
}
