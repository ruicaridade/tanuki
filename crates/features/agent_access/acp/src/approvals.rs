use std::collections::HashMap;
use std::sync::Arc;

use tokio::task::JoinSet;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tracing::warn;
use uuid::Uuid;

use crate::client::{PendingApproval, TanukiClient};
use crate::editor::Editor;
use crate::errors::{AdapterError, Result};
use crate::protocol::{
    Dialect, PermissionAnswer, PermissionOption, PermissionOutcome, PermissionQuestion, PermissionRequest,
    PermissionSubject, Text, ToolCall, ToolContent, Update,
};
use crate::turn::RETRY_INTERVAL;

const APPROVE: &str = "approve";
const REFUSE: &str = "refuse";

#[derive(PartialEq, Eq)]
pub enum Verdict {
    Settled,
    Unanswered,
}

pub struct Approvals {
    client: Arc<TanukiClient>,
    editor: Arc<Editor>,
    bot: String,
    message_id: Uuid,
    asked: HashMap<Uuid, CancellationToken>,
    verdicts: JoinSet<Result<Verdict>>,
}

struct Question {
    client: Arc<TanukiClient>,
    editor: Arc<Editor>,
    bot: String,
    message_id: Uuid,
    session: String,
    approval: PendingApproval,
}

impl Approvals {
    pub fn new(client: Arc<TanukiClient>, editor: Arc<Editor>, bot: String, message_id: Uuid) -> Self {
        Self { client, editor, bot, message_id, asked: HashMap::new(), verdicts: JoinSet::new() }
    }

    pub fn withdraw_missing(&self, waiting: &[PendingApproval]) {
        let is_waiting = |id: &Uuid| waiting.iter().any(|approval| approval.approval_id == *id);

        for (_, withdrawn) in self.asked.iter().filter(|(id, _)| !is_waiting(id)) {
            withdrawn.cancel();
        }
    }

    pub fn ask(&mut self, session: &str, approval: PendingApproval) {
        if self.asked.contains_key(&approval.approval_id) {
            return;
        }

        let withdrawn = CancellationToken::new();
        self.asked.insert(approval.approval_id, withdrawn.clone());

        let question = Question {
            client: self.client.clone(),
            editor: self.editor.clone(),
            bot: self.bot.clone(),
            message_id: self.message_id,
            session: session.to_owned(),
            approval,
        };
        self.verdicts.spawn(question.settle(withdrawn));
    }

    pub async fn end(mut self) {
        self.verdicts.shutdown().await;
    }

    pub async fn next_verdict(&mut self) -> Option<Result<Verdict>> {
        match self.verdicts.join_next().await? {
            Ok(verdict) => Some(verdict),
            Err(error) => {
                warn!(%error, "an approval prompt ended early");
                Some(Ok(Verdict::Unanswered))
            }
        }
    }
}

impl Question {
    async fn settle(self, withdrawn: CancellationToken) -> Result<Verdict> {
        let answer = tokio::select! {
            answer = self.ask() => answer?,
            () = withdrawn.cancelled() => {
                self.close(true)?;
                return Ok(Verdict::Settled);
            }
        };
        let Some(approved) = answer else {
            return Ok(Verdict::Unanswered);
        };

        loop {
            let id = self.approval.approval_id;

            match self.client.decide(&self.bot, self.message_id, id, approved).await {
                Ok(_) => break,
                Err(AdapterError::Refused(reason)) => {
                    warn!(%reason, "the approval was already settled");
                    break;
                }
                Err(error) if error.is_temporary() => {
                    warn!(%error, "couldn't pass on the decision, so trying again");
                    sleep(RETRY_INTERVAL).await;
                }
                Err(error) => return Err(error),
            }
        }

        self.close(approved)?;
        Ok(Verdict::Settled)
    }

    async fn ask(&self) -> Result<Option<bool>> {
        let asking = self.approval.bot_display_name.as_deref().unwrap_or(&self.bot);
        let title = format!("{asking}: {}", self.approval.tool);
        let tool_call = ToolCall {
            tool_call_id: self.approval.approval_id.to_string(),
            title: title.clone(),
            status: "pending",
            content: [ToolContent { content: Text { text: self.approval.arguments.clone() } }],
        };
        let question = match self.editor.dialect() {
            Dialect::First => PermissionQuestion::First { tool_call },
            Dialect::Second => {
                PermissionQuestion::Second { title, subject: PermissionSubject::ToolCall { tool_call } }
            }
        };
        let request = PermissionRequest {
            session_id: &self.session,
            question,
            options: [
                PermissionOption { option_id: APPROVE, name: "Approve", kind: "allow_once" },
                PermissionOption { option_id: REFUSE, name: "Refuse", kind: "reject_once" },
            ],
        };

        let answer: PermissionAnswer = self.editor.ask("session/request_permission", request).await?;
        Ok(match answer.outcome {
            PermissionOutcome::Selected { option_id } => Some(option_id == APPROVE),
            PermissionOutcome::Cancelled => None,
        })
    }

    fn close(&self, approved: bool) -> Result<()> {
        let update = Update::ToolProgress {
            tool_call_id: self.approval.approval_id.to_string(),
            title: None,
            kind: None,
            status: if approved { "completed" } else { "failed" },
        };
        self.editor.update(&self.session, update)
    }
}
