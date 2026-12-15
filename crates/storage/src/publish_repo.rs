use chrono::{DateTime, Utc};
use domain::{
    AccountStatus, DomainError, LinkedInAccount, PublishJob, PublishMode, PublishReceipt,
    PublishState, Visibility,
};
use serde_json::json;
use sqlx::FromRow;
use sqlx::sqlite::SqlitePool;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AccountRepo {
    pool: SqlitePool,
}

impl AccountRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn upsert(&self, account: &LinkedInAccount) -> Result<(), DomainError> {
        sqlx::query(
            "INSERT INTO accounts
                (id, platform, display_name, author_urn, token_alias, scopes_json, expires_at, status)
             VALUES (?1, 'linkedin', ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                display_name = excluded.display_name,
                author_urn = excluded.author_urn,
                token_alias = excluded.token_alias,
                scopes_json = excluded.scopes_json,
                expires_at = excluded.expires_at,
                status = excluded.status",
        )
        .bind(account.id.to_string())
        .bind(&account.display_name)
        .bind(&account.author_urn)
        .bind(&account.token_alias)
        .bind(json_array(&account.scopes))
        .bind(account.expires_at.map(|d| d.to_rfc3339()))
        .bind(account_status(account.status))
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn list(&self) -> Result<Vec<LinkedInAccount>, DomainError> {
        let rows = sqlx::query_as::<_, AccountRow>(
            "SELECT id, display_name, author_urn, token_alias, scopes_json, expires_at, status
             FROM accounts WHERE platform = 'linkedin' ORDER BY display_name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        rows.into_iter().map(AccountRow::into_account).collect()
    }

    pub async fn get(&self, id: &Uuid) -> Result<Option<LinkedInAccount>, DomainError> {
        let row = sqlx::query_as::<_, AccountRow>(
            "SELECT id, display_name, author_urn, token_alias, scopes_json, expires_at, status
             FROM accounts WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        row.map(AccountRow::into_account).transpose()
    }
}

#[derive(Debug, Clone)]
pub struct PublishRepo {
    pool: SqlitePool,
}

impl PublishRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn create(&self, job: &PublishJob) -> Result<(), DomainError> {
        sqlx::query(
            "INSERT INTO publish_jobs
                (id, draft_id, account_id, mode, visibility, idempotency_key, status,
                 attempts, browser_consent, receipt_json, error_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(job.id.to_string())
        .bind(job.draft_id.to_string())
        .bind(job.account_id.to_string())
        .bind(mode_str(job.mode))
        .bind(visibility_str(job.visibility))
        .bind(&job.idempotency_key)
        .bind(state_str(job.status))
        .bind(job.attempts as i64)
        .bind(i64::from(job.browser_consent))
        .bind(
            job.receipt
                .as_ref()
                .map(|r| json!({ "id": r.id, "url": r.url }).to_string()),
        )
        .bind(&job.error)
        .bind(job.created_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn update(&self, job: &PublishJob) -> Result<(), DomainError> {
        sqlx::query(
            "UPDATE publish_jobs SET status = ?2, attempts = ?3, receipt_json = ?4, error_json = ?5
             WHERE id = ?1",
        )
        .bind(job.id.to_string())
        .bind(state_str(job.status))
        .bind(job.attempts as i64)
        .bind(
            job.receipt
                .as_ref()
                .map(|r| json!({ "id": r.id, "url": r.url }).to_string()),
        )
        .bind(&job.error)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn get(&self, id: &Uuid) -> Result<Option<PublishJob>, DomainError> {
        let row = sqlx::query_as::<_, JobRow>(
            "SELECT id, draft_id, account_id, mode, visibility, idempotency_key, status,
                    attempts, browser_consent, receipt_json, error_json, created_at
             FROM publish_jobs WHERE id = ?1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        row.map(JobRow::into_job).transpose()
    }

    pub async fn list_recent(&self, limit: i64) -> Result<Vec<PublishJob>, DomainError> {
        let rows = sqlx::query_as::<_, JobRow>(
            "SELECT id, draft_id, account_id, mode, visibility, idempotency_key, status,
                    attempts, browser_consent, receipt_json, error_json, created_at
             FROM publish_jobs ORDER BY created_at DESC LIMIT ?1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        rows.into_iter().map(JobRow::into_job).collect()
    }

    pub async fn succeeded_for_draft(
        &self,
        draft_id: &Uuid,
    ) -> Result<Option<PublishJob>, DomainError> {
        let row = sqlx::query_as::<_, JobRow>(
            "SELECT id, draft_id, account_id, mode, visibility, idempotency_key, status,
                    attempts, browser_consent, receipt_json, error_json, created_at
             FROM publish_jobs WHERE draft_id = ?1 AND status = 'succeeded' LIMIT 1",
        )
        .bind(draft_id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        row.map(JobRow::into_job).transpose()
    }
}

fn account_status(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Active => "active",
        AccountStatus::Expired => "expired",
        AccountStatus::Disconnected => "disconnected",
    }
}

fn parse_account_status(value: &str) -> AccountStatus {
    match value {
        "expired" => AccountStatus::Expired,
        "disconnected" => AccountStatus::Disconnected,
        _ => AccountStatus::Active,
    }
}

fn mode_str(mode: PublishMode) -> &'static str {
    match mode {
        PublishMode::Api => "api",
        PublishMode::LegacyApi => "legacy_api",
        PublishMode::Browser => "browser",
        PublishMode::DryRun => "dry_run",
    }
}

fn parse_mode(value: &str) -> PublishMode {
    match value {
        "legacy_api" => PublishMode::LegacyApi,
        "browser" => PublishMode::Browser,
        "dry_run" => PublishMode::DryRun,
        _ => PublishMode::Api,
    }
}

fn state_str(state: PublishState) -> &'static str {
    match state {
        PublishState::Pending => "pending",
        PublishState::Running => "running",
        PublishState::Succeeded => "succeeded",
        PublishState::Failed => "failed",
        PublishState::Cancelled => "cancelled",
    }
}

fn parse_state(value: &str) -> PublishState {
    match value {
        "running" => PublishState::Running,
        "succeeded" => PublishState::Succeeded,
        "failed" => PublishState::Failed,
        "cancelled" => PublishState::Cancelled,
        _ => PublishState::Pending,
    }
}

fn visibility_str(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Public => "PUBLIC",
        Visibility::Connections => "CONNECTIONS",
    }
}

fn parse_visibility(value: &str) -> Visibility {
    if value == "CONNECTIONS" {
        Visibility::Connections
    } else {
        Visibility::Public
    }
}

fn json_array(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_owned())
}

fn parse_array(value: &str) -> Vec<String> {
    serde_json::from_str(value).unwrap_or_default()
}

fn parse_uuid(value: &str) -> Result<Uuid, DomainError> {
    Uuid::parse_str(value).map_err(|e| DomainError::Storage(e.to_string()))
}

fn parse_date(value: &str) -> Result<DateTime<Utc>, DomainError> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| DomainError::Storage(e.to_string()))
}

#[derive(Debug, FromRow)]
struct AccountRow {
    id: String,
    display_name: String,
    author_urn: String,
    token_alias: String,
    scopes_json: String,
    expires_at: Option<String>,
    status: String,
}

impl AccountRow {
    fn into_account(self) -> Result<LinkedInAccount, DomainError> {
        let expires_at = self.expires_at.as_deref().map(parse_date).transpose()?;
        Ok(LinkedInAccount {
            id: parse_uuid(&self.id)?,
            display_name: self.display_name,
            author_urn: self.author_urn,
            token_alias: self.token_alias,
            scopes: parse_array(&self.scopes_json),
            expires_at,
            status: parse_account_status(&self.status),
        })
    }
}

#[derive(Debug, FromRow)]
struct JobRow {
    id: String,
    draft_id: String,
    account_id: String,
    mode: String,
    visibility: String,
    idempotency_key: String,
    status: String,
    attempts: i64,
    browser_consent: i64,
    receipt_json: Option<String>,
    error_json: Option<String>,
    created_at: String,
}

impl JobRow {
    fn into_job(self) -> Result<PublishJob, DomainError> {
        let receipt = self
            .receipt_json
            .as_deref()
            .and_then(|value| serde_json::from_str::<PublishReceipt>(value).ok());
        Ok(PublishJob {
            id: parse_uuid(&self.id)?,
            draft_id: parse_uuid(&self.draft_id)?,
            account_id: parse_uuid(&self.account_id)?,
            mode: parse_mode(&self.mode),
            visibility: parse_visibility(&self.visibility),
            idempotency_key: self.idempotency_key,
            status: parse_state(&self.status),
            attempts: self.attempts as u32,
            browser_consent: self.browser_consent == 1,
            receipt,
            error: self.error_json,
            created_at: parse_date(&self.created_at)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqliteProjectRepo;

    #[tokio::test]
    async fn conta_e_guardada_e_listada() {
        let repo = SqliteProjectRepo::connect("sqlite::memory:").await.unwrap();
        let accounts = AccountRepo::from_pool(repo.pool());
        let account = LinkedInAccount {
            id: Uuid::now_v7(),
            display_name: "Pedro".into(),
            author_urn: "urn:li:person:123".into(),
            token_alias: "linkedin-token-1".into(),
            scopes: vec!["w_member_social".into()],
            expires_at: None,
            status: AccountStatus::Active,
        };
        accounts.upsert(&account).await.unwrap();
        let list = accounts.list().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].author_urn, "urn:li:person:123");
        assert_eq!(list[0].scopes, vec!["w_member_social".to_owned()]);
    }
}
