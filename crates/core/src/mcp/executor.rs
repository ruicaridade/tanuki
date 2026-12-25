use std::borrow::Cow;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tanuki::error::Failure;
use tanuki::events::{BotToolCalled, ToolOutcome};
use tanuki::hooks::{HookError, HookWaiting};
use tanuki::schema::JsonObject;
use tanuki::schema::mcp::{CallId, McpContent, McpResult};
use tanuki::schema::permission::ToolPermission;
use tanuki::tool::{FurtherCheck, ToolOutput};
use tanuki::turn::{ControlStopped, ToolRequirements};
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

struct Judged<'a> {
    permission: Cow<'a, ToolPermission>,
    verdict: Verdict,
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

            self.report(&self.tool.permission, ToolOutcome::Failed, None).await?;
            return Ok(McpResult::failure("Upstream tool unavailable"));
        }

        self.report(&self.tool.permission, ToolOutcome::Refused, None).await?;
        Ok(McpResult::failure(error.to_string()))
    }

    async fn attempt(&self, arguments: JsonObject) -> Result<McpResult> {
        if let Some(saved) = self.server.journal.replay_recorded(&self.step_name()) {
            return Ok(serde_json::from_str(&saved)?);
        }

        let toolbox = &self.server.toolbox;
        toolbox.require_access(self.tool.permission.level).await?;

        let arguments = self.normalize(arguments)?;
        let Judged { permission, verdict } = self.judge(arguments).await?;

        match (verdict, &self.server.control) {
            (Verdict::Allowed(arguments), _) => self.execute(&permission, arguments, None).await,
            (Verdict::NeedsApproval(arguments, approver), Some(_)) => {
                self.execute(&permission, arguments, Some(approver)).await
            }
            (Verdict::NeedsApproval(_, Approver::Participant), None) => {
                self.refuse(&permission, UNCONFIRMABLE).await
            }
            (Verdict::NeedsApproval(_, Approver::Owner), None) | (Verdict::Denied, _) => {
                self.refuse(&permission, DENIED).await
            }
        }
    }

    async fn judge(&self, arguments: JsonObject) -> Result<Judged<'_>> {
        let verdict = self.judge_offered(arguments).await?;
        let permission = Cow::Borrowed(&self.tool.permission);

        let (Verdict::Allowed(arguments) | Verdict::NeedsApproval(arguments, _)) = &verdict else {
            return Ok(Judged { permission, verdict });
        };

        let (toolbox, db) = (&self.server.toolbox, self.server.journal.db());
        let context = toolbox.context();
        let Some(call) = self.tool.resolve(context, arguments.clone()).await? else {
            return Ok(Judged { permission, verdict });
        };

        let requirements = ToolRequirements::default();
        let resolved = self.tool.used_as(context, &call.permission, &requirements);
        let judged = if toolbox.permits(&resolved) {
            toolbox.require_access(call.permission.level).await?;
            resolved.judge(db, call.arguments).await?
        } else {
            Verdict::Denied
        };

        Ok(Judged { permission: Cow::Owned(call.permission), verdict: judged.joined(verdict) })
    }

    async fn judge_offered(&self, arguments: JsonObject) -> Result<Verdict> {
        let (toolbox, db) = (&self.server.toolbox, self.server.journal.db());
        let context = toolbox.context();
        let mut verdict = self.tool.used_in(context).judge(db, arguments).await?;

        let (Verdict::Allowed(arguments) | Verdict::NeedsApproval(arguments, _)) = &verdict else {
            return Ok(verdict);
        };

        for check in self.tool.further_checks(context, arguments.clone()).await? {
            let FurtherCheck { delivery, refusal } = check;
            let further = ToolUse::of(&delivery, context.origin.as_ref());

            if !toolbox.permits(&further) {
                return Err(RefusedCheck { refusal }.into());
            }

            toolbox.require_access(delivery.permission.level).await?;

            let further = further.judge(db, delivery.arguments.clone()).await?;

            if further == Verdict::Denied {
                return Err(RefusedCheck { refusal }.into());
            }

            verdict = verdict.joined(further);
        }

        Ok(verdict)
    }

    async fn refuse(&self, permission: &ToolPermission, reason: &str) -> Result<McpResult> {
        self.report(permission, ToolOutcome::Refused, None).await?;
        Ok(McpResult::failure(format!("{reason}: {}", permission.name.as_str())))
    }

    fn step_name(&self) -> String {
        format!("tool:{}:{}", self.name, &*self.call_id)
    }

    fn normalize(&self, mut arguments: JsonObject) -> Result<JsonObject> {
        arguments.extend(enforced(&self.tool.permission, &self.tool.requirements));

        match &self.tool.requirements.input {
            Some(input) => (input.normalize)(arguments),
            None => Ok(arguments),
        }
    }

    async fn execute(
        &self,
        permission: &ToolPermission,
        arguments: JsonObject,
        approver: Option<Approver>,
    ) -> Result<McpResult> {
        let journal = &self.server.journal;
        let step = journal.next_step(&self.step_name())?;

        if let Some(saved) = journal.recorded(&step) {
            return Ok(serde_json::from_str(&saved)?);
        }

        if let Some(control) = &self.server.control {
            let participants = &self.server.toolbox.context().participants;
            control.authorize(&step, &permission.name, &arguments, approver, participants).await?;
        }

        let operation_id = if permission.external_write { Some(journal.reserve(&step).await?) } else { None };
        journal.db().commit().await?;

        let invoked = async {
            match self.invoke(arguments, operation_id).await {
                Err(error) if error.is::<HookWaiting>() => Ok(Err(error)),
                answered => answered.map(Ok),
            }
        };
        let result = match journal.db().nested(invoked).await.flatten() {
            Ok(result) => result,
            Err(error) if stops_turn(&error) || error.is::<McpToolError>() => return Err(error),
            Err(error) => McpResult::failure(error.to_string()),
        };
        let outcome = if result.is_error { ToolOutcome::Failed } else { ToolOutcome::Completed };
        self.report(permission, outcome, operation_id).await?;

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

    async fn report(
        &self,
        permission: &ToolPermission,
        outcome: ToolOutcome,
        operation_id: Option<Uuid>,
    ) -> Result {
        let context = self.server.toolbox.context();
        let called = BotToolCalled {
            bot_id: context.bot.id,
            plugin: self.tool.plugin.clone(),
            tool: permission.name.to_string(),
            external_write: permission.external_write,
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
