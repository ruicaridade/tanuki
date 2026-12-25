use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use tanuki_provider::programs::{Running, Stay};
use tanuki_provider::{AccountKind, SignInError, SignInMethod, SignInPage, SignInStep};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::oneshot;
use tokio::time::timeout;
use url::Url;

use crate::command::claude;

const ANSWERS_WITHIN: Duration = Duration::from_secs(30);
const LONGEST_CODE: usize = 4_096;
const MOST_OUTPUT: usize = 64 * 1024;
const PAGES: [&str; 3] = ["claude.ai", "claude.com", "anthropic.com"];
const REFUSED: &str = "Claude Code couldn't sign in. Try again.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    logged_in: bool,
}

pub fn account_kind() -> AccountKind {
    let method = |id: &str, name: &str, description: &str| SignInMethod {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
    };

    AccountKind {
        name: "Claude Code".to_owned(),
        methods: vec![
            method("claudeai", "Claude subscription", "Uses a Pro, Max, Team or Enterprise plan."),
            method("console", "Anthropic Console", "Pays per use from an Anthropic Console account."),
            method("sso", "Single sign-on", "Uses your organization's sign-in."),
        ],
    }
}

pub async fn sign_in(
    program: &Path,
    home: &Path,
    method: &str,
    page: &dyn SignInPage,
    stay: Stay,
) -> Result<(), SignInError> {
    if !account_kind().offers(method) {
        return Err(SignInError::Refused("Claude Code has no such way to sign in.".to_owned()));
    }

    let mut command = claude(program, home);
    command.args(["auth", "login", &format!("--{method}")]).env("BROWSER", "true");
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut running = Running::start(command, stay).map_err(refuse)?;
    let child = running.child();
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(SignInError::Refused(REFUSED.to_owned()));
    };

    let exited = tokio::select! {
        finished = follow(input, output, page) => {
            finished?;
            child.wait().await
        }
        exited = child.wait() => exited,
    };

    if !exited.map_err(refuse)?.success() || !is_signed_in(program, home).await? {
        return Err(SignInError::Refused(REFUSED.to_owned()));
    }
    Ok(())
}

pub async fn sign_out(program: &Path, home: &Path) {
    let mut command = claude(program, home);
    command.args(["auth", "logout"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let (held, ended) = oneshot::channel::<()>();

    if let Ok(mut running) = Running::start(command, held) {
        timeout(ANSWERS_WITHIN, running.child().wait()).await.ok();
    }
    ended.await.ok();
}

async fn is_signed_in(program: &Path, home: &Path) -> Result<bool, SignInError> {
    let mut command = claude(program, home);
    command.args(["auth", "status", "--json"]).stdin(Stdio::null()).kill_on_drop(true);
    let answer = timeout(ANSWERS_WITHIN, command.output()).await.map_err(refuse)?.map_err(refuse)?;

    Ok(serde_json::from_slice::<Status>(&answer.stdout).is_ok_and(|status| status.logged_in))
}

async fn follow(
    mut input: ChildStdin,
    mut output: ChildStdout,
    page: &dyn SignInPage,
) -> Result<(), SignInError> {
    let link = timeout(ANSWERS_WITHIN, find_link(&mut output)).await.map_err(refuse)??;
    page.show(SignInStep { link, code: None, wants_code: true }).await?;

    let drain = async { tokio::io::copy(&mut output, &mut tokio::io::sink()).await };
    let paste = async {
        let code = page.code().await?;
        let code = code.trim();
        if code.is_empty() || code.len() > LONGEST_CODE || code.contains(char::is_whitespace) {
            return Err(SignInError::Refused("That code can't be right. Start again.".to_owned()));
        }

        input.write_all(format!("{code}\n").as_bytes()).await.map_err(refuse)
    };
    let (_, pasted) = tokio::join!(drain, paste);
    pasted
}

async fn find_link(output: &mut ChildStdout) -> Result<String, SignInError> {
    let mut printed = Vec::new();

    while printed.len() < MOST_OUTPUT && output.read_buf(&mut printed).await.map_err(refuse)? > 0 {
        let text = String::from_utf8_lossy(&printed);
        let whole = text.rsplit_once(char::is_whitespace).map_or("", |(whole, _)| whole);

        if let Some(link) = whole.split(|next: char| next.is_whitespace() || next.is_control()).find(is_page)
        {
            return Ok(link.to_owned());
        }
    }
    Err(SignInError::Refused(REFUSED.to_owned()))
}

fn is_page(text: &&str) -> bool {
    let Ok(link) = Url::parse(text) else {
        return false;
    };
    let is_known = |host: &str| {
        PAGES.iter().any(|page| {
            host.strip_suffix(page).is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
    };

    link.scheme() == "https" && link.password().is_none() && link.host_str().is_some_and(is_known)
}

fn refuse(error: impl Into<Box<dyn std::error::Error>>) -> SignInError {
    let error: Box<dyn std::error::Error> = error.into();
    let is_missing =
        error.downcast_ref::<io::Error>().is_some_and(|error| error.kind() == io::ErrorKind::NotFound);

    SignInError::Refused(match is_missing {
        true => "Claude Code isn't installed on the worker.".to_owned(),
        false => REFUSED.to_owned(),
    })
}
