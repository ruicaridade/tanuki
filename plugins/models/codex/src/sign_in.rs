use std::path::Path;
use std::time::Duration;

use serde_json::json;
use tanuki_provider::programs::Stay;
use tanuki_provider::{AccountKind, ModelError, SignInError, SignInMethod, SignInPage, SignInStep};
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::command::codex;
use crate::server::Server;

const ANSWERS_WITHIN: Duration = Duration::from_secs(30);
const DEVICE_CODE: &str = "device";
const REFUSED: &str = "Codex couldn't sign in. Turn on device code sign-in in ChatGPT's security settings, \
                       then try again.";

pub fn account_kind() -> AccountKind {
    AccountKind {
        name: "Codex".to_owned(),
        methods: vec![SignInMethod {
            id: DEVICE_CODE.to_owned(),
            name: "ChatGPT subscription".to_owned(),
            description: "Uses a ChatGPT plan that includes Codex. You enter a code on ChatGPT's page."
                .to_owned(),
        }],
    }
}

pub async fn sign_in(
    program: &Path,
    home: &Path,
    method: &str,
    page: &dyn SignInPage,
    stay: Stay,
) -> Result<(), SignInError> {
    if method != DEVICE_CODE {
        return Err(SignInError::Refused("Codex has no such way to sign in.".to_owned()));
    }

    let mut server = connect(program, home, stay).await?;
    let started = server.ask("account/login/start", json!({ "type": "chatgptDeviceCode" })).await;
    let started = started.map_err(refuse)?;
    let (Some(link), Some(code)) = (started["verificationUrl"].as_str(), started["userCode"].as_str()) else {
        return Err(SignInError::Refused(REFUSED.to_owned()));
    };
    let step = SignInStep { link: link.to_owned(), code: Some(code.to_owned()), wants_code: false };
    page.show(step).await?;

    loop {
        let message = server.next().await.map_err(refuse)?;
        let is_finished = message.method.as_deref() == Some("account/login/completed")
            && message.params["loginId"] == started["loginId"];
        if !is_finished {
            continue;
        }

        let is_signed_in =
            message.params["success"] == true && server.is_signed_in().await.map_err(refuse)?;
        return if is_signed_in { Ok(()) } else { Err(SignInError::Refused(REFUSED.to_owned())) };
    }
}

pub async fn sign_out(program: &Path, home: &Path) {
    let (held, ended) = oneshot::channel::<()>();
    let leave = async {
        if let Ok(mut server) = connect(program, home, held).await {
            server.ask("account/logout", json!({})).await.ok();
        }
    };

    timeout(ANSWERS_WITHIN, leave).await.ok();
    ended.await.ok();
}

async fn connect(
    program: &Path,
    home: &Path,
    held: impl Send + Sync + 'static,
) -> Result<Server, SignInError> {
    let mut command = codex(program, home);
    command.arg("app-server");

    Server::start(command, held)
        .await
        .map_err(|_| SignInError::Refused("Codex couldn't start on the worker.".to_owned()))
}

fn refuse(_: ModelError) -> SignInError {
    SignInError::Refused(REFUSED.to_owned())
}
