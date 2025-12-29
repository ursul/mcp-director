use std::sync::OnceLock;
use tracing_subscriber::reload::Handle;
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

static LOG_HANDLE: OnceLock<Handle<EnvFilter, tracing_subscriber::Registry>> = OnceLock::new();

pub fn init_logging(level: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(level));
    let (filter_layer, handle) = tracing_subscriber::reload::Layer::new(filter);

    let _ = LOG_HANDLE.set(handle);

    tracing_subscriber::registry()
        .with(filter_layer)
        .with(fmt::layer().json().with_writer(std::io::stderr))
        .init();
}

pub fn set_log_level(level: &str) -> std::result::Result<(), String> {
    let filter = EnvFilter::new(level);
    match LOG_HANDLE.get() {
        Some(handle) => handle.reload(filter).map_err(|e| e.to_string()),
        None => Err("Logging not initialized".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_init_logging() {
        // Ignore error if logging is already initialized
        let _ = std::panic::catch_unwind(|| {
            init_logging("debug");
        });
    }

    #[test]
    fn test_set_log_level_without_init() {
        let _ = set_log_level("info");
    }
}
