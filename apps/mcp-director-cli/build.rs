use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=MCP_DIRECTOR_SKIP_WEB_BUILD");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let web_dir = manifest_dir.join("../mcp-director-web");

    for path in [
        "src",
        "static",
        "package.json",
        "package-lock.json",
        "svelte.config.js",
        "vite.config.js",
        "tailwind.config.js",
        "postcss.config.js",
    ] {
        println!("cargo:rerun-if-changed={}", web_dir.join(path).display());
    }

    let skip_build = env::var("MCP_DIRECTOR_SKIP_WEB_BUILD")
        .ok()
        .filter(|value| !value.is_empty() && value != "0")
        .is_some();

    let build_dir = web_dir.join("build");
    let index_file = build_dir.join("index.html");

    if skip_build {
        if !index_file.exists() {
            panic!(
                "MCP_DIRECTOR_SKIP_WEB_BUILD is set, but {} is missing. Run `cd {} && npm run build` or unset MCP_DIRECTOR_SKIP_WEB_BUILD.",
                index_file.display(),
                web_dir.display()
            );
        }
        println!("cargo:warning=Skipping web UI build (MCP_DIRECTOR_SKIP_WEB_BUILD set).");
        return;
    }

    if !web_dir.exists() {
        panic!("Web UI directory not found: {}", web_dir.display());
    }

    if !web_dir.join("node_modules").exists() {
        let npm_args = if web_dir.join("package-lock.json").exists() {
            vec!["ci"]
        } else {
            vec!["install"]
        };
        run_command(&web_dir, "npm", &npm_args);
    }

    run_command(&web_dir, "npm", &["run", "build"]);

    if !index_file.exists() {
        panic!("Web UI build did not produce {}", index_file.display());
    }
}

fn run_command(dir: &PathBuf, program: &str, args: &[&str]) {
    let mut command = Command::new(npm_program(program));
    command.current_dir(dir).args(args);
    let status = command.status().unwrap_or_else(|err| {
        panic!("Failed to run {}: {}", program, err);
    });
    if !status.success() {
        panic!("Command failed: {} {}", program, args.join(" "));
    }
}

fn npm_program(program: &str) -> String {
    if cfg!(windows) {
        format!("{}.cmd", program)
    } else {
        program.to_string()
    }
}
