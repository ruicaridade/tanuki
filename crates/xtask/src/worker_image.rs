use tempfile::NamedTempFile;
use xshell::{Shell, cmd};

use crate::errors::{Result, fail};

const OWNER: &str = "Anthropic PBC";
const REFUSED: &str = "which its licence doesn't let us publish";

pub fn check(shell: &Shell, image: &str) -> Result {
    let archive = NamedTempFile::new()?;
    let path = archive.path();
    let container = cmd!(shell, "docker create {image}").read()?;
    let exported = cmd!(shell, "docker export --output {path} {container}").run();
    cmd!(shell, "docker rm {container}").ignore_stdout().run()?;
    exported?;

    let files = cmd!(shell, "tar --list --file {path}").read()?;
    let files: Vec<_> = files.lines().filter(|file| file.to_lowercase().contains("claude")).collect();
    let notice =
        cmd!(shell, "grep --quiet --text --fixed-strings {OWNER} {path}").ignore_status().output()?;

    match (files.is_empty(), notice.status.code()) {
        (true, Some(1)) => Ok(()),
        (true, Some(0)) => fail(format!("{image} holds Claude Code under another name, {REFUSED}")),
        (false, _) => fail(format!("{image} holds Claude Code, {REFUSED}:\n{}", files.join("\n"))),
        (true, _) => fail(format!("{image} couldn't be searched")),
    }
}
