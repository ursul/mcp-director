//! Authentication management commands.

use crate::command_options::CommandOptions;
use crate::command_output::{emit_json, emit_text};
use crate::commands::confirm::confirm_action;
use clap::Subcommand;
use colored::Colorize;
use mcp_director_config::loader::{load_config, save_config};
use serde_json::json;
use std::io::{self, Write};
use std::path::PathBuf;

/// Bcrypt cost factor (same as transport crate)
const BCRYPT_COST: u32 = 12;

#[derive(Subcommand)]
pub enum AuthCommands {
    /// Enable authentication
    Enable {
        /// Password (if not provided, will prompt interactively)
        #[arg(short, long)]
        password: Option<String>,
        /// Reset password even if one is already configured
        #[arg(long)]
        reset_password: bool,
    },
    /// Disable authentication
    Disable,
    /// Show current authentication status
    Status,
}

fn prompt_password(prompt: &str) -> anyhow::Result<String> {
    print!("{}", prompt);
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(input.trim().to_string())
}

fn hash_password(password: &str) -> anyhow::Result<String> {
    bcrypt::hash(password, BCRYPT_COST)
        .map_err(|e| anyhow::anyhow!("Failed to hash password: {}", e))
}

/// Executes authentication management commands.
///
/// # Errors
///
/// Returns an error if the config cannot be loaded or an operation fails.
pub async fn execute(
    command: AuthCommands,
    config_path: PathBuf,
    options: CommandOptions,
) -> anyhow::Result<()> {
    match command {
        AuthCommands::Enable { password, reset_password } => {
            let mut config = load_config(&config_path)?;
            let has_password = !config.settings.auth.password_hash.is_empty();

            // Determine if we need a new password
            let need_password = if has_password && !reset_password {
                // Password exists, ask if user wants to reset
                if password.is_some() {
                    // User provided password explicitly, treat as reset
                    true
                } else if options.assume_yes {
                    // --yes flag, don't reset existing password
                    false
                } else {
                    // Ask interactively
                    confirm_action("Password already configured. Reset it?", false)?
                }
            } else {
                // No password or reset requested
                true
            };

            if need_password {
                let pwd = match password {
                    Some(p) => p,
                    None => {
                        let p = prompt_password("Enter new password: ")?;
                        if p.is_empty() {
                            anyhow::bail!("Password cannot be empty");
                        }
                        p
                    }
                };

                if pwd.is_empty() {
                    anyhow::bail!("Password cannot be empty");
                }

                if options.dry_run {
                    emit_text(options, "Would enable authentication with new password".yellow());
                    emit_json(options, json!({ "status": "dry_run", "action": "enable", "password_reset": true }));
                    return Ok(());
                }

                config.settings.auth.password_hash = hash_password(&pwd)?;
            } else if options.dry_run {
                emit_text(options, "Would enable authentication (keeping existing password)".yellow());
                emit_json(options, json!({ "status": "dry_run", "action": "enable", "password_reset": false }));
                return Ok(());
            }

            config.settings.auth.enabled = true;
            save_config(&config_path, &config)?;

            if need_password {
                emit_text(options, "Authentication enabled with new password".green());
                emit_json(options, json!({ "status": "ok", "action": "enable", "password_reset": true }));
            } else {
                emit_text(options, "Authentication enabled".green());
                emit_json(options, json!({ "status": "ok", "action": "enable", "password_reset": false }));
            }
        }

        AuthCommands::Disable => {
            let mut config = load_config(&config_path)?;

            if options.dry_run {
                emit_text(options, "Would disable authentication".yellow());
                emit_json(options, json!({ "status": "dry_run", "action": "disable" }));
                return Ok(());
            }

            if !config.settings.auth.enabled {
                emit_text(options, "Authentication is already disabled".yellow());
                emit_json(options, json!({ "status": "ok", "action": "disable", "was_enabled": false }));
                return Ok(());
            }

            if !confirm_action("Disable authentication?", options.assume_yes)? {
                emit_text(options, "Cancelled".yellow());
                emit_json(options, json!({ "status": "cancelled", "action": "disable" }));
                return Ok(());
            }

            config.settings.auth.enabled = false;
            save_config(&config_path, &config)?;

            emit_text(options, "Authentication disabled".green());
            emit_json(options, json!({ "status": "ok", "action": "disable", "was_enabled": true }));
        }

        AuthCommands::Status => {
            let config = load_config(&config_path)?;
            let auth = &config.settings.auth;
            let password_configured = !auth.password_hash.is_empty();

            if options.json {
                emit_json(
                    options,
                    json!({
                        "status": "ok",
                        "enabled": auth.enabled,
                        "username": auth.username,
                        "password_configured": password_configured,
                    }),
                );
            } else {
                let enabled_str = if auth.enabled {
                    "enabled".green()
                } else {
                    "disabled".yellow()
                };
                let pwd_str = if password_configured {
                    "yes".green()
                } else {
                    "no".red()
                };

                emit_text(options, format!("Authentication: {}", enabled_str));
                emit_text(options, format!("Username: {}", auth.username));
                emit_text(options, format!("Password configured: {}", pwd_str));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_helpers::create_temp_config;
    use mcp_director_config::loader::load_config;

    // ===================
    // Enable Tests
    // ===================

    #[tokio::test]
    async fn test_enable_with_password() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        // Clear password first
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = false;
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("testpass".to_string()),
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(config.settings.auth.enabled);
        assert!(!config.settings.auth.password_hash.is_empty());
        assert!(bcrypt::verify("testpass", &config.settings.auth.password_hash).unwrap());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_enable_with_existing_password_no_reset() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true, // This means "don't reset" when password exists
        };

        // Set existing password
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = false;
        let original_hash = bcrypt::hash("original", BCRYPT_COST).unwrap();
        config.settings.auth.password_hash = original_hash.clone();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: None,
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(config.settings.auth.enabled);
        // Password should remain unchanged
        assert_eq!(config.settings.auth.password_hash, original_hash);

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_enable_with_reset_password_flag() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        // Set existing password
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = false;
        let original_hash = bcrypt::hash("original", BCRYPT_COST).unwrap();
        config.settings.auth.password_hash = original_hash.clone();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("newpassword".to_string()),
                reset_password: true,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(config.settings.auth.enabled);
        // Password should be changed
        assert_ne!(config.settings.auth.password_hash, original_hash);
        assert!(bcrypt::verify("newpassword", &config.settings.auth.password_hash).unwrap());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_enable_dry_run() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: true,
            assume_yes: true,
        };

        // Clear password
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = false;
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("testpass".to_string()),
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        // Nothing should change
        let config = load_config(&config_path).unwrap();
        assert!(!config.settings.auth.enabled);
        assert!(config.settings.auth.password_hash.is_empty());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_enable_json_output() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: true,
            dry_run: false,
            assume_yes: true,
        };

        // Clear password
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("testpass".to_string()),
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    // ===================
    // Disable Tests
    // ===================

    #[tokio::test]
    async fn test_disable_auth() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        // Enable auth first
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = true;
        config.settings.auth.password_hash = "$2b$12$test".to_string();
        save_config(&config_path, &config).unwrap();

        execute(AuthCommands::Disable, config_path.clone(), options)
            .await
            .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(!config.settings.auth.enabled);
        // Password hash should remain (for easy re-enable)
        assert!(!config.settings.auth.password_hash.is_empty());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_disable_already_disabled() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        // Ensure disabled
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = false;
        save_config(&config_path, &config).unwrap();

        execute(AuthCommands::Disable, config_path.clone(), options)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_disable_dry_run() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: true,
            assume_yes: true,
        };

        // Enable auth first
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = true;
        save_config(&config_path, &config).unwrap();

        execute(AuthCommands::Disable, config_path.clone(), options)
            .await
            .unwrap();

        // Should still be enabled
        let config = load_config(&config_path).unwrap();
        assert!(config.settings.auth.enabled);

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_disable_json_output() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: true,
            dry_run: false,
            assume_yes: true,
        };

        execute(AuthCommands::Disable, config_path.clone(), options)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    // ===================
    // Status Tests
    // ===================

    #[tokio::test]
    async fn test_status_text_output() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        execute(AuthCommands::Status, config_path.clone(), options)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_status_json_output() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: true,
            dry_run: false,
            assume_yes: true,
        };

        execute(AuthCommands::Status, config_path.clone(), options)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_status_shows_enabled_state() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: true,
            dry_run: false,
            assume_yes: true,
        };

        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = true;
        config.settings.auth.password_hash = "$2b$12$test".to_string();
        config.settings.auth.username = "testuser".to_string();
        save_config(&config_path, &config).unwrap();

        execute(AuthCommands::Status, config_path.clone(), options)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_status_shows_disabled_state() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: true,
            dry_run: false,
            assume_yes: true,
        };

        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = false;
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(AuthCommands::Status, config_path.clone(), options)
            .await
            .unwrap();

        let _ = std::fs::remove_file(&config_path);
    }

    // ===================
    // Edge Cases
    // ===================

    #[tokio::test]
    async fn test_bcrypt_cost_constant() {
        assert_eq!(BCRYPT_COST, 12);
        assert!(BCRYPT_COST >= 10);
        assert!(BCRYPT_COST <= 14);
    }

    #[tokio::test]
    async fn test_password_special_characters() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("p@$$w0rd!#$%^&*()".to_string()),
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(bcrypt::verify("p@$$w0rd!#$%^&*()", &config.settings.auth.password_hash).unwrap());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_password_unicode() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("пароль123".to_string()),
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(bcrypt::verify("пароль123", &config.settings.auth.password_hash).unwrap());

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_hash_password_helper() {
        let hash = hash_password("test").unwrap();
        assert!(hash.starts_with("$2b$12$"));
        assert!(bcrypt::verify("test", &hash).unwrap());
    }

    #[tokio::test]
    async fn test_enable_preserves_username() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.username = "customuser".to_string();
        config.settings.auth.password_hash = String::new();
        save_config(&config_path, &config).unwrap();

        execute(
            AuthCommands::Enable {
                password: Some("testpass".to_string()),
                reset_password: false,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();

        let config = load_config(&config_path).unwrap();
        assert_eq!(config.settings.auth.username, "customuser");

        let _ = std::fs::remove_file(&config_path);
    }

    #[tokio::test]
    async fn test_disable_preserves_password_hash() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        let hash = bcrypt::hash("mypassword", BCRYPT_COST).unwrap();
        let mut config = load_config(&config_path).unwrap();
        config.settings.auth.enabled = true;
        config.settings.auth.password_hash = hash.clone();
        save_config(&config_path, &config).unwrap();

        execute(AuthCommands::Disable, config_path.clone(), options)
            .await
            .unwrap();

        let config = load_config(&config_path).unwrap();
        assert!(!config.settings.auth.enabled);
        // Password preserved for easy re-enable
        assert_eq!(config.settings.auth.password_hash, hash);

        let _ = std::fs::remove_file(&config_path);
    }
}
