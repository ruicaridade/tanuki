use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tanuki::error::Failure;
use tanuki::events::{BotToolCalled, ToolOutcome};
use tanuki::hooks::{HookError, HookWaiting};
use tanuki::schema::JsonObject;
use tanuki::schema::mcp::{CallId, McpContent, McpResult};
use tanuki::tool::{FurtherCheck, ToolOutput};
use tanuki::turn::ControlStopped;
use tanuki::{Error, Result};
use uuid::Uuid;

use crate::mcp::toolbox::ToolAnswer;
use crate::mcp::{BoundTool, McpToolError, TurnToolServer};
use crate::policy::{Approver, ToolUse, Verdict, enforced};

const DENIED: &str = "Arguments denied by tool policy";
const UNCONFIRMABLE: &str =
    "A person has to confirm this tool in a conversation with the bot, so it can't be called here";

#[derive(Debug, thiserror::Error, Failure)]
#[error("{refusal}")]
struct RefusedCheck {
    refusal: String,
}

pub struct ToolRun<'a> {
    pub tool: &'a BoundTool,
    pub name: &'a str,
    pub server: &'a TurnToolServer,
    pub call_id: CallId,
}

impl ToolRun<'_> {
    pub async fn perform(&self, arguments: JsonObject) -> Result<McpResult> {
        let error = match self.attempt(arguments).await {
            Ok(result) => return Ok(result),
            Err(error) => error,
        };

        if stops_turn(&error) {
            return Err(error);
        }

        if error.is::<McpToolError>() {
            if self.tool.permission.external_write {
                return Err(error);
            }

            self.report(ToolOutcome::Failed, None).await?;
            return Ok(McpResult::failure("Upstream tool unavailable"));
        }

        self.report(ToolOutcome::Refused, None).await?;
        Ok(McpResult::failure(error.to_string()))
    }

    async fn attempt(&self, arguments: JsonObject) -> Result<McpResult> {
        let toolbox = &self.server.toolbox;
        toolbox.require_access(self.tool.permission.level).await?;

        let arguments = self.normalize(arguments)?;
        let verdict = self.judge(arguments).await?;

        match (verdict, &self.server.control) {
            (Verdict::Allowed(arguments), _) => self.execute(arguments, None).await,
            (Verdict::NeedsApproval(arguments, approver), Some(_)) => {
                self.execute(arguments, Some(approver)).await
            }
            (Verdict::NeedsApproval(_, Approver::Participant), None) => self.refuse(UNCONFIRMABLE).await,
            (Verdict::NeedsApproval(_, Approver::Owner), None) | (Verdict::Denied, _) => {
                self.refuse(DENIED).await
            }
        }
    }

    async fn judge(&self, arguments: JsonObject) -> Result<Verdict> {
        let (toolbox, db) = (&self.server.toolbox, self.server.journal.db());
        let context = toolbox.context();
        let mut verdict = self.tool.used_in(context).judge(db, arguments).await?;

        let (Verdict::Allowed(arguments) | Verdict::NeedsApproval(arguments, _)) = &verdict else {
            return Ok(verdict);
        };

        for check in self.tool.further_checks(context, arguments.clone()).await? {
            let FurtherCheck { delivery, refusal } = check;

            if !toolbox.permits(&delivery) {
                return Err(RefusedCheck { refusal }.into());
            }

            toolbox.require_access(delivery.permission.level).await?;

            let further =
                ToolUse::of(&delivery, context.origin.as_ref()).judge(db, delivery.arguments.clone()).await?;

            if further == Verdict::Denied {
                return Err(RefusedCheck { refusal }.into());
            }

            verdict = verdict.joined(further);
        }

        Ok(verdict)
    }

    async fn refuse(&self, reason: &str) -> Result<McpResult> {
        self.report(ToolOutcome::Refused, None).await?;
        Ok(McpResult::failure(reason))
    }

    fn normalize(&self, mut arguments: JsonObject) -> Result<JsonObject> {
        arguments.extend(enforced(&self.tool.permission, &self.tool.requirements));

        match &self.tool.requirements.input {
            Some(input) => (input.normalize)(arguments),
            None => Ok(arguments),
        }
    }

    async fn execute(&self, arguments: JsonObject, approver: Option<Approver>) -> Result<McpResult> {
        let journal = &self.server.journal;
        let permission = &self.tool.permission;
        let step = journal.next_step(&format!("tool:{}:{}", self.name, &*self.call_id))?;

        if let Some(saved) = journal.recorded(&step) {
            return Ok(serde_json::from_str(&saved)?);
        }

        if let Some(control) = &self.server.control {
            let participants = &self.server.toolbox.context().participants;
            control.authorize(&step, &permission.name, &arguments, approver, participants).await?;
        }

        let operation_id = if permission.external_write { Some(journal.reserve(&step).await?) } else { None };
        journal.db().commit().await?;

        let result = match journal.db().nested(self.invoke(arguments, operation_id)).await {
            Ok(result) => result,
            Err(error) if stops_turn(&error) || error.is::<McpToolError>() => return Err(error),
            Err(error) => McpResult::failure(error.to_string()),
        };
        let outcome = if result.is_error { ToolOutcome::Failed } else { ToolOutcome::Completed };
        self.report(outcome, operation_id).await?;

        let saved = serde_json::to_string(&result)?;

        if permission.external_write {
            journal.finish(&step, &saved).await?;
        } else {
            journal.save(&step, &saved).await?;
        }

        Ok(result)
    }

    async fn invoke(&self, arguments: JsonObject, operation_id: Option<Uuid>) -> Result<McpResult> {
        let context = self.server.toolbox.context();

        let result = match self.tool.run(context, arguments.clone(), operation_id).await? {
            ToolAnswer::Local(ToolOutput::Text(text)) => return Ok(McpResult::text(text)),
            ToolAnswer::Local(ToolOutput::Image(image)) => {
                let data = BASE64_STANDARD.encode(&image.data);
                let content = vec![McpContent::Image { data, mime_type: image.media_type }];
                return Ok(McpResult { content, ..McpResult::default() });
            }
            ToolAnswer::Upstream(result) => result,
        };

        if let Some(receipt_of) = self.tool.requirements.receipt.as_ref().filter(|_| !result.is_error) {
            let recorded = async { context.events.emit(receipt_of(&arguments, &result)?).await };
            recorded
                .await
                .map_err(|_| McpToolError::Gateway { reason: "Could not record upstream result" })?;
        }

        Ok(result)
    }

    async fn report(&self, outcome: ToolOutcome, operation_id: Option<Uuid>) -> Result {
        let context = self.server.toolbox.context();
        let called = BotToolCalled {
            bot_id: context.bot.id,
            plugin: self.tool.plugin.clone(),
            tool: self.tool.permission.name.to_string(),
            external_write: self.tool.permission.external_write,
            outcome,
            operation_id,
        };
        context.events.emit(called).await?;
        Ok(())
    }
}

fn stops_turn(error: &Error) -> bool {
    error.is::<ControlStopped>() || error.is::<HookWaiting>() || error.is::<HookError>() || error.internal()
}
