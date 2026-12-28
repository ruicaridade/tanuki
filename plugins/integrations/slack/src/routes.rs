use axum::http::{StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki_plugin::Refusal;
use tanuki_plugin::protocol::{PluginBot, PluginEvent, PluginUser, WebAnswer, WebRequest};
use tracing::error;

use crate::apps::Apps;
use crate::desk::Desk;
use crate::errors::{Failure, Problem, Result};
use crate::schema::{
    AppId, SlackAppCreate, SlackAppTokenUpdate, SlackBotTokenUpdate, SlackWorkspaceCreate, TeamId,
};
use crate::workspaces::Workspaces;

pub struct Routes<'a> {
    pub desk: &'a Desk,
}

impl Routes<'_> {
    pub async fn request(&self, request: &WebRequest) -> Result<WebAnswer> {
        let route = request.route.as_deref().unwrap_or(&request.path);

        match (&*request.method, route) {
            ("PUT", "/workspaces") => self.grant_workspace(request).await,
            ("GET", "/workspaces") => self.list_workspaces().await,
            ("DELETE", "/workspaces/{team_id}") => self.delete_workspace(request).await,
            ("POST", "/workspaces/{team_id}/forget") => self.forget_workspace(request).await,
            ("POST", "/workspaces/{team_id}/apps/{app_id}/forget") => self.forget_app(request).await,
            ("GET", "/bots/{name}/apps") => self.list_apps(request).await,
            ("POST", "/bots/{name}/apps") => self.connect_app(request).await,
            ("PUT", "/bots/{name}/apps/{team_id}/bot-token") => self.add_bot_token(request).await,
            ("PUT", "/bots/{name}/apps/{team_id}/app-token") => self.add_app_token(request).await,
            _ => Ok(empty(StatusCode::NOT_FOUND, Vec::new())),
        }
    }

    async fn grant_workspace(&self, request: &WebRequest) -> Result<WebAnswer> {
        let grant: SlackWorkspaceCreate = parse_body(request)?;
        let workspace = Workspaces { desk: self.desk }.grant(&grant).await?;
        answer(StatusCode::OK, &workspace.detail(), Vec::new())
    }

    async fn list_workspaces(&self) -> Result<WebAnswer> {
        let workspaces = Workspaces { desk: self.desk }.list().await?;
        answer(StatusCode::OK, &workspaces, Vec::new())
    }

    async fn delete_workspace(&self, request: &WebRequest) -> Result<WebAnswer> {
        let team_id: TeamId = parameter(request, "team_id")?;
        let requested = Workspaces { desk: self.desk }.request_removal(&team_id).await?;
        Ok(empty(StatusCode::NO_CONTENT, vec![requested]))
    }

    async fn forget_workspace(&self, request: &WebRequest) -> Result<WebAnswer> {
        let team_id: TeamId = parameter(request, "team_id")?;
        Apps { desk: self.desk }.forget_workspace(&team_id, user(request)?.id).await?;
        Ok(empty(StatusCode::NO_CONTENT, Vec::new()))
    }

    async fn forget_app(&self, request: &WebRequest) -> Result<WebAnswer> {
        let team_id: TeamId = parameter(request, "team_id")?;
        let app_id: AppId = parameter(request, "app_id")?;
        Apps { desk: self.desk }.forget_app(&team_id, &app_id, user(request)?.id).await?;
        Ok(empty(StatusCode::NO_CONTENT, Vec::new()))
    }

    async fn list_apps(&self, request: &WebRequest) -> Result<WebAnswer> {
        let apps = Apps { desk: self.desk }.list(bot(request)?.id).await?;
        answer(StatusCode::OK, &apps, Vec::new())
    }

    async fn connect_app(&self, request: &WebRequest) -> Result<WebAnswer> {
        let connection: SlackAppCreate = parse_body(request)?;
        let apps = Apps { desk: self.desk };
        let (app, events) = apps.connect(bot(request)?.id, &connection.team_id, None).await?;
        answer(StatusCode::ACCEPTED, &app, events)
    }

    async fn add_bot_token(&self, request: &WebRequest) -> Result<WebAnswer> {
        let team_id: TeamId = parameter(request, "team_id")?;
        let SlackBotTokenUpdate { bot_token } = parse_body(request)?;
        let apps = Apps { desk: self.desk };
        let email = request.user.as_ref().map(|user| &*user.email);
        let app = apps.add_bot_token(bot(request)?.id, &team_id, &bot_token, email).await?;
        answer(StatusCode::OK, &app, Vec::new())
    }

    async fn add_app_token(&self, request: &WebRequest) -> Result<WebAnswer> {
        let team_id: TeamId = parameter(request, "team_id")?;
        let SlackAppTokenUpdate { app_token } = parse_body(request)?;
        let apps = Apps { desk: self.desk };
        let app = apps.add_app_token(bot(request)?.id, &team_id, &app_token).await?;
        answer(StatusCode::OK, &app, Vec::new())
    }
}

pub fn refuse(failure: &Failure) -> WebAnswer {
    let Some(status) = failure.status() else {
        error!(error = %failure, "request failed");
        return explain(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error".into());
    };

    match failure {
        Failure::Invalid(problem) => explain(status, json!([problem])),
        failure => explain(status, failure.to_string().into()),
    }
}

fn explain(status: StatusCode, detail: Value) -> WebAnswer {
    written(status, json!({ "detail": detail }).to_string(), Vec::new())
}

fn answer(status: StatusCode, body: &impl Serialize, events: Vec<PluginEvent>) -> Result<WebAnswer> {
    Ok(written(status, serde_json::to_string(body)?, events))
}

fn written(status: StatusCode, body: String, events: Vec<PluginEvent>) -> WebAnswer {
    WebAnswer {
        headers: vec![(header::CONTENT_TYPE.to_string(), "application/json".to_owned())],
        body_base64: STANDARD.encode(body),
        ..empty(status, events)
    }
}

fn empty(status: StatusCode, events: Vec<PluginEvent>) -> WebAnswer {
    WebAnswer { status: status.as_u16(), headers: Vec::new(), body_base64: String::new(), events }
}

fn read_body(request: &WebRequest) -> Result<Vec<u8>> {
    let body = STANDARD.decode(&request.body_base64);
    Ok(body.map_err(|_| Refusal::refused("the request's body isn't valid base64"))?)
}

fn parse_body<T: DeserializeOwned>(request: &WebRequest) -> Result<T> {
    let body: Value = serde_json::from_slice(&read_body(request)?)
        .map_err(|error| Failure::Malformed(format!("the body isn't valid JSON: {error}")))?;

    serde_path_to_error::deserialize(body)
        .map_err(|error| Failure::Invalid(Problem::new(&error.path().to_string(), error.inner().to_string())))
}

fn parameter<T: TryFrom<String, Error = String>>(request: &WebRequest, name: &str) -> Result<T> {
    let value = request.parameters.get(name).cloned().unwrap_or_default();
    T::try_from(value.clone()).map_err(|reason| {
        Failure::Malformed(format!("Invalid URL: Cannot parse `{name}` with value `{value}`: {reason}"))
    })
}

fn user(request: &WebRequest) -> Result<&PluginUser> {
    let user = request.user.as_ref().filter(|user| user.admin);
    Ok(user.ok_or_else(|| Refusal::refused("Tanuki sent no admin with the request"))?)
}

fn bot(request: &WebRequest) -> Result<&PluginBot> {
    Ok(request.bot.as_ref().ok_or_else(|| Refusal::refused("Tanuki sent no bot with the request"))?)
}
