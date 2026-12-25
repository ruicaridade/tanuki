use chrono::{DateTime, Utc};
use tanuki::models::TeamTask;
use tanuki::prelude::*;
use tanuki::protocol::{ActivityEntry, TurnActivity};
use tanuki::schema::bot::{BotMessageStatus, BotMessageText, BotSessionId};
use tanuki::schema::control::{TaskStatus, WaitingApproval};
use tanuki::text;

text!(pub AgentTokenName(1..=100, trim));

#[schema]
pub struct AgentTokenCreate {
    pub name: AgentTokenName,
    #[garde(range(min = 1, max = 365))]
    pub days: u16,
    #[serde(default)]
    pub can_approve: bool,
}

#[schema]
pub struct AgentTokenListItem {
    pub id: Uuid,
    pub name: String,
    pub can_approve: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[schema]
pub struct AgentTokenSecret {
    pub id: Uuid,
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

#[schema]
pub struct ReachableBots {
    pub bots: Vec<ReachableBot>,
}

#[schema]
pub struct ReachableBot {
    pub name: String,
    pub display_name: String,
    pub description: String,
}

#[schema]
pub struct AgentMessage {
    #[schemars(description = "The bot's name from list_bots")]
    pub bot: String,
    #[schemars(description = "What to tell the bot, with everything it needs to know")]
    pub text: BotMessageText,
    #[serde(default)]
    #[schemars(description = "The conversation_id of an earlier answer, to continue that conversation")]
    pub conversation_id: Option<BotSessionId>,
}

#[schema]
pub struct ReplyQuery {
    #[schemars(description = "The bot the message went to")]
    pub bot: String,
    #[schemars(description = "The message_id that message_bot returned")]
    pub message_id: Uuid,
    #[serde(default = "wait")]
    #[schemars(description = "Set it to false to get the answer or the progress so far at once")]
    pub wait: bool,
}

const fn wait() -> bool {
    true
}

#[schema]
pub struct StopRequest {
    #[schemars(description = "The bot the message went to")]
    pub bot: String,
    #[schemars(description = "The message_id that message_bot returned")]
    pub message_id: Uuid,
}

#[schema]
pub struct AgentReply {
    pub bot: String,
    pub message_id: Uuid,
    pub conversation_id: String,
    pub status: BotMessageStatus,
    pub text: Option<String>,
    pub reason: Option<String>,
    pub awaiting_approval: bool,
    pub approval_page: Option<String>,
    #[schemars(description = "What decide_approval can answer")]
    pub approvals: Vec<AgentApproval>,
    #[schemars(
        description = "The messages the bot has sent and the tools it has used so far, when read_reply doesn't wait"
    )]
    pub progress: Option<Vec<ActivityEntry>>,
    #[schemars(description = "What the bots on its team are doing, when read_reply doesn't wait")]
    pub team_tasks: Vec<AgentTeamTask>,
}

#[schema]
pub struct AgentTeamTask {
    pub task_id: Uuid,
    pub bot: String,
    pub bot_display_name: String,
    pub description: String,
    #[schemars(description = "What it was asked to do")]
    pub text: String,
    pub status: TaskStatus,
    pub awaiting_approval: bool,
    pub result: Option<String>,
    pub progress: Vec<ActivityEntry>,
}

impl From<TeamTask> for AgentTeamTask {
    fn from(task: TeamTask) -> Self {
        Self {
            task_id: task.id,
            bot: task.bot,
            bot_display_name: task.bot_display_name,
            description: task.bot_description,
            text: task.text,
            status: task.status,
            awaiting_approval: task.awaiting_approval,
            result: task.result,
            progress: TurnActivity::joined(task.activities.into_iter().map(|activity| activity.0)).entries,
        }
    }
}

#[schema]
pub struct AgentApproval {
    pub approval_id: Uuid,
    #[schemars(description = "The bot that asks, which can be one that the bot handed work to")]
    pub bot: String,
    pub bot_display_name: String,
    pub tool: String,
    pub arguments: String,
}

impl AgentApproval {
    pub fn read(waiting: &WaitingApproval) -> Option<Self> {
        let approval = waiting.approval.as_ref()?;
        Some(Self {
            approval_id: approval.id,
            bot: waiting.bot.clone(),
            bot_display_name: waiting.bot_display_name.clone(),
            tool: approval.tool.clone(),
            arguments: approval.arguments.clone(),
        })
    }
}

#[schema]
pub struct AgentDecision {
    #[schemars(description = "The bot the message went to")]
    pub bot: String,
    #[schemars(description = "The message_id that led to the approval")]
    pub message_id: Uuid,
    #[schemars(description = "An approval_id from read_reply")]
    pub approval_id: Uuid,
    #[schemars(description = "What the person decided")]
    pub approved: bool,
}
