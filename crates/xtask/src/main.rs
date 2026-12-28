mod chart;
mod develop;
mod errors;
mod folder;
mod project;
mod queries;
mod worker_image;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use xshell::Shell;

use crate::errors::Result;

#[derive(Parser)]
#[command(name = "cargo xtask", about = "Builds, checks and runs Tanuki from a checkout")]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Install what the dashboard and the Git hooks need")]
    Setup,
    #[command(about = "Run this checkout in a local cluster")]
    Develop {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, help = "More options for Helm")]
        helm: Vec<String>,
    },
    #[command(about = "Start a PostgreSQL for the tests, the queries and a local Tanuki")]
    Database,
    #[command(about = "Save what each query returns, so that a build needs no database")]
    Prepare {
        #[arg(long, help = "Change nothing and fail when a saved result is out of date")]
        check: bool,
    },
    #[command(about = "Build the dashboard")]
    Dashboard,
    #[command(about = "Build the dashboard and every program of a release")]
    Build,
    #[command(about = "Run Clippy")]
    Lint,
    #[command(about = "Run the tests")]
    Test {
        #[arg(long, help = "Run only those that need the claude and codex programs")]
        programs: bool,
    },
    #[command(about = "Look for vulnerable dependencies and refused licenses")]
    Audit,
    #[command(about = "Run everything that a change must pass")]
    Check,
    #[command(about = "Check what the Helm chart renders")]
    CheckChart,
    #[command(about = "Build and run the example folder on top of a release")]
    CheckFolder {
        #[arg(long, help = "The latest release by default")]
        version: Option<String>,
        #[arg(long, default_value = "ghcr.io/ruicaridade")]
        registry: String,
    },
    #[command(about = "Move the compiled dependencies of a folder's plugins between Docker and a file")]
    FolderCache {
        #[arg(value_enum)]
        direction: folder::Direction,
        directory: PathBuf,
    },
    #[command(about = "Check that an image doesn't hold Claude Code")]
    CheckWorkerImage { image: String },
}

fn main() -> ExitCode {
    if let Some(code) = queries::stand_in_for_rustc() {
        return code;
    }

    match run(Arguments::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result {
    let shell = Shell::new()?;
    shell.change_dir(project::root());

    match command {
        Command::Setup => project::set_up(&shell),
        Command::Develop { helm } => develop::develop(&shell, &helm),
        Command::Database => project::start_database(&shell),
        Command::Prepare { check: false } => queries::save(&shell),
        Command::Prepare { check: true } => queries::check(&shell),
        Command::Dashboard => project::build_dashboard(&shell),
        Command::Build => project::build(&shell),
        Command::Lint => project::lint(&shell),
        Command::Test { programs: false } => project::test(&shell),
        Command::Test { programs: true } => project::test_programs(&shell),
        Command::Audit => project::audit(&shell),
        Command::Check => project::check(&shell),
        Command::CheckChart => chart::check(&shell),
        Command::CheckFolder { version, registry } => folder::check(&shell, version, &registry),
        Command::FolderCache { direction, directory } => folder::cache(&shell, direction, &directory),
        Command::CheckWorkerImage { image } => worker_image::check(&shell, &image),
    }
}
