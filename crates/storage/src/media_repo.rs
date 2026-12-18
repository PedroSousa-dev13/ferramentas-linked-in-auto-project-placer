use domain::{CapturedImage, DomainError, MediaAsset, MediaKind, new_id};
use sqlx::FromRow;
use sqlx::sqlite::SqlitePool;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct MediaRepo {
    pool: SqlitePool,
}

impl MediaRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn save(
        &self,
        snapshot_id: &Uuid,
        image: &CapturedImage,
        kind: MediaKind,
    ) -> Result<MediaAsset, DomainError> {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM media_assets WHERE snapshot_id = ?1")
                .bind(snapshot_id.to_string())
                .fetch_one(&self.pool)
                .await
                .map_err(|e| DomainError::Storage(e.to_string()))?;

        let asset = MediaAsset {
            id: new_id(),
            snapshot_id: *snapshot_id,
            draft_id: None,
            kind,
            stored_path: image.stored_path.clone(),
            sha256: image.sha256.clone(),
            width: image.width,
            height: image.height,
            bytes: image.bytes,
            alt_text: String::new(),
            is_cover: count == 0,
            order_index: count as u32,
            approved: false,
        };

        sqlx::query(
            "INSERT INTO media_assets
                (id, snapshot_id, draft_id, kind, source_path, stored_path, sha256,
                 width, height, bytes, alt_text, is_cover, order_index, approved)
             VALUES (?1, ?2, NULL, ?3, NULL, ?4, ?5, ?6, ?7, ?8, '', ?9, ?10, 0)",
        )
        .bind(asset.id.to_string())
        .bind(snapshot_id.to_string())
        .bind(kind_str(asset.kind))
        .bind(&asset.stored_path)
        .bind(&asset.sha256)
        .bind(asset.width as i64)
        .bind(asset.height as i64)
        .bind(asset.bytes as i64)
        .bind(i64::from(asset.is_cover))
        .bind(asset.order_index as i64)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(asset)
    }

    pub async fn list_for_snapshot(
        &self,
        snapshot_id: &Uuid,
    ) -> Result<Vec<MediaAsset>, DomainError> {
        let rows = sqlx::query_as::<_, MediaRow>(
            "SELECT id, snapshot_id, draft_id, kind, stored_path, sha256, width, height,
                    bytes, alt_text, is_cover, order_index, approved
             FROM media_assets WHERE snapshot_id = ?1 ORDER BY order_index",
        )
        .bind(snapshot_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        rows.into_iter().map(MediaRow::into_asset).collect()
    }

    pub async fn get(&self, id: &Uuid) -> Result<Option<MediaAsset>, DomainError> {
        let row = sqlx::query_as::<_, MediaRow>(
            "SELECT id, snapshot_id, draft_id, kind, stored_path, sha256, width, height,
                    bytes, alt_text, is_cover, order_index, approved
             FROM media_assets WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        row.map(MediaRow::into_asset).transpose()
    }

    pub async fn update(&self, asset: &MediaAsset) -> Result<(), DomainError> {
        sqlx::query(
            "UPDATE media_assets SET alt_text = ?2, approved = ?3, order_index = ?4,
                    is_cover = ?5
             WHERE id = ?1",
        )
        .bind(asset.id.to_string())
        .bind(&asset.alt_text)
        .bind(i64::from(asset.approved))
        .bind(asset.order_index as i64)
        .bind(i64::from(asset.is_cover))
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn set_cover(&self, id: &Uuid) -> Result<(), DomainError> {
        let asset = self
            .get(id)
            .await?
            .ok_or_else(|| DomainError::Storage("imagem não encontrada".into()))?;
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        sqlx::query("UPDATE media_assets SET is_cover = 0 WHERE snapshot_id = ?1")
            .bind(asset.snapshot_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        sqlx::query("UPDATE media_assets SET is_cover = 1 WHERE id = ?1")
            .bind(id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.commit()
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))
    }

    pub async fn delete(&self, id: &Uuid) -> Result<(), DomainError> {
        sqlx::query("DELETE FROM media_assets WHERE id = ?1")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Liga as imagens do snapshot ao rascunho gerado, para publicação futura.
    pub async fn attach_draft(
        &self,
        snapshot_id: &Uuid,
        draft_id: &Uuid,
    ) -> Result<(), DomainError> {
        sqlx::query("UPDATE media_assets SET draft_id = ?2 WHERE snapshot_id = ?1")
            .bind(snapshot_id.to_string())
            .bind(draft_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }
}

fn kind_str(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Screenshot => "screenshot",
        MediaKind::Upload => "upload",
    }
}

fn parse_kind(value: &str) -> MediaKind {
    if value == "upload" {
        MediaKind::Upload
    } else {
        MediaKind::Screenshot
    }
}

fn parse_uuid(value: &str) -> Result<Uuid, DomainError> {
    Uuid::parse_str(value).map_err(|e| DomainError::Storage(e.to_string()))
}

#[derive(Debug, FromRow)]
struct MediaRow {
    id: String,
    snapshot_id: String,
    draft_id: Option<String>,
    kind: String,
    stored_path: String,
    sha256: String,
    width: i64,
    height: i64,
    bytes: i64,
    alt_text: String,
    is_cover: i64,
    order_index: i64,
    approved: i64,
}

impl MediaRow {
    fn into_asset(self) -> Result<MediaAsset, DomainError> {
        let draft_id = self.draft_id.as_deref().map(parse_uuid).transpose()?;
        Ok(MediaAsset {
            id: parse_uuid(&self.id)?,
            snapshot_id: parse_uuid(&self.snapshot_id)?,
            draft_id,
            kind: parse_kind(&self.kind),
            stored_path: self.stored_path,
            sha256: self.sha256,
            width: self.width as u32,
            height: self.height as u32,
            bytes: self.bytes as u64,
            alt_text: self.alt_text,
            is_cover: self.is_cover == 1,
            order_index: self.order_index as u32,
            approved: self.approved == 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SqliteProjectRepo, SqliteSnapshotRepo};
    use chrono::Utc;
    use domain::{Project, RepoReference, Snapshot};

    async fn seed() -> (SqliteProjectRepo, Uuid) {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let project = Project {
            id: new_id(),
            path: "C:/proj/app".into(),
            display_name: "App".into(),
            repo_ref: RepoReference::Local,
            created_at: Utc::now(),
            last_indexed_at: None,
            snapshot_hash: None,
        };
        repo.upsert(&project).await.unwrap();
        let snapshot = Snapshot {
            id: new_id(),
            project_id: project.id,
            hash: "abc".into(),
            created_at: Utc::now(),
            stack: vec![],
            run_hints: vec![],
            commits_json: String::new(),
            files: vec![],
        };
        SqliteSnapshotRepo::from_pool(repo.pool())
            .save(&snapshot)
            .await
            .unwrap();
        (repo, snapshot.id)
    }

    fn image(name: &str) -> CapturedImage {
        CapturedImage {
            stored_path: format!("media/{name}.png"),
            sha256: name.to_owned(),
            width: 1200,
            height: 627,
            bytes: 1000,
        }
    }

    #[tokio::test]
    async fn primeira_imagem_e_capa_e_segunda_nao() {
        let (repo, snapshot_id) = seed().await;
        let media = MediaRepo::from_pool(repo.pool());
        let first = media
            .save(&snapshot_id, &image("a"), MediaKind::Screenshot)
            .await
            .unwrap();
        let second = media
            .save(&snapshot_id, &image("b"), MediaKind::Upload)
            .await
            .unwrap();
        assert!(first.is_cover);
        assert!(!second.is_cover);
        assert_eq!(second.order_index, 1);

        media.set_cover(&second.id).await.unwrap();
        let list = media.list_for_snapshot(&snapshot_id).await.unwrap();
        assert!(!list[0].is_cover);
        assert!(list[1].is_cover);
    }

    #[tokio::test]
    async fn listagem_respeita_order_index() {
        let (repo, snapshot_id) = seed().await;
        let media = MediaRepo::from_pool(repo.pool());
        for name in ["c", "a", "b"] {
            media
                .save(&snapshot_id, &image(name), MediaKind::Upload)
                .await
                .unwrap();
        }
        let list = media.list_for_snapshot(&snapshot_id).await.unwrap();
        let orders: Vec<u32> = list.iter().map(|m| m.order_index).collect();
        assert_eq!(orders, vec![0, 1, 2]);
    }

    #[tokio::test]
    async fn aprovar_e_legendar_persistem() {
        let (repo, snapshot_id) = seed().await;
        let media = MediaRepo::from_pool(repo.pool());
        let mut asset = media
            .save(&snapshot_id, &image("c"), MediaKind::Screenshot)
            .await
            .unwrap();
        asset.approved = true;
        asset.alt_text = "Painel inicial da aplicação".into();
        media.update(&asset).await.unwrap();

        let loaded = media.get(&asset.id).await.unwrap().unwrap();
        assert!(loaded.approved);
        assert_eq!(loaded.alt_text, "Painel inicial da aplicação");

        media.delete(&asset.id).await.unwrap();
        assert!(media.get(&asset.id).await.unwrap().is_none());
    }
}
