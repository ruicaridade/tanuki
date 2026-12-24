use tanuki::prelude::*;

use crate::queries::user as users;
use crate::services::task::{RunningTask, TaskBatchDetail, TaskDraft, TaskService};

#[schema]
pub struct TaskBatchCreate {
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
        "Hand out tasks that run at the same time. Name a bot to hand a task to one of the bots listed in \
        your instructions. Without a name, a copy of you does it, which suits a large job that splits up, \
        such as reading many files or researching many companies. No task sees this conversation, so put \
        all context, links and the form of the answer in its text. Copies start fresh and usually can look \
        things up but not change anything, so make those changes yourself once the results are back. \
        After calling this, end your turn. The results of the tasks in one call start your next turn here \
        together, so use a separate call for work that shouldn't wait for the rest. Do small jobs \
        yourself: every task costs as much as a turn.",
        scope = Reply
    )]
    async fn start_tasks(&self, context: &ToolContext, batch: TaskBatchCreate) -> Result<TaskBatchDetail> {
        self.tasks.hand_out(context, &batch.tasks).await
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
        "Stop the tasks you started in this conversation, when someone asks you to. Their results are lost.",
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
