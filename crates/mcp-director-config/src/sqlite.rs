use mcp_director_shared::error::Result;
use sqlx::{sqlite::SqliteConnectOptions, SqlitePool};
use std::str::FromStr;
use tracing::info;

pub struct Database {
    pool: SqlitePool,
}

impl Database {
    pub async fn new(url: &str) -> Result<Self> {
        let options = SqliteConnectOptions::from_str(url)?.create_if_missing(true);

        let pool = SqlitePool::connect_with(options).await?;

        let db = Self { pool };
        db.migrate().await?;

        Ok(db)
    }

    async fn migrate(&self) -> Result<()> {
        info!("Running database migrations...");
        sqlx::migrate!("./migrations").run(&self.pool).await?;
        Ok(())
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Row;

    // ===================
    // Database Creation Tests
    // ===================

    #[tokio::test]
    async fn test_database_new_in_memory() {
        let db = Database::new("sqlite::memory:").await;
        assert!(db.is_ok());
    }

    #[tokio::test]
    async fn test_database_new_returns_pool() {
        let db = Database::new("sqlite::memory:").await.unwrap();
        let pool = db.pool();

        // Pool should be usable
        let result = sqlx::query("SELECT 1 as value")
            .fetch_one(pool)
            .await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_database_new_invalid_url() {
        let result = Database::new("invalid://not-a-database").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_database_new_with_postgres_url_fails() {
        // Wrong database type URL should fail
        let result = Database::new("postgres://localhost/test").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_database_pool_returns_reference() {
        let db = Database::new("sqlite::memory:").await.unwrap();
        let pool1 = db.pool();
        let pool2 = db.pool();

        // Both should reference the same pool
        assert!(std::ptr::eq(pool1, pool2));
    }

    // ===================
    // Migration Tests
    // ===================

    #[tokio::test]
    async fn test_migrations_create_backends_table() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        let result = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='backends'"
        )
        .fetch_optional(db.pool())
        .await
        .unwrap();

        assert!(result.is_some());
    }

    #[tokio::test]
    async fn test_migrations_create_tools_table() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        let result = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='tools'"
        )
        .fetch_optional(db.pool())
        .await
        .unwrap();

        assert!(result.is_some());
    }

    #[tokio::test]
    async fn test_migrations_create_request_logs_table() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        let result = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='request_logs'"
        )
        .fetch_optional(db.pool())
        .await
        .unwrap();

        assert!(result.is_some());
    }

    #[tokio::test]
    async fn test_backends_table_schema() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Insert a backend to verify schema
        let result = sqlx::query(
            "INSERT INTO backends (name, transport, config, status) VALUES (?, ?, ?, ?)"
        )
        .bind("test-backend")
        .bind("subprocess")
        .bind(r#"{"transport":"subprocess","command":"node"}"#)
        .bind("running")
        .execute(db.pool())
        .await;

        assert!(result.is_ok());

        // Verify we can read it back
        let row = sqlx::query("SELECT name, transport, config, status FROM backends WHERE name = ?")
            .bind("test-backend")
            .fetch_one(db.pool())
            .await
            .unwrap();

        assert_eq!(row.get::<String, _>("name"), "test-backend");
        assert_eq!(row.get::<String, _>("transport"), "subprocess");
        assert_eq!(row.get::<String, _>("status"), "running");
    }

    #[tokio::test]
    async fn test_tools_table_schema() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // First insert a backend (foreign key)
        sqlx::query(
            "INSERT INTO backends (name, transport, config, status) VALUES (?, ?, ?, ?)"
        )
        .bind("server1")
        .bind("subprocess")
        .bind("{}")
        .bind("running")
        .execute(db.pool())
        .await
        .unwrap();

        // Insert a tool
        let result = sqlx::query(
            "INSERT INTO tools (id, server_name, original_name, name, description, input_schema) VALUES (?, ?, ?, ?, ?, ?)"
        )
        .bind("server1/my-tool")
        .bind("server1")
        .bind("my-tool")
        .bind("server1/my-tool")
        .bind("A test tool")
        .bind(r#"{"type":"object"}"#)
        .execute(db.pool())
        .await;

        assert!(result.is_ok());

        // Verify we can read it back
        let row = sqlx::query("SELECT * FROM tools WHERE id = ?")
            .bind("server1/my-tool")
            .fetch_one(db.pool())
            .await
            .unwrap();

        assert_eq!(row.get::<String, _>("server_name"), "server1");
        assert_eq!(row.get::<String, _>("original_name"), "my-tool");
        assert_eq!(row.get::<String, _>("description"), "A test tool");
    }

    #[tokio::test]
    async fn test_request_logs_table_schema() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Insert a request log
        let result = sqlx::query(
            "INSERT INTO request_logs (method, params, response, latency_ms, error, session_id, profile_name) VALUES (?, ?, ?, ?, ?, ?, ?)"
        )
        .bind("tools/call")
        .bind(r#"{"name":"test"}"#)
        .bind(r#"{"result":"ok"}"#)
        .bind(150)
        .bind::<Option<String>>(None)
        .bind("session-123")
        .bind("default")
        .execute(db.pool())
        .await;

        assert!(result.is_ok());

        // Verify we can read it back
        let row = sqlx::query("SELECT * FROM request_logs WHERE method = ?")
            .bind("tools/call")
            .fetch_one(db.pool())
            .await
            .unwrap();

        assert_eq!(row.get::<String, _>("method"), "tools/call");
        assert_eq!(row.get::<i64, _>("latency_ms"), 150);
        assert_eq!(row.get::<String, _>("session_id"), "session-123");
        assert_eq!(row.get::<String, _>("profile_name"), "default");
    }

    #[tokio::test]
    async fn test_request_logs_auto_timestamp() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        sqlx::query(
            "INSERT INTO request_logs (method, params) VALUES (?, ?)"
        )
        .bind("test/method")
        .bind("{}")
        .execute(db.pool())
        .await
        .unwrap();

        // Verify timestamp is auto-generated
        let row = sqlx::query("SELECT timestamp FROM request_logs WHERE method = ?")
            .bind("test/method")
            .fetch_one(db.pool())
            .await
            .unwrap();

        let timestamp: Option<String> = row.get("timestamp");
        assert!(timestamp.is_some());
    }

    #[tokio::test]
    async fn test_request_logs_auto_increment_id() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Insert two logs
        sqlx::query("INSERT INTO request_logs (method) VALUES (?)")
            .bind("method1")
            .execute(db.pool())
            .await
            .unwrap();

        sqlx::query("INSERT INTO request_logs (method) VALUES (?)")
            .bind("method2")
            .execute(db.pool())
            .await
            .unwrap();

        // Verify IDs are auto-incremented
        let rows = sqlx::query("SELECT id FROM request_logs ORDER BY id")
            .fetch_all(db.pool())
            .await
            .unwrap();

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get::<i64, _>("id"), 1);
        assert_eq!(rows[1].get::<i64, _>("id"), 2);
    }

    #[tokio::test]
    async fn test_backends_default_status() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Insert with only required fields
        sqlx::query(
            "INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)"
        )
        .bind("minimal-backend")
        .bind("http")
        .bind("{}")
        .execute(db.pool())
        .await
        .unwrap();

        let row = sqlx::query("SELECT status FROM backends WHERE name = ?")
            .bind("minimal-backend")
            .fetch_one(db.pool())
            .await
            .unwrap();

        // Default status should be 'unknown'
        assert_eq!(row.get::<String, _>("status"), "unknown");
    }

    // ===================
    // Index Tests
    // ===================

    #[tokio::test]
    async fn test_request_logs_timestamp_index_exists() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        let result = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type='index' AND name='idx_request_logs_timestamp'"
        )
        .fetch_optional(db.pool())
        .await
        .unwrap();

        assert!(result.is_some());
    }

    #[tokio::test]
    async fn test_request_logs_method_index_exists() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        let result = sqlx::query(
            "SELECT name FROM sqlite_master WHERE type='index' AND name='idx_request_logs_method'"
        )
        .fetch_optional(db.pool())
        .await
        .unwrap();

        assert!(result.is_some());
    }

    // ===================
    // Concurrent Access Tests
    // ===================

    #[tokio::test]
    async fn test_concurrent_inserts() {
        let db = Database::new("sqlite::memory:").await.unwrap();
        let pool = db.pool().clone();

        let mut handles = vec![];

        for i in 0..10 {
            let pool_clone = pool.clone();
            let handle = tokio::spawn(async move {
                sqlx::query("INSERT INTO request_logs (method) VALUES (?)")
                    .bind(format!("method-{}", i))
                    .execute(&pool_clone)
                    .await
            });
            handles.push(handle);
        }

        for handle in handles {
            let result = handle.await.unwrap();
            assert!(result.is_ok());
        }

        // Verify all inserts succeeded
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM request_logs")
            .fetch_one(db.pool())
            .await
            .unwrap();

        assert_eq!(count.0, 10);
    }

    #[tokio::test]
    async fn test_concurrent_reads() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Insert some data first
        for i in 0..5 {
            sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
                .bind(format!("backend-{}", i))
                .bind("subprocess")
                .bind("{}")
                .execute(db.pool())
                .await
                .unwrap();
        }

        let pool = db.pool().clone();
        let mut handles = vec![];

        for _ in 0..10 {
            let pool_clone = pool.clone();
            let handle = tokio::spawn(async move {
                sqlx::query("SELECT * FROM backends")
                    .fetch_all(&pool_clone)
                    .await
            });
            handles.push(handle);
        }

        for handle in handles {
            let result = handle.await.unwrap();
            assert!(result.is_ok());
            assert_eq!(result.unwrap().len(), 5);
        }
    }

    // ===================
    // Multiple Database Instances Tests
    // ===================

    #[tokio::test]
    async fn test_multiple_in_memory_databases_are_isolated() {
        let db1 = Database::new("sqlite::memory:").await.unwrap();
        let db2 = Database::new("sqlite::memory:").await.unwrap();

        // Insert into db1
        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("db1-backend")
            .bind("subprocess")
            .bind("{}")
            .execute(db1.pool())
            .await
            .unwrap();

        // db2 should not see db1's data
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM backends")
            .fetch_one(db2.pool())
            .await
            .unwrap();

        assert_eq!(count.0, 0);
    }

    // ===================
    // Query Tests
    // ===================

    #[tokio::test]
    async fn test_query_backends_by_transport() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Insert different transport types
        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("subprocess-1")
            .bind("subprocess")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("http-1")
            .bind("http")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("subprocess-2")
            .bind("subprocess")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        // Query only subprocess
        let rows = sqlx::query("SELECT name FROM backends WHERE transport = ?")
            .bind("subprocess")
            .fetch_all(db.pool())
            .await
            .unwrap();

        assert_eq!(rows.len(), 2);
    }

    #[tokio::test]
    async fn test_foreign_key_constraint_enforced() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        // Foreign keys are enforced by sqlx
        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("server")
            .bind("subprocess")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        sqlx::query("INSERT INTO tools (id, server_name, original_name, name, input_schema) VALUES (?, ?, ?, ?, ?)")
            .bind("server/tool1")
            .bind("server")
            .bind("tool1")
            .bind("server/tool1")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        // Deleting backend with existing tools should fail due to FK constraint
        let result = sqlx::query("DELETE FROM backends WHERE name = ?")
            .bind("server")
            .execute(db.pool())
            .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_delete_backend_after_tools_removed() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("server")
            .bind("subprocess")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        sqlx::query("INSERT INTO tools (id, server_name, original_name, name, input_schema) VALUES (?, ?, ?, ?, ?)")
            .bind("server/tool1")
            .bind("server")
            .bind("tool1")
            .bind("server/tool1")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        // First delete tools
        sqlx::query("DELETE FROM tools WHERE server_name = ?")
            .bind("server")
            .execute(db.pool())
            .await
            .unwrap();

        // Now deleting backend should succeed
        let result = sqlx::query("DELETE FROM backends WHERE name = ?")
            .bind("server")
            .execute(db.pool())
            .await;

        assert!(result.is_ok());

        // Verify backend is deleted
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM backends")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(count.0, 0);
    }

    #[tokio::test]
    async fn test_update_backend_status() {
        let db = Database::new("sqlite::memory:").await.unwrap();

        sqlx::query("INSERT INTO backends (name, transport, config) VALUES (?, ?, ?)")
            .bind("my-backend")
            .bind("subprocess")
            .bind("{}")
            .execute(db.pool())
            .await
            .unwrap();

        // Update status
        sqlx::query("UPDATE backends SET status = ?, last_seen = datetime('now') WHERE name = ?")
            .bind("running")
            .bind("my-backend")
            .execute(db.pool())
            .await
            .unwrap();

        let row = sqlx::query("SELECT status, last_seen FROM backends WHERE name = ?")
            .bind("my-backend")
            .fetch_one(db.pool())
            .await
            .unwrap();

        assert_eq!(row.get::<String, _>("status"), "running");
        assert!(row.get::<Option<String>, _>("last_seen").is_some());
    }
}
