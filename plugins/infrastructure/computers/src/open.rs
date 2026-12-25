use std::sync::Arc;

use bytes::Bytes;
use tanuki::axum::http::{Method, StatusCode};
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::{AgentLogin, ComputerReadiness, JobStart};
use tanuki::services::{Computer, ComputerReply, ComputerRequest, WorkspaceError};

use crate::errors::ComputerError;
use crate::fleet::Fleet;
use crate::models::LoginAgent;
use crate::queries;
use crate::service::ComputerService;

const CLAUDE_TOKEN: &str = "CLAUDE_CODE_OAUTH_TOKEN";

pub struct OpenComputer {
    pub context: Arc<Context>,
    pub wanted: ComputerUse,
}

#[async_trait]
impl Computer for OpenComputer {
    async fn wake(&self) -> Result<ComputerReadiness> {
        let scope = self.scope();
        let readiness = scope.get::<ComputerService>().await?.wake(&self.wanted).await?;

        scope.db().commit().await?;
        Ok(readiness)
    }

    async fn send(&self, mut request: ComputerRequest) -> Result<ComputerReply> {
        let scope = self.scope();
        let computers = scope.get::<ComputerService>().await?;
        let fleet = scope.get::<Fleet>().await?;
        let computer = computers.touch(&self.wanted).await?;

        if request.method == Method::PUT && request.path.starts_with("jobs/") {
            request.body = self.add_login(&scope, &fleet, request.body).await?;
        }

        scope.db().commit().await?;
        let sent = fleet.line(&computer).await?.send(request).await;
        let failure = match &sent {
            Ok(reply) if reply.status == StatusCode::UNAUTHORIZED => WorkspaceError::Unanswered,
            Err(error) => match error.find() {
                Some(ComputerError::Unreachable(error)) if error.is_connect() => WorkspaceError::Asleep,
                Some(ComputerError::Unreachable(_)) => WorkspaceError::Unanswered,
                _ => return sent,
            },
            Ok(_) => return sent,
        };

        let condition = fleet.condition(&computer).await;
        computers.settle(&computer, &condition).await?;
        scope.db().commit().await?;
        Err(failure.into())
    }
}

impl OpenComputer {
    fn scope(&self) -> Scope {
        Scope::open(self.context.container.clone(), None)
    }

    async fn add_login(&self, scope: &Scope, fleet: &Fleet, body: Bytes) -> Result<Bytes> {
        let mut start: JobStart = serde_json::from_slice(&body)?;
        let Some(login) = start.login.filter(|login| self.wanted.login == Some(*login)) else {
            return Ok(body);
        };
        queries::update_has_agents(scope.db(), self.wanted.bot_id).await?;

        if login == AgentLogin::Claude {
            let login = queries::find_login(scope.db(), self.wanted.bot_id, LoginAgent::Claude).await?;
            let credential = login.and_then(|login| login.credential);
            let credential = credential.map(|credential| fleet.seal.open(&credential)).transpose()?;
            start.environment.extend(credential.map(|credential| (CLAUDE_TOKEN.to_owned(), credential)));
        }

        Ok(serde_json::to_vec(&start)?.into())
    }
}
