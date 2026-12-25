use std::sync::Arc;

use tanuki::axum::http::StatusCode;
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::ComputerReadiness;
use tanuki::services::{Computer, ComputerReply, ComputerRequest, WorkspaceError};

use crate::errors::ComputerError;
use crate::fleet::Fleet;
use crate::service::ComputerService;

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

    async fn send(&self, request: ComputerRequest) -> Result<ComputerReply> {
        let scope = self.scope();
        let computers = scope.get::<ComputerService>().await?;
        let fleet = scope.get::<Fleet>().await?;
        let computer = computers.touch(&self.wanted).await?;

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
}
