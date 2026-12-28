use std::path::Path;

use tempfile::TempDir;
use xshell::{Cmd, Shell, cmd};

use crate::errors::{Result, fail};

const EXAMPLE: &str = "examples/folder";
const BUNDLED: &str = "plugins/integrations";
const PLUGINS: &str = "dice,notes";

pub fn check(shell: &Shell) -> Result {
    accept(shell, Path::new(EXAMPLE)).run()?;

    let work = TempDir::new()?;
    let folder = work.path().join("folder");
    cmd!(shell, "cp -R {EXAMPLE} {folder}").run()?;

    shell.write_file(folder.join("mcp.json"), "[{")?;
    refuse(accept(shell, &folder), "mcp.json can't be used")?;
    shell.remove_path(folder.join("mcp.json"))?;

    shell.write_file(folder.join("plugins/crate/Cargo.toml"), "")?;
    refuse(accept(shell, &folder), "it has no plugin.json")?;

    println!("The example folder works.");
    Ok(())
}

fn accept<'a>(shell: &'a Shell, folder: &Path) -> Cmd<'a> {
    cmd!(shell, "cargo run --quiet --locked --package tanuki-server --bin tanuki -- check")
        .env("TANUKI_FOLDER", folder)
        .env("TANUKI_BUNDLED_PLUGINS", BUNDLED)
        .env("TANUKI_MORE_PLUGINS", PLUGINS)
        .env("TANUKI_DATABASE_URL", "postgres://nobody@127.0.0.1:1/nothing")
        .env("TANUKI_SECRET_KEY", "x".repeat(44))
        .env("TANUKI_PLUGIN_HOST_URL", "http://127.0.0.1:1")
        .env("TANUKI_PLUGIN_HOST_TOKEN", "x".repeat(64))
}

fn refuse(command: Cmd<'_>, reason: &str) -> Result {
    let output = command.ignore_status().output()?;
    let text = String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned();

    if output.status.success() || !text.contains(reason) {
        return fail(format!("this should have been refused with `{reason}`:\n{text}"));
    }

    Ok(())
}
