use serde_json::Value;
use sqlx::SqlitePool;

pub struct Analytics {
    pool: SqlitePool,
}

pub struct RequestLog<'a> {
    pub session_id: Option<&'a str>,
    pub profile_name: Option<&'a str>,
    pub method: &'a str,
    pub params: &'a Value,
    pub response: Option<&'a Value>,
    pub error: Option<&'a str>,
    pub latency_ms: u128,
}

impl Analytics {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn is_healthy(&self) -> bool {
        let table_exists = sqlx::query(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='request_logs' LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten()
        .is_some();
        if !table_exists {
            return false;
        }

        sqlx::query("SELECT 1 FROM request_logs LIMIT 1")
            .fetch_optional(&self.pool)
            .await
            .is_ok()
    }

    pub async fn log_request(&self, entry: RequestLog<'_>) {
        let params_str = serde_json::to_string(entry.params).unwrap_or_default();
        let response_str = entry
            .response
            .map(|r| serde_json::to_string(r).unwrap_or_default());

        let res = sqlx::query(
            "INSERT INTO request_logs (session_id, profile_name, method, params, response, error, latency_ms) \
             VALUES (?, ?, ?, ?, ?, ?, ?)"
        )
        .bind(entry.session_id)
        .bind(entry.profile_name)
        .bind(entry.method)
        .bind(params_str)
        .bind(response_str)
        .bind(entry.error)
        .bind(entry.latency_ms as i64)
        .execute(&self.pool)
        .await;

        if let Err(e) = res {
            tracing::error!("Failed to log request to analytics: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn test_analytics_log() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();

        // Create table
        sqlx::query(
            "CREATE TABLE request_logs (
            id INTEGER PRIMARY KEY,
            session_id TEXT,
            profile_name TEXT,
            method TEXT,
            params TEXT,
            response TEXT,
            error TEXT,
            latency_ms INTEGER
        )",
        )
        .execute(&pool)
        .await
        .unwrap();

        let analytics = Analytics::new(pool);
        analytics
            .log_request(RequestLog {
                session_id: Some("s1"),
                profile_name: Some("p1"),
                method: "tools/call",
                params: &json!({"arg": 1}),
                response: Some(&json!({"res": "ok"})),
                error: None,
                latency_ms: 100,
            })
            .await;
    }

    #[tokio::test]
    async fn test_analytics_error() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        let analytics = Analytics::new(pool.clone());
        pool.close().await;

        analytics
            .log_request(RequestLog {
                session_id: None,
                profile_name: None,
                method: "test",
                params: &json!({}),
                response: None,
                error: None,
                latency_ms: 0,
            })
            .await;
    }

    #[tokio::test]
    async fn test_analytics_health_check() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query(
            "CREATE TABLE request_logs (
            id INTEGER PRIMARY KEY,
            session_id TEXT,
            profile_name TEXT,
            method TEXT,
            params TEXT,
            response TEXT,
            error TEXT,
            latency_ms INTEGER
        )",
        )
        .execute(&pool)
        .await
        .unwrap();
        let analytics = Analytics::new(pool);
        assert!(analytics.is_healthy().await);
    }
}
