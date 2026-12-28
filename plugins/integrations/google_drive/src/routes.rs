use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::{StatusCode, Url};
use serde_json::{Map, Value, json};
use tanuki_plugin::protocol::{WebAnswer, WebRequest};
use tanuki_plugin::{Core, Refusal, Result, parse};

use crate::drive::Drive;
use crate::errors::{Error, RequestError};
use crate::google::GoogleClients;
use crate::push::{Push, PushVerifier};
use crate::schema::{FileName, FolderFilter, GoogleDriveSearch, GoogleDriveSettings};
use crate::watches::connections;

const BODY_LIMIT: usize = 1024 * 1024;

pub fn answer(answered: Result<WebAnswer, Error>) -> Result<WebAnswer> {
    match answered {
        Ok(answer) => Ok(answer),
        Err(Error::Request(error)) => {
            Ok(json_answer(error.status(), &json!({ "detail": error.to_string() })))
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn receive(verifier: &PushVerifier, request: WebRequest) -> Result<WebAnswer, Error> {
    let authorization = request.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("authorization"));
    let sender = verifier.verify(authorization.map(|(_, value)| value.as_str())).await?;
    let body = BASE64_STANDARD.decode(&request.body_base64).map_err(|_| RequestError::Notification)?;

    if body.len() > BODY_LIMIT {
        return Err(RequestError::TooLarge { limit: BODY_LIMIT }.into());
    }

    let push = Push::read(&body)?;
    let core = Core::from(request.core);
    let pushed = connections::list_pushed_connections(&core, &push.subscription).await?;
    let [connection] = pushed.as_slice() else {
        return Err(RequestError::Unauthenticated.into());
    };
    let settings: GoogleDriveSettings = parse(Value::Object(connection.settings.clone()))?;

    if !settings.notifications.is_some_and(|notifications| sender.serves(&notifications)) {
        return Err(RequestError::Unauthenticated.into());
    }

    let events = push.events(connection.id)?;
    let status = StatusCode::NO_CONTENT.as_u16();
    Ok(WebAnswer { status, headers: Vec::new(), body_base64: String::new(), events })
}

pub async fn list_folders(clients: &GoogleClients, request: WebRequest) -> Result<WebAnswer, Error> {
    let bot = request.bot.ok_or_else(|| Refusal::refused("this route needs a bot"))?;
    let filter: FolderFilter = parse(read_query(&request.query)).map_err(RequestError::Malformed)?;
    let assignment = connections::find_assignment(&Core::from(request.core), bot.id).await?;
    let assignment = assignment.ok_or(RequestError::NotConnected { bot: bot.name })?;

    let name = FileName::try_from(filter.search.trim().to_owned()).ok();
    let search = GoogleDriveSearch::folders(name);
    let found = Drive::open(clients, assignment).search(&search).await.map_err(|_| RequestError::Check)?;
    Ok(json_answer(StatusCode::OK, &json!(found)))
}

fn read_query(query: &str) -> Value {
    let Ok(url) = Url::parse(&format!("http://localhost/?{query}")) else {
        return Value::Null;
    };
    let fields = url.query_pairs().map(|(name, value)| (name.into_owned(), value.into_owned().into()));
    Value::Object(fields.collect::<Map<_, _>>())
}

fn json_answer(status: StatusCode, body: &Value) -> WebAnswer {
    WebAnswer {
        status: status.as_u16(),
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body_base64: BASE64_STANDARD.encode(body.to_string()),
        events: Vec::new(),
    }
}
