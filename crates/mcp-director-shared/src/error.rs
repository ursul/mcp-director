use thiserror::Error;

#[derive(Error, Debug)]
pub enum DirectorError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("URL parse error: {0}")]
    Url(#[from] url::ParseError),

    #[error("MCP protocol error: {0}")]
    Protocol(String),

    #[error("Backend error: {0}")]
    Backend(String),

    #[error("Config error: {0}")]
    Config(String),

    #[error("Internal error: {0}")]
    Internal(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Validation error: {0}")]
    Validation(String),
}

pub type Result<T> = std::result::Result<T, DirectorError>;

#[cfg(test)]
mod tests {
    use super::*;

    // ===================
    // Display Tests
    // ===================

    #[test]
    fn test_protocol_error_display() {
        let err = DirectorError::Protocol("Invalid message".to_string());
        assert_eq!(err.to_string(), "MCP protocol error: Invalid message");
    }

    #[test]
    fn test_backend_error_display() {
        let err = DirectorError::Backend("Connection failed".to_string());
        assert_eq!(err.to_string(), "Backend error: Connection failed");
    }

    #[test]
    fn test_config_error_display() {
        let err = DirectorError::Config("Invalid format".to_string());
        assert_eq!(err.to_string(), "Config error: Invalid format");
    }

    #[test]
    fn test_internal_error_display() {
        let err = DirectorError::Internal("Unexpected state".to_string());
        assert_eq!(err.to_string(), "Internal error: Unexpected state");
    }

    #[test]
    fn test_not_found_error_display() {
        let err = DirectorError::NotFound("Resource not found".to_string());
        assert_eq!(err.to_string(), "Not found: Resource not found");
    }

    #[test]
    fn test_validation_error_display() {
        let err = DirectorError::Validation("Invalid input".to_string());
        assert_eq!(err.to_string(), "Validation error: Invalid input");
    }

    // ===================
    // From Conversions Tests
    // ===================

    #[test]
    fn test_from_io_error() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let err: DirectorError = io_err.into();
        assert!(err.to_string().contains("IO error"));
    }

    #[test]
    fn test_from_json_error() {
        let json_str = "{ invalid json }";
        let json_err: serde_json::Error = serde_json::from_str::<serde_json::Value>(json_str).unwrap_err();
        let err: DirectorError = json_err.into();
        assert!(err.to_string().contains("Serialization error"));
    }

    #[test]
    fn test_from_yaml_error() {
        let yaml_str = "key: [invalid";
        let yaml_err: serde_yaml::Error = serde_yaml::from_str::<serde_yaml::Value>(yaml_str).unwrap_err();
        let err: DirectorError = yaml_err.into();
        assert!(err.to_string().contains("YAML error"));
    }

    #[test]
    fn test_from_url_error() {
        let url_err: url::ParseError = url::Url::parse("not a valid url").unwrap_err();
        let err: DirectorError = url_err.into();
        assert!(err.to_string().contains("URL parse error"));
    }

    // ===================
    // Debug Tests
    // ===================

    #[test]
    fn test_protocol_error_debug() {
        let err = DirectorError::Protocol("test".to_string());
        let debug = format!("{:?}", err);
        assert!(debug.contains("Protocol"));
        assert!(debug.contains("test"));
    }

    #[test]
    fn test_backend_error_debug() {
        let err = DirectorError::Backend("test".to_string());
        let debug = format!("{:?}", err);
        assert!(debug.contains("Backend"));
    }

    // ===================
    // Result Type Tests
    // ===================

    #[test]
    fn test_result_ok() {
        let result: Result<i32> = Ok(42);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    fn test_result_err() {
        let result: Result<i32> = Err(DirectorError::NotFound("item".to_string()));
        assert!(result.is_err());
    }

    #[test]
    fn test_result_map() {
        let result: Result<i32> = Ok(10);
        let mapped = result.map(|x| x * 2);
        assert_eq!(mapped.unwrap(), 20);
    }

    #[test]
    fn test_result_and_then() {
        fn double(x: i32) -> Result<i32> {
            Ok(x * 2)
        }

        let result: Result<i32> = Ok(10);
        let chained = result.and_then(double);
        assert_eq!(chained.unwrap(), 20);
    }

    // ===================
    // Error Chain Tests
    // ===================

    #[test]
    fn test_error_source_io() {
        use std::error::Error;

        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "test");
        let err: DirectorError = io_err.into();

        // The source should be the underlying IO error
        assert!(err.source().is_some());
    }

    #[test]
    fn test_error_source_string_variants() {
        use std::error::Error;

        let err = DirectorError::Protocol("test".to_string());
        // String variants don't have a source
        assert!(err.source().is_none());
    }

    // ===================
    // Clone and Comparison Tests
    // ===================

    #[test]
    fn test_error_messages_unique() {
        let err1 = DirectorError::Protocol("msg1".to_string());
        let err2 = DirectorError::Backend("msg1".to_string());

        assert_ne!(err1.to_string(), err2.to_string());
    }
}
