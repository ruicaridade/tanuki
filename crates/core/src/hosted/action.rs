use tanuki::plugin::channels;
use tanuki::plugin::integration::find_deliverable;
use tanuki::prelude::*;
use tanuki::protocol::{DeliveryAnswer, DeliveryRequest, PluginConnection, PluginContext};
use tanuki::schema::JsonObject;
use tanuki::schema::workflow::WorkflowInvocation;

use crate::hosted::access::Grant;
use crate::hosted::host::WORK_LIMIT;
use crate::hosted::manifest::ActionManifest;
use crate::hosted::plugin::HostedPlugin;

const PREVIEW: &str = "Preview";
const CHANNEL_PREVIEW: &str = "Validate destination";

struct Delivery<'a> {
    target: &'a str,
    text: String,
    title: &'a str,
    source: Option<&'a Occurrence>,
}

impl HostedPlugin {
    fn action(&self) -> Option<&'static ActionManifest> {
        self.definition.manifest.action.as_ref()
    }

    async fn plan(&self, scope: &Scope, bot: &Bot, delivery: Delivery<'_>) -> Result<Option<Occurrence>> {
        let Some(action) = self.action() else {
            return Ok(None);
        };
        let Some(tool) = self.definition.tool(&action.tool) else {
            return Ok(None);
        };
        let Some(assigned) = find_deliverable(scope.db(), bot, self.label(), &tool.permission).await? else {
            return Ok(None);
        };

        let binding = assigned.version();
        let held = PluginConnection {
            id: assigned.connection_id,
            name: assigned.connection_name,
            credential: JsonObject::new(),
            settings: assigned.connection_settings.0,
            bot_settings: assigned.settings.0,
            bots: Vec::new(),
            others: Vec::new(),
            updated_at: Some(assigned.connection_updated_at),
            assigned_at: Some(assigned.updated_at),
        };
        let grant = Grant { cause: scope.events().cause().map(Occurrence::id), ..Grant::default() };
        let request = DeliveryRequest {
            context: PluginContext {
                bot: self.describe_bot(bot),
                connection: Some(self.describe_connection(scope.db(), held).await?),
                operation_id: None,
                origin: delivery.source.map(|source| self.describe_seen(source)).transpose()?,
                speaker_user_id: None,
                participants: Vec::new(),
                workspace: false,
                core: Some(self.program.core(WORK_LIMIT, grant)?),
            },
            target: delivery.target.to_owned(),
            text: delivery.text,
            title: delivery.title.to_owned(),
        };

        scope.db().release().await?;
        let answer: Option<DeliveryAnswer> = self.program.ask("deliver", &request, WORK_LIMIT).await?;

        Ok(answer.and_then(|answer| answer.arguments).map(|arguments| {
            let (plugin, tool) = (self.label().to_owned(), action.tool.clone());
            DeliveryRequested { binding, plugin, tool, arguments }.into_occurrence()
        }))
    }
}

impl ActionInfo for HostedPlugin {
    fn action_label(&self) -> Option<&'static str> {
        self.action().map(|action| action.label.as_str())
    }

    fn title_label(&self) -> Option<&'static str> {
        self.action()?.title_label.as_deref()
    }

    fn target_hint(&self) -> &'static str {
        let hint = self.action().map(|action| &action.target_hint);
        hint.or_else(|| self.definition.chat().map(|chat| &chat.target_hint)).map_or("", String::as_str)
    }

    fn receipt(&self) -> Option<&'static Kind> {
        let of_chat = || {
            let chat = self.definition.chat().filter(|chat| chat.receipt_text.is_some())?;
            chat.receipt.as_deref()
        };
        let receipt = match self.action() {
            Some(action) => action.receipt.as_deref(),
            None => of_chat(),
        };
        self.definition.kind(receipt?).map(|declared| declared.kind)
    }
}

#[async_trait]
impl WorkflowAction for HostedPlugin {
    async fn accepts_target(&self, scope: &Scope, bot: &Bot, target: &str, title: &str) -> Result<bool> {
        if self.definition.channels().is_some() {
            return Ok(channels::plan(self, scope, bot, target, CHANNEL_PREVIEW, None).await?.is_some());
        }

        let delivery = Delivery { target, text: PREVIEW.to_owned(), title, source: None };
        Ok(self.plan(scope, bot, delivery).await?.is_some())
    }

    async fn plan_action(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        invocation: &WorkflowInvocation,
        source: Option<&Occurrence>,
    ) -> Result<Option<Occurrence>> {
        let text = invocation.text(false)?;

        if self.definition.channels().is_some() {
            return channels::plan(self, scope, bot, target, &text, source).await;
        }

        self.plan(scope, bot, Delivery { target, text, title: &invocation.title, source }).await
    }
}
