use std::path::Path;
use std::process;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::ValueEnum;
use tempfile::TempDir;
use xshell::{Cmd, Shell, cmd};

use crate::errors::{Result, fail};

const EXAMPLE: &str = "examples/folder";
const LATEST: &str = "https://github.com/ruicaridade/tanuki/releases/latest";
const WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: u32 = 60;
const CACHES: &str = "--mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=tanuki-own,target=/source/target,sharing=locked";

#[derive(Clone, Copy, ValueEnum)]
pub enum Direction {
    Save,
    Restore,
}

struct Rehearsal<'a> {
    shell: &'a Shell,
    name: String,
    work: TempDir,
}

impl Drop for Rehearsal<'_> {
    fn drop(&mut self) {
        let Self { shell, name, .. } = self;
        let _ = cmd!(shell, "docker rm --force --volumes {name}").quiet().ignore_status().output();
        let _ = cmd!(shell, "docker network rm {name}").quiet().ignore_status().output();
    }
}

impl Rehearsal<'_> {
    fn run(&self, image: &str, arguments: &[&str]) -> Cmd<'_> {
        let Self { shell, name, work } = self;
        let folder = work.path().join("folder");
        let volume = format!("{}:/etc/tanuki:ro", folder.display());
        let settings = folder.join("tanuki.env");
        let database = format!("TANUKI_DATABASE_URL=postgres://postgres:check@{name}:5432/postgres");

        cmd!(shell, "docker run --rm --network {name} --volume {volume} --env TANUKI_FOLDER=/etc/tanuki")
            .args(["--env", &database, "--env-file"])
            .arg(settings)
            .args([
                "--env",
                "TANUKI_WORKER_URL",
                "--env",
                "TANUKI_WORKER_TOKEN",
                "--env",
                "TANUKI_WORKER_PROVIDER",
            ])
            .arg(image)
            .args(arguments)
    }

    fn refuses(&self, command: Cmd<'_>, reason: &str) -> Result {
        let output = command.ignore_status().output()?;
        let text = [output.stdout, output.stderr].concat();
        let text = String::from_utf8_lossy(&text);

        if output.status.success() || !text.contains(reason) {
            return fail(format!("this should have been refused with `{reason}`:\n{text}"));
        }

        Ok(())
    }
}

pub fn check(shell: &Shell, version: Option<String>, registry: &str) -> Result {
    let version = version.map_or_else(|| latest_release(shell), Ok)?;
    let rehearsal =
        Rehearsal { shell, name: format!("tanuki-check-{}", process::id()), work: TempDir::new()? };
    let name = &rehearsal.name;
    let work = rehearsal.work.path();
    let folder = work.join("folder");
    cmd!(shell, "cp -R {EXAMPLE} {folder}").run()?;

    let source = shell.current_dir();
    let images = cmd!(shell, "deploy/compose/build {folder} --version {version} --registry {registry}")
        .args(["--name", name, "--source"])
        .arg(source)
        .read()?;
    let core = value(&images, "TANUKI_IMAGE=")?;
    let worker = value(&images, "TANUKI_WORKER_IMAGE=")?;
    expect_line(shell, &folder.join("plugins/tanuki.lock"), &format!("version={version}"))?;
    expect_line(shell, &folder.join("plugins/Cargo.lock"), "name = \"parrot\"")?;
    cmd!(shell, "chmod -R a+rX {work}").run()?;

    start_database(&rehearsal)?;
    rehearsal.run(core, &["tanuki", "check"]).run()?;
    rehearsal.run(core, &["tanuki", "migrate"]).run()?;
    let count = "SELECT count(*) FROM notes";
    cmd!(
        shell,
        "docker exec {name} psql --username postgres --quiet --set ON_ERROR_STOP=1 --command {count}"
    )
    .ignore_stdout()
    .run()?;

    let unknown = rehearsal.run(worker, &["tanuki-worker"]);
    let unknown = unknown.env("TANUKI_WORKER_URL", "http://127.0.0.1:1");
    let unknown = unknown.env("TANUKI_WORKER_TOKEN", "x".repeat(40)).env("TANUKI_WORKER_PROVIDER", "nobody");
    rehearsal.refuses(unknown, "parrot")?;

    shell.write_file(folder.join("mcp.json"), "[{")?;
    let broken = rehearsal.run(core, &["tanuki", "check"]);
    rehearsal.refuses(broken, "/etc/tanuki/mcp.json can't be used")?;

    cmd!(shell, "docker image rm {core} {worker}").ignore_stdout().run()?;
    println!("The example folder works.");
    Ok(())
}

pub fn cache(shell: &Shell, direction: Direction, directory: &Path) -> Result {
    let dockerfile = shell.read_file("deploy/docker/Dockerfile")?;
    let Some(image) =
        dockerfile.lines().find_map(|line| line.strip_prefix("FROM ")?.strip_suffix(" AS tanuki"))
    else {
        return fail("deploy/docker/Dockerfile has no stage named tanuki");
    };
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos().to_string();
    shell.create_dir(directory)?;

    let (output, steps) = match direction {
        Direction::Save => (
            format!("type=local,dest={}", directory.display()),
            format!(
                "FROM {image} AS packed\n\
                 ARG STARTED\n\
                 RUN {CACHES} test -d /source/target/release/deps \
                 && mkdir /packed \
                 && tar --create --format=posix --file /packed/dependencies.tar --exclude='*tanuki*' \
                 --exclude=checksum-of-sources --directory / usr/local/cargo/registry source/target\n\
                 FROM scratch\n\
                 COPY --from=packed /packed /\n"
            ),
        ),
        Direction::Restore => (
            "type=cacheonly".to_owned(),
            format!(
                "FROM {image}\n\
                 ARG STARTED\n\
                 RUN {CACHES} --mount=type=bind,target=/packed \
                 tar --extract --file /packed/dependencies.tar --directory /\n"
            ),
        ),
    };
    cmd!(shell, "docker buildx build --build-arg STARTED={started} --output {output} --file - {directory}")
        .stdin(steps)
        .run()?;
    Ok(())
}

fn latest_release(shell: &Shell) -> Result<String> {
    let format = "%{redirect_url}";
    let address = cmd!(
        shell,
        "curl --fail --silent --show-error --head --output /dev/null --write-out {format} {LATEST}"
    )
    .read()?;

    match address.rsplit_once("/v") {
        Some((_, version)) => Ok(version.to_owned()),
        None => fail("GitHub names no latest release"),
    }
}

fn start_database(rehearsal: &Rehearsal<'_>) -> Result {
    let Rehearsal { shell, name, .. } = rehearsal;
    let services = shell.read_file("deploy/compose/compose.yaml")?;
    let image = value(&services, "image: postgres:")?;
    cmd!(shell, "docker network create --internal {name}").ignore_stdout().run()?;
    cmd!(shell, "docker run --detach --name {name} --network {name} --env POSTGRES_PASSWORD=check")
        .arg(format!("postgres:{image}"))
        .ignore_stdout()
        .run()?;

    for _ in 0..LONGEST_WAIT {
        let ready = cmd!(shell, "docker exec {name} pg_isready --quiet --host 127.0.0.1 --username postgres");
        if ready.quiet().ignore_status().output()?.status.success() {
            return Ok(());
        }
        sleep(WAIT);
    }

    fail("the database didn't start")
}

fn value<'a>(text: &'a str, name: &str) -> Result<&'a str> {
    match text.lines().find_map(|line| line.trim().strip_prefix(name)) {
        Some(value) => Ok(value),
        None => fail(format!("there is no {name} in:\n{text}")),
    }
}

fn expect_line(shell: &Shell, file: &Path, expected: &str) -> Result {
    if shell.read_file(file)?.lines().any(|line| line == expected) {
        return Ok(());
    }

    fail(format!("{} has no line `{expected}`", file.display()))
}
