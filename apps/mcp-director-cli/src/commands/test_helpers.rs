//! Shared helpers for command module tests.

use mcp_director_config::loader::save_config;
use mcp_director_config::schema::Config;
use std::path::PathBuf;

pub fn create_temp_config() -> PathBuf {
    write_temp_config(Config::default())
}

pub fn write_temp_config(config: Config) -> PathBuf {
    let path = std::env::temp_dir().join(format!("config_{}.yaml", uuid::Uuid::new_v4()));
    save_config(&path, &config).unwrap();
    path
}
