//! Project management commands.

use clap::Subcommand;
use colored::Colorize;
use crate::command_options::CommandOptions;
use crate::command_output::{emit_json, emit_text};
use crate::commands::confirm::confirm_action;
use mcp_director_config::loader::{load_config, save_config};
use mcp_director_config::schema::ProjectConfig;
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;

const PROJECT_TABLE_SEPARATOR_WIDTH: usize = 40;

#[derive(Subcommand)]
pub enum ProjectCommands {
    /// List all projects
    List,
    /// Set default project
    Set { name: String },
    /// Add a new project
    Add {
        name: String,
        #[arg(short, long, value_delimiter = ',')]
        servers: Vec<String>,
    },
    /// Edit an existing project (JSON payload)
    Edit { name: String, #[arg(long, value_name = "JSON")] config: String },
    /// Remove a project
    Remove { name: String },
}

/// Executes project management commands against the configuration file.
///
/// # Errors
///
/// Returns an error if the config cannot be loaded or an operation fails.
pub async fn execute(
    command: ProjectCommands,
    config_path: PathBuf,
    options: CommandOptions,
) -> anyhow::Result<()> {
    let mut config = load_config(&config_path)?;
    match command {
        ProjectCommands::List => {
            if options.json {
                let projects = config
                    .projects
                    .iter()
                    .map(|(name, project)| {
                        json!({
                            "name": name,
                            "servers": project.servers.clone(),
                        })
                    })
                    .collect::<Vec<_>>();
                emit_json(options, json!({ "status": "ok", "projects": projects }));
            } else {
                emit_text(
                    options,
                    format!(
                        "{:<20} {:<20}",
                        "PROJECT NAME".bright_cyan(),
                        "SERVERS".bright_cyan()
                    ),
                );
                emit_text(
                    options,
                    "-".repeat(PROJECT_TABLE_SEPARATOR_WIDTH).bright_black(),
                );
                for (name, project) in &config.projects {
                    emit_text(options, format!("{:<20} {:<20?}", name, project.servers));
                }
            }
        }
        ProjectCommands::Set { name } => {
            if !config.projects.contains_key(&name) {
                anyhow::bail!("Project {} not found", name);
            }
            if options.dry_run {
                emit_text(
                    options,
                    format!("Would set project {} as default", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "set", "project": name }),
                );
                return Ok(());
            }
            config.settings.default_project = Some(name.clone());
            save_config(&config_path, &config)?;
            emit_text(
                options,
                format!("Project {} set as default in config", name).green(),
            );
            emit_json(
                options,
                json!({ "status": "ok", "action": "set", "project": name }),
            );
        }
        ProjectCommands::Add { name, servers } => {
            if options.dry_run {
                emit_text(options, format!("Would add project {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "add", "project": name }),
                );
                return Ok(());
            }
            let project_config = ProjectConfig {
                servers,
                overrides: HashMap::new(),
            };
            config.projects.insert(name.clone(), project_config);
            save_config(&config_path, &config)?;
            emit_text(options, format!("Project {} added successfully", name).green());
            emit_json(
                options,
                json!({ "status": "ok", "action": "add", "project": name }),
            );
        }
        ProjectCommands::Edit {
            name,
            config: config_json,
        } => {
            if !config.projects.contains_key(&name) {
                anyhow::bail!("Project {} not found", name);
            }
            let project_config: ProjectConfig = serde_json::from_str(&config_json)
                .map_err(|e| anyhow::anyhow!("Invalid project JSON: {}", e))?;
            if options.dry_run {
                emit_text(options, format!("Would edit project {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "edit", "project": name }),
                );
                return Ok(());
            }
            config.projects.insert(name.clone(), project_config);
            save_config(&config_path, &config)?;
            emit_text(
                options,
                format!("Project {} updated successfully", name).green(),
            );
            emit_json(
                options,
                json!({ "status": "ok", "action": "edit", "project": name }),
            );
        }
        ProjectCommands::Remove { name } => {
            if options.dry_run {
                if !config.projects.contains_key(&name) {
                    anyhow::bail!("Project {} not found", name);
                }
                emit_text(options, format!("Would remove project {}", name).yellow());
                emit_json(
                    options,
                    json!({ "status": "dry_run", "action": "remove", "project": name }),
                );
                return Ok(());
            }
            if !confirm_action(&format!("Remove project {}?", name), options.assume_yes)? {
                emit_text(
                    options,
                    format!("Project {} removal cancelled", name).yellow(),
                );
                emit_json(
                    options,
                    json!({ "status": "cancelled", "action": "remove", "project": name }),
                );
                return Ok(());
            }
            if config.projects.remove(&name).is_some() {
                if config.settings.default_project.as_ref() == Some(&name) {
                    config.settings.default_project = None;
                }
                save_config(&config_path, &config)?;
                emit_text(
                    options,
                    format!("Project {} removed successfully", name).green(),
                );
                emit_json(
                    options,
                    json!({ "status": "ok", "action": "remove", "project": name }),
                );
            } else {
                anyhow::bail!("Project {} not found", name);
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
    async fn test_project_commands() {
        let config_path = create_temp_config();
        let options = CommandOptions {
            json: false,
            dry_run: false,
            assume_yes: true,
        };

        execute(ProjectCommands::List, config_path.clone(), options)
            .await
            .unwrap();

        execute(
            ProjectCommands::Add {
                name: "test".to_string(),
                servers: vec!["s1".to_string()],
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        let project = config.projects.get("test").unwrap();
        assert_eq!(project.servers, vec!["s1".to_string()]);

        let updated_project = ProjectConfig {
            servers: vec!["s1".to_string(), "s2".to_string()],
            overrides: HashMap::new(),
        };
        let updated_json = serde_json::to_string(&updated_project).unwrap();
        execute(
            ProjectCommands::Edit {
                name: "test".to_string(),
                config: updated_json,
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        let project = config.projects.get("test").unwrap();
        assert_eq!(project.servers, vec!["s1".to_string(), "s2".to_string()]);

        execute(
            ProjectCommands::Set {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        assert_eq!(config.settings.default_project, Some("test".to_string()));
        execute(
            ProjectCommands::Set {
                name: "missing".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap_err();
        execute(
            ProjectCommands::Remove {
                name: "test".to_string(),
            },
            config_path.clone(),
            options,
        )
        .await
        .unwrap();
        let config = load_config(&config_path).unwrap();
        assert!(!config.projects.contains_key("test"));
        execute(
            ProjectCommands::Remove {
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
