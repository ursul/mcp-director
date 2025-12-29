use clap::{Parser, Subcommand};
use crate::command_options::CommandOptions;
use std::path::PathBuf;
mod command_options;
mod command_output;
mod commands;

#[derive(Parser)]
#[command(name = "mcp-director")]
#[command(version)]
#[command(about = "MCP Director - A centralized hub for MCP servers", long_about = None)]
struct Cli {
    /// Path to configuration file
    #[arg(short, long, global = true, default_value = "config/default.yaml")]
    config: PathBuf,

    #[command(subcommand)]
    command: Commands,

    /// Emit machine-readable JSON output for supported commands
    #[arg(long, global = true)]
    json: bool,

    /// Show what would change without applying it
    #[arg(long, global = true)]
    dry_run: bool,

    /// Automatically confirm destructive actions
    #[arg(long, global = true)]
    yes: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the MCP Director server
    Serve(commands::serve::ServeArgs),

    /// Connect to a running MCP Director server via stdio
    ///
    /// This command acts as a bridge between stdio-based MCP clients
    /// (like Claude, Cursor, etc.) and an already-running MCP Director server.
    /// Use this when you want multiple clients to share the same server instance.
    Connect(commands::connect::ConnectArgs),

    /// Manage MCP servers
    Server {
        #[command(subcommand)]
        command: commands::ServerCommands,
    },

    /// Manage projects
    Project {
        #[command(subcommand)]
        command: commands::ProjectCommands,
    },

    /// Manage client profiles
    Profile {
        #[command(subcommand)]
        command: commands::ProfileCommands,
    },

    /// Manage authentication
    Auth {
        #[command(subcommand)]
        command: commands::AuthCommands,
    },

    /// Reload configuration (send signal to running process or trigger via API)
    Reload,
}

enum CommandInvocation {
    Serve(commands::serve::ServeArgs),
    Connect(commands::connect::ConnectArgs),
    Server(commands::ServerCommands, PathBuf, CommandOptions),
    Project(commands::ProjectCommands, PathBuf, CommandOptions),
    Profile(commands::ProfileCommands, PathBuf, CommandOptions),
    Auth(commands::AuthCommands, PathBuf, CommandOptions),
    Reload(PathBuf, CommandOptions),
}

fn init_cli_logging() {
    let _ = tracing_subscriber::fmt()
        .with_target(false)
        .with_level(false)
        .without_time()
        .with_writer(std::io::stdout)
        .try_init();
}

fn normalize_config_path(cli: &mut Cli) {
    if cli.config == std::path::Path::new("config/default.yaml") && !cli.config.exists() {
        cli.config = mcp_director_config::loader::find_config_path();
    }
}

fn dispatch_command(mut cli: Cli) -> CommandInvocation {
    normalize_config_path(&mut cli);
    let options = CommandOptions {
        json: cli.json,
        dry_run: cli.dry_run,
        assume_yes: cli.yes,
    };
    match cli.command {
        Commands::Serve(mut args) => {
            args.config = cli.config;
            CommandInvocation::Serve(args)
        }
        Commands::Connect(args) => CommandInvocation::Connect(args),
        Commands::Server { command } => CommandInvocation::Server(command, cli.config, options),
        Commands::Project { command } => CommandInvocation::Project(command, cli.config, options),
        Commands::Profile { command } => CommandInvocation::Profile(command, cli.config, options),
        Commands::Auth { command } => CommandInvocation::Auth(command, cli.config, options),
        Commands::Reload => CommandInvocation::Reload(cli.config, options),
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    match dispatch_command(cli) {
        CommandInvocation::Serve(args) => {
            commands::serve::execute(args).await?;
        }
        CommandInvocation::Connect(args) => {
            init_cli_logging();
            commands::connect::execute(args).await?;
        }
        CommandInvocation::Server(command, config, options) => {
            init_cli_logging();
            commands::server::execute(command, config, options).await?;
        }
        CommandInvocation::Project(command, config, options) => {
            init_cli_logging();
            commands::project::execute(command, config, options).await?;
        }
        CommandInvocation::Profile(command, config, options) => {
            init_cli_logging();
            commands::profile::execute(command, config, options).await?;
        }
        CommandInvocation::Auth(command, config, options) => {
            init_cli_logging();
            commands::auth::execute(command, config, options).await?;
        }
        CommandInvocation::Reload(config, options) => {
            init_cli_logging();
            commands::reload::execute(config, options).await?;
        }
    }

    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    run(cli).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dispatch_command_serve_overrides_config() {
        let args = commands::serve::ServeArgs {
            config: PathBuf::from("ignored.yaml"),
            log_level: None,
            quiet: true,
            project: None,
            profile: None,
            lang: None,
            no_web: false,
            no_stdio: false,
        };
        let cli = Cli {
            config: PathBuf::from("config/custom.yaml"),
            command: Commands::Serve(args),
            json: false,
            dry_run: false,
            yes: false,
        };

        match dispatch_command(cli) {
            CommandInvocation::Serve(args) => {
                assert_eq!(args.config, PathBuf::from("config/custom.yaml"));
            }
            _ => panic!("expected serve command"),
        }
    }

    #[test]
    fn test_dispatch_command_server_passes_config() {
        let cli = Cli {
            config: PathBuf::from("config/test.yaml"),
            command: Commands::Server {
                command: commands::ServerCommands::List,
            },
            json: false,
            dry_run: false,
            yes: false,
        };

        match dispatch_command(cli) {
            CommandInvocation::Server(command, config, _options) => {
                assert!(matches!(command, commands::ServerCommands::List));
                assert_eq!(config, PathBuf::from("config/test.yaml"));
            }
            _ => panic!("expected server command"),
        }
    }

    #[test]
    fn test_dispatch_command_reload_passes_config() {
        let cli = Cli {
            config: PathBuf::from("config/reload.yaml"),
            command: Commands::Reload,
            json: false,
            dry_run: false,
            yes: false,
        };

        match dispatch_command(cli) {
            CommandInvocation::Reload(config, _options) => {
                assert_eq!(config, PathBuf::from("config/reload.yaml"));
            }
            _ => panic!("expected reload command"),
        }
    }
}
