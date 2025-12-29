//! Profile management commands.

use clap::Subcommand;
use colored::Colorize;
use crate::command_options::CommandOptions;
use crate::command_output::{emit_json, emit_text};
use crate::commands::confirm::confirm_action;
use mcp_director_config::loader::{load_config, save_config};
use mcp_director_config::schema::ProfileConfig;
use serde_json::json;
use std::path::PathBuf;

const PROFILE_TABLE_SEPARATOR_WIDTH: usize = 60;

#[derive(Subcommand)]
pub enum ProfileCommands {
    /// List all profiles
    List,
    /// Add a new profile
    Add { name: String },
    /// Edit an existing profile (JSON payload)
    Edit { name: String, #[arg(long, value_name = "JSON")] config: String },
    /// Remove a profile
    Remove { name: String },
}

/// Executes profile management commands against the configuration file.
///
/// # Errors
///
/// Returns an error if the config cannot be loaded or an operation fails.
pub async fn execute(
    command: ProfileCommands,
    config_path: PathBuf,
    options: CommandOptions,
) -> anyhow::Result<()> {
    let mut config = load_config(&config_path)?;

    match command {
        ProfileCommands::List => {
            if options.json {
                let profiles = config
                    .profiles
                    .iter()
                    .map(|(name, profile)| {
                        json!({
                            "name": name,
                            "tools_whitelist": profile.tools_whitelist.clone(),
                            "tools_blacklist": profile.tools_blacklist.clone(),
                            "allow_all_servers": profile.allow_all_servers,
                        })
                    })
                    .collect::<Vec<_>>();
                emit_json(options, json!({ "status": "ok", "profiles": profiles }));
            } else {
                emit_text(
                    options,
                    format!(
                        "{:<20} {:<20} {:<20}",
                        "PROFILE NAME".bright_cyan(),
                        "WHITELIST".bright_cyan(),
                        "BLACKLIST".bright_cyan()
                    ),
                );
                emit_text(
                    options,
                    "-".repeat(PROFILE_TABLE_SEPARATOR_WIDTH).bright_black(),
                );
                for (name, profile) in &config.profiles {
                    emit_text(
                        options,
                        format!(
                            "{:<20} {:<20?} {:<20?}",
                            name, profile.tools_whitelist, profile.tools_blacklist
                        ),
                    );
                }
            }
        }
        ProfileCommands::Add { name } => {
            if options.dry_run {
                emit_text(
                    options,
                    format!("Would add profile {}", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "add", "profile": name }),
                );
                return Ok(());
            }
            let profile_config = ProfileConfig {
                tools_whitelist: vec!["*".to_string()],
                tools_blacklist: vec![],
                log_requests: false,
                rate_limit: None,
                time_restriction: None,
                auth: None,
                allowed_projects: vec![],
                allow_all_servers: true,
            };
            config.profiles.insert(name.clone(), profile_config);
            save_config(&config_path, &config)?;
            emit_text(
                options,
                format!(
                    "Profile {} added successfully (default whitelist: [*])",
                    name
                )
                .green(),
            );
            emit_json(
                options,
                json!({ "status": "ok", "action": "add", "profile": name }),
            );
        }
        ProfileCommands::Edit {
            name,
            config: config_json,
        } => {
            if !config.profiles.contains_key(&name) {
                anyhow::bail!("Profile {} not found", name);
            }
            let profile_config: ProfileConfig = serde_json::from_str(&config_json)
                .map_err(|e| anyhow::anyhow!("Invalid profile JSON: {}", e))?;
            if options.dry_run {
                emit_text(
                    options,
                    format!("Would edit profile {}", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "edit", "profile": name }),
                );
                return Ok(());
            }
            config.profiles.insert(name.clone(), profile_config);
            save_config(&config_path, &config)?;
            emit_text(
                options,
                format!("Profile {} updated successfully", name).green(),
            );
            emit_json(
                options,
                json!({ "status": "ok", "action": "edit", "profile": name }),
            );
        }
        ProfileCommands::Remove { name } => {
            if options.dry_run {
                if !config.profiles.contains_key(&name) {
                    anyhow::bail!("Profile {} not found", name);
                }
                emit_text(
                    options,
                    format!("Would remove profile {}", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "remove", "profile": name }),
                );
                return Ok(());
            }
            if !confirm_action(&format!("Remove profile {}?", name), options.assume_yes)? {
                emit_text(
                    options,
                    format!("Profile {} removal cancelled", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "cancelled", "action": "remove", "profile": name }),
                );
                return Ok(());
            }
            if config.profiles.remove(&name).is_some() {
                save_config(&config_path, &config)?;
                emit_text(
                    options,
                    format!("Profile {} removed successfully", name).green(),
                );
                emit_json(
                    options,
                    json!({ "status": "ok", "action": "remove", "profile": name }),
                );
            } else {
                anyhow::bail!("Profile {} not found", name);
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

    #[tokio::test]
    async fn test_profile_commands() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        execute(ProfileCommands::List, config_path.clone(), options)
            .await
            .unwrap();

        execute(
            ProfileCommands::Add {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        assert!(config.profiles.contains_key("test"));

        let updated_profile = ProfileConfig {
            tools_whitelist: vec!["fs/*".to_string()],
            tools_blacklist: vec!["fs/delete".to_string()],
            log_requests: true,
            rate_limit: None,
            time_restriction: None,
            auth: None,
            allowed_projects: vec![],
            allow_all_servers: false,
        };
        let updated_json = serde_json::to_string(&updated_profile).unwrap();
        execute(
            ProfileCommands::Edit {
                name: "test".to_string(),
                config: updated_json,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        let profile = config.profiles.get("test").unwrap();
        assert_eq!(profile.tools_whitelist, vec!["fs/*".to_string()]);
        assert!(!profile.allow_all_servers);

        execute(
            ProfileCommands::Remove {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        assert!(!config.profiles.contains_key("test"));
        execute(
            ProfileCommands::Remove {
                name: "missing".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap_err();

        let _ = std::fs::remove_file(&config_path);
    }
}
