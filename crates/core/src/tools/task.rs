use tanuki::prelude::*;

use crate::queries::user as users;
use crate::services::task::{RunningTask, TaskBatchDetail, TaskDraft, TaskService};

#[schema]
pub struct TaskBatchCreate {
    #[serde(default)]
    #[schemars(
        description = "The team whose members do or check the tasks. Leave it out when you only give tasks to yourself"
    )]
    pub team: Option<String>,
    #[garde(length(min = 1, max = 200), dive)]
    pub tasks: Vec<TaskDraft>,
}

#[schema]
pub struct RunningTasks {
    pub tasks: Vec<RunningTask>,
}

#[schema]
pub struct StoppedTasks {
    pub stopped: bool,
}

#[derive(Service)]
pub struct TaskTool {
    tasks: Dep<TaskService>,
}

#[tools(external_write = false)]
impl TaskTool {
    #[tool(
        "Hand out tasks that run at the same time. Name a team you lead, and in each task the \
        member that does it. Without a bot, the task is your own: you do it on the same computer, in a separate \
        conversation. That suits a large job that splits up, such as reading many files or researching many companies. No task sees this conversation, so put \
        all context, links and the form of the answer in its text. Your own tasks usually can look \
        things up but not change anything, so make those changes yourself once the results are back. \
        After calling this, end your turn. The results of the tasks in one call start your next turn here \
        together, so use a separate call for work that shouldn't wait for the rest. Do small jobs \
        yourself: every task costs as much as a turn. \
        Every task needs a check. Say what a good result looks like, and once the task is done you, in \
        another separate conversation, or a member of the team you name, compare the result with that. \
        A result and its check reach you together, and you decide what to do about it. Skip the check only when a mistake would be cheap and \
        easy to notice, such as finding a file. Never skip it because a task looks simple: check whatever \
        changes something, whatever someone will rely on and whatever would be hard to spot when wrong. A \
        check sees only the task, what you expect and the result, so ask for a link, a pull request or \
        quotes that it can follow up. Bots can't open files on each other's computers.",
        scope = Reply,
        previous_name = "start_tasks"
    )]
    async fn delegate_tasks(&self, context: &ToolContext, batch: TaskBatchCreate) -> Result<TaskBatchDetail> {
        self.tasks.hand_out(context, batch.team.as_deref(), &batch.tasks).await
    }

    #[tool(
        "See which tasks you handed out in this conversation are still queued or running, and which of \
        their group have ended.",
        scope = Reply
    )]
    async fn list_tasks(&self, context: &ToolContext) -> Result<RunningTasks> {
        let request = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let tasks = match request {
            Some(request) => self.tasks.list_running(&context.bot, &request.turn.conversation_key).await?,
            None => Vec::new(),
        };
        Ok(RunningTasks { tasks })
    }

    #[tool(
        "Stop the tasks you handed out in this conversation, when someone asks you to. Their results are lost.",
        scope = Reply
    )]
    async fn stop_tasks(&self, context: &ToolContext) -> Result<StoppedTasks> {
        let request = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let Some(request) = request else {
            return Ok(StoppedTasks { stopped: false });
        };

        let user = match context.initiator_user_id {
            Some(user_id) => users::find_user(context.events.db(), user_id).await?,
            None => None,
        };
        let conversation_key = &request.turn.conversation_key;
        let stopped = self.tasks.stop(&context.bot, user.as_ref(), conversation_key).await?;
        Ok(StoppedTasks { stopped })
    }
}
