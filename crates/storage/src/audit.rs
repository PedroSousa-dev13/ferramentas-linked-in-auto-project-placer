//! Eventos de auditoria: registo de consentimentos e ações sensíveis
//! (envio ao LLM, confirmação de publicação, registo manual).

use chrono::{DateTime, Utc};
use domain::DomainError;
use serde_json::Value;
use sqlx::sqlite::SqlitePool;

#[derive(Debug, Clone)]
pub struct AuditRepo {
    pool: SqlitePool,
}

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub ts: DateTime<Utc>,
    pub event_type: String,
    pub details_json: String,
}

impl AuditRepo {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn record(&self, event_type: &str, details: &Value) -> Result<(), DomainError> {
        sqlx::query("INSERT INTO audit_events (ts, event_type, details_json) VALUES (?1, ?2, ?3)")
            .bind(Utc::now().to_rfc3339())
            .bind(event_type)
            .bind(details.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub async fn list_recent(&self, limit: i64) -> Result<Vec<AuditEvent>, DomainError> {
        let rows = sqlx::query_as::<_, (String, String, String)>(
            "SELECT ts, event_type, details_json FROM audit_events ORDER BY id DESC LIMIT ?1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        rows.into_iter()
            .map(|(ts, event_type, details_json)| {
                let ts = DateTime::parse_from_rfc3339(&ts)
                    .map(|d| d.with_timezone(&Utc))
                    .map_err(|e| DomainError::Storage(e.to_string()))?;
                Ok(AuditEvent {
                    ts,
                    event_type,
                    details_json,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn sem_repo_com_audit() -> (crate::SqliteProjectRepo, AuditRepo) {
        let repo = crate::SqliteProjectRepo::connect("sqlite::memory:")
            .await
            .unwrap();
        let audit = AuditRepo::from_pool(repo.pool());
        (repo, audit)
    }

    #[tokio::test]
    async fn grava_e_lista_eventos_do_mais_recente_para_o_mais_antigo() {
        let (_repo, audit) = sem_repo_com_audit().await;
        audit
            .record("llm_request_sent", &json!({"snapshot_id": "aaa"}))
            .await
            .unwrap();
        audit
            .record(
                "publication_confirmed",
                &json!({"draft_id": "bbb", "mode": "api"}),
            )
            .await
            .unwrap();

        let list = audit.list_recent(10).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].event_type, "publication_confirmed");
        assert!(list[0].details_json.contains("\"mode\":\"api\""));
        assert_eq!(list[1].event_type, "llm_request_sent");
    }

    #[tokio::test]
    async fn detalhes_sao_json_valido() {
        let (_repo, audit) = sem_repo_com_audit().await;
        audit
            .record("manual_publish_registered", &json!({"job_id": "ccc"}))
            .await
            .unwrap();
        let list = audit.list_recent(1).await.unwrap();
        let parsed: Value = serde_json::from_str(&list[0].details_json).unwrap();
        assert_eq!(parsed["job_id"], "ccc");
    }
}
