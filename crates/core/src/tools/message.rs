use tanuki::prelude::*;
use tanuki::schema::channel::ChannelListItem;
use tanuki::tool::FurtherCheck;

use crate::services::message::{MessageCreate, MessageService, SentMessage};

#[derive(Service)]
pub struct MessageTool {
    messages: Dep<MessageService>,
}

#[tools(external_write = false)]
impl MessageTool {
    #[tool(
        "Send a message that people will see. It goes to the conversation you're answering, unless you set a \
        channel. Call it as often as you have something to say. Messages arrive in the order you send them. \
        To attach files, give their paths in your workspace. Set end_turn on your last message. The result says where the message went, and an \
        error means nothing was sent.",
        checks = check_message
    )]
    async fn send_message(&self, context: &ToolContext, draft: MessageCreate) -> Result<SentMessage> {
        self.messages.send(context, draft).await
    }

    #[tool(
        "List the channels you can send a message to, with the address to give send_message and what each one \
        takes. You don't need it to answer the conversation you're in.",
        read_only
    )]
    async fn list_channels(&self, context: &ToolContext) -> Result<Vec<ChannelListItem>> {
        self.messages.list_channels(context).await
    }
}

impl MessageTool {
    async fn check_message(&self, context: &ToolContext, draft: MessageCreate) -> Result<Vec<FurtherCheck>> {
        self.messages.check(context, &draft).await
    }
}
