use tanuki::prelude::*;

use crate::services::task::{AskedQuestion, QuestionText, TaskService};

#[schema]
pub struct TeammateQuestion {
    #[schemars(description = "The handle of the member you ask")]
    pub bot: String,
    #[schemars(description = "The question, with everything the member needs to know to answer it")]
    pub question: QuestionText,
}

#[derive(Service)]
pub struct TeammateTool {
    tasks: Dep<TaskService>,
}

#[tools(external_write = false)]
impl TeammateTool {
    #[tool(
        "Ask another member of your team one question while you work on a task for the team. Use it when that \
        bot knows or can find out something that you can't. It doesn't see your task, so put all context and \
        links in the question. After calling this, end your turn: your task stays open, and the answer starts \
        your next turn here. Look up what you can yourself first, because a question costs as much as a turn.",
        scope = Task
    )]
    async fn ask_teammate(&self, context: &ToolContext, asked: TeammateQuestion) -> Result<AskedQuestion> {
        self.tasks.ask(context, &asked.bot, &asked.question).await
    }
}
