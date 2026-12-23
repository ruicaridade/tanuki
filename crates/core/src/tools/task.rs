use tanuki::prelude::*;

use crate::queries::user as users;
use crate::services::task::{TaskBatchDetail, TaskService, TaskText};

#[schema]
pub struct TaskBatchCreate {
    #[garde(length(min = 1, max = 200))]
    #[schemars(description = "One text per task, with everything it needs to know")]
    pub tasks: Vec<TaskText>,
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
        "Split a large job into tasks that copies of you work on at the same time, such as reading many \
        files or researching many companies. Each task starts fresh: it doesn't see this conversation, so \
        put all context, links and the form of the answer in its text. Tasks usually can look things up \
        but not change anything, so make changes yourself once the results are back. After calling this, \
        end your turn. The results start your next turn here. Do small jobs yourself: every task costs \
        as much as a turn.",
        scope = Reply
    )]
    async fn start_tasks(&self, context: &ToolContext, batch: TaskBatchCreate) -> Result<TaskBatchDetail> {
        self.tasks.hand_out(context, &batch.tasks).await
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
