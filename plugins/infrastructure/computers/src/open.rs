use std::sync::Arc;

use tanuki::axum::http::StatusCode;
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::ComputerReadiness;
use tanuki::services::{Computer, ComputerReply, ComputerRequest, WorkspaceError};

use crate::errors::ComputerError;
use crate::fleet::Fleet;
use crate::models::ComputerState;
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
        let sent = fleet.send(&computer, request).await;
        let failure = match &sent {
            Ok(reply) if reply.status == StatusCode::UNAUTHORIZED => WorkspaceError::Unanswered,
            Err(error) => match error.find() {
                Some(ComputerError::AdapterUnreachable) => {
                    let problem = ComputerError::AdapterUnreachable.to_string();
                    computers.report_problem(computer.bot_id, ComputerState::Awake, &problem).await?;
                    scope.db().commit().await?;
                    return Err(WorkspaceError::Asleep.into());
                }
                Some(ComputerError::NotRunning) => WorkspaceError::Asleep,
                Some(ComputerError::Unanswered(_)) => WorkspaceError::Unanswered,
                _ => return sent,
            },
            Ok(_) => return sent,
        };

        let condition = fleet.condition(&computer).await;
        computers.settle(&computer, &condition, None).await?;
        scope.db().commit().await?;
        Err(failure.into())
    }
}

impl OpenComputer {
    fn scope(&self) -> Scope {
        Scope::open(self.context.container.clone(), None)
    }
}
