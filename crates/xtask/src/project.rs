use std::env;
use std::path::{Path, PathBuf};

use xshell::{Shell, cmd};

use crate::errors::Result;
use crate::folder;

const TEST_DATABASE: &str = "postgres://tanuki:tanuki@127.0.0.1:5432/postgres";
const DASHBOARD: &str = "crates/features/dashboard/web";
const PROGRAMS: [&str; 6] = [
    "tanuki-server",
    "tanuki-computer",
    "tanuki-kubernetes",
    "tanuki-docker",
    "tanuki-acp",
    "tanuki-plugin-host",
];

pub fn root() -> PathBuf {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask is in crates");
    crates.parent().expect("crates is in the repository").to_owned()
}

pub fn set_up(shell: &Shell) -> Result {
    cmd!(shell, "npm ci --ignore-scripts --prefix {DASHBOARD}").run()?;
    cmd!(shell, "prek install").run()?;

    if !shell.path_exists(".env") {
        shell.copy_file(".env.example", ".env")?;
    }

    Ok(())
}

pub fn build_dashboard(shell: &Shell) -> Result {
    Ok(cmd!(shell, "npm run --prefix {DASHBOARD} build").run()?)
}

pub fn build(shell: &Shell) -> Result {
    build_dashboard(shell)?;
    let plugins = cmd!(shell, "deploy/docker/plugin-programs").read()?;
    let packages = PROGRAMS.into_iter().chain(plugins.lines()).flat_map(|program| ["--package", program]);
    Ok(cmd!(shell, "cargo build --release --locked {packages...}").run()?)
}

pub fn lint(shell: &Shell) -> Result {
    Ok(cmd!(shell, "cargo clippy --workspace --all-targets --all-features --locked -- --deny warnings")
        .run()?)
}

pub fn test(shell: &Shell) -> Result {
    let command = cmd!(shell, "cargo test --workspace --all-features --locked");
    Ok(command.env("TANUKI_TEST_DATABASE_URL", test_database()).run()?)
}

pub fn test_programs(shell: &Shell) -> Result {
    let command =
        cmd!(shell, "cargo test --package tanuki-claude-code --package tanuki-codex --locked -- --ignored");
    Ok(command.env("TANUKI_TEST_DATABASE_URL", test_database()).run()?)
}

pub fn audit(shell: &Shell) -> Result {
    cmd!(shell, "cargo deny --locked check advisories licenses sources").run()?;
    Ok(cmd!(shell, "npm audit --prefix {DASHBOARD} --audit-level=high --omit=dev").run()?)
}

pub fn check(shell: &Shell) -> Result {
    lint(shell)?;
    test(shell)?;
    folder::check(shell)?;
    cmd!(shell, "npm run --prefix {DASHBOARD} check").run()?;
    Ok(cmd!(shell, "prek run --all-files").run()?)
}

pub fn start_database(shell: &Shell) -> Result {
    Ok(cmd!(shell, "docker compose up --detach --wait postgres").run()?)
}

pub fn test_database() -> String {
    env::var("TANUKI_TEST_DATABASE_URL").unwrap_or_else(|_| TEST_DATABASE.to_owned())
}
