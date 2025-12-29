//! Startup banner rendering for the CLI.

use colored::Colorize;
use mcp_director_config::schema::Config;

pub fn print_banner(
    log_level: &str,
    config: &Config,
    web_enabled: bool,
    stdio_enabled: bool,
    stdio_project: Option<&str>,
) {
    // Print banner to stderr (to not interfere with STDIO transport on stdout).
    eprintln!("\n{}", "  MCP Director is running!".bright_green().bold());
    eprintln!("  {}", "---------------------------".bright_black());

    if stdio_enabled {
        if let Some(project_name) = stdio_project {
            eprintln!(
                "  {}    {}",
                "STDIO Project:".bright_black(),
                project_name.bright_white()
            );
        }
    }
    eprintln!(
        "  {}    {}",
        "Log Level:".bright_black(),
        log_level.bright_white()
    );

    if config.settings.http.enabled {
        let port = config.settings.http.port;
        let host = &config.settings.http.host;
        eprintln!("\n  {}", "HTTP Endpoints:".bright_blue().bold());
        eprintln!(
            "    {}      http://{}:{}/sse",
            "SSE:".bright_black(),
            host,
            port
        );
        eprintln!(
            "    {}      http://{}:{}/mcp (POST)",
            "HTTP:".bright_black(),
            host,
            port
        );
        eprintln!(
            "    {}      http://{}:{}/api",
            "API:".bright_black(),
            host,
            port
        );
        if web_enabled {
            eprintln!(
                "    {}      http://{}:{}/",
                "Web UI:".bright_magenta(),
                host,
                port
            );
        }
    }

    if stdio_enabled {
        eprintln!("\n  {}", "STDIO Transport:".bright_yellow().bold());
        eprintln!("    {}", "Active and listening on stdin".bright_white());
    }
    eprintln!("  {}\n", "---------------------------".bright_black());
}
