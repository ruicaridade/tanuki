use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode, ExitStatus};
use std::{env, fs, io};

use serde_json::Value;
use xshell::{Shell, cmd};

use crate::errors::{Result, fail};
use crate::project;

const FOLDER: &str = ".sqlx";
const DATABASE: &str = "tanuki_queries";
const COLLECTED: &str = "TANUKI_COLLECTED_QUERIES";
const MIGRATED: [&str; 4] = ["crates/core", "crates/features/*", "plugins/*/*", "examples/*/plugins/*"];

type Saved = BTreeMap<PathBuf, Vec<u8>>;

pub fn stand_in_for_rustc() -> Option<ExitCode> {
    let collected = PathBuf::from(env::var_os(COLLECTED)?);

    match run_rustc(&collected) {
        Ok(status) if status.success() => Some(ExitCode::SUCCESS),
        Ok(_) => Some(ExitCode::FAILURE),
        Err(error) => {
            eprintln!("error: rustc can't collect queries: {error}");
            Some(ExitCode::FAILURE)
        }
    }
}

fn run_rustc(collected: &Path) -> io::Result<ExitStatus> {
    let mut arguments = env::args_os().skip(1);
    let mut rustc = process::Command::new(arguments.next().unwrap_or_default());
    rustc.args(arguments);

    if let Some(package) = env::var_os("CARGO_MANIFEST_DIR") {
        let package = Path::new(&package).strip_prefix(project::root()).map_err(io::Error::other)?;
        let folder = collected.join(package).join(FOLDER);
        fs::create_dir_all(&folder)?;
        rustc.env("SQLX_OFFLINE_DIR", folder);
    }

    rustc.status()
}

pub fn save(shell: &Shell) -> Result {
    let collected = collect(shell)?;
    let saved = read_saved(shell)?;

    for path in saved.keys().filter(|path| !collected.contains_key(*path)) {
        shell.remove_path(path)?;
    }
    for (path, content) in collected.iter().filter(|(path, content)| saved.get(*path) != Some(*content)) {
        shell.write_file(path, content)?;
    }

    println!("Saved the results of {} queries.", collected.len());
    Ok(())
}

pub fn check(shell: &Shell) -> Result {
    let collected = collect(shell)?;
    let saved = read_saved(shell)?;
    let paths: BTreeSet<_> = collected.keys().chain(saved.keys()).collect();
    let changed: Vec<_> = paths
        .into_iter()
        .filter(|path| collected.get(*path) != saved.get(*path))
        .map(|path| path.display().to_string())
        .collect();

    if !changed.is_empty() {
        return fail(format!("run cargo xtask prepare, these are out of date:\n{}", changed.join("\n")));
    }

    println!("The saved results of {} queries are up to date.", collected.len());
    Ok(())
}

fn collect(shell: &Shell) -> Result<Saved> {
    let database = create_database(shell)?;

    let target = project::root().join("target/queries");
    let collected = project::root().join("target/collected-queries");
    shell.remove_path(&collected)?;
    shell.create_dir(&collected)?;

    let packages = workspace_packages(shell)?;
    let packages = packages.iter().flat_map(|package| ["--package", package]);
    cmd!(shell, "cargo clean --quiet --target-dir {target} {packages...}").quiet().run()?;
    cmd!(shell, "cargo check --workspace --all-targets --all-features --locked --target-dir {target}")
        .env("DATABASE_URL", database)
        .env("RUSTC_WORKSPACE_WRAPPER", env::current_exe()?)
        .env(COLLECTED, &collected)
        .env_remove("SQLX_OFFLINE")
        .run()?;

    read(&collected, &collected)
}

fn workspace_packages(shell: &Shell) -> Result<Vec<String>> {
    let metadata = cmd!(shell, "cargo metadata --no-deps --locked --format-version 1").quiet().read()?;
    let metadata: Value = serde_json::from_str(&metadata)?;
    let packages = metadata["packages"].as_array().into_iter().flatten();
    Ok(packages.filter_map(|package| package["name"].as_str().map(str::to_owned)).collect())
}

fn read_saved(shell: &Shell) -> Result<Saved> {
    let files = cmd!(shell, "git ls-files --cached --others --exclude-standard -- :(glob)**/.sqlx/*.json");
    let files = files.quiet().read()?;
    let root = project::root();
    let mut saved = Saved::new();

    for path in files.lines().map(PathBuf::from).filter(|path| root.join(path).exists()) {
        saved.insert(path.clone(), fs::read(root.join(path))?);
    }

    Ok(saved)
}

fn read(folder: &Path, base: &Path) -> Result<Saved> {
    let mut found = Saved::new();

    for entry in fs::read_dir(folder)? {
        let path = entry?.path();

        if path.is_dir() {
            found.extend(read(&path, base)?);
        } else if let Ok(name) = path.strip_prefix(base) {
            found.insert(name.to_owned(), fs::read(&path)?);
        }
    }

    Ok(found)
}

fn create_database(shell: &Shell) -> Result<String> {
    let server = project::test_database();
    let Some((address, _)) = server.rsplit_once('/') else {
        return fail("TANUKI_TEST_DATABASE_URL doesn't name a database");
    };
    let database = format!("{address}/{DATABASE}");
    let remove = format!("DROP DATABASE IF EXISTS {DATABASE}");
    let create = format!("CREATE DATABASE {DATABASE}");
    psql(shell, &server, &["--command", &remove, "--command", &create])?;

    let folders = MIGRATED.map(|package| format!(":(glob){package}/migrations/*.sql"));
    let files =
        cmd!(shell, "git ls-files --cached --others --exclude-standard -- {folders...}").quiet().read()?;
    let files = files.lines().filter(|file| shell.path_exists(file));
    let files: Vec<_> = files.flat_map(|file| ["--file", file]).collect();
    psql(shell, &database, &files)?;

    Ok(database)
}

fn psql(shell: &Shell, database: &str, arguments: &[&str]) -> Result {
    let command = cmd!(shell, "psql {database} --quiet --no-psqlrc --set ON_ERROR_STOP=1 {arguments...}");
    let command = command.env("PGOPTIONS", "--client-min-messages=warning").ignore_stdout();
    Ok(command.quiet().run()?)
}
