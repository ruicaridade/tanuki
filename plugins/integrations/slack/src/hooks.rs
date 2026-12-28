use serde::de::DeserializeOwned;
use tanuki_plugin::Refusal;
use tanuki_plugin::protocol::{HookCall, PluginEvent};

use crate::apps::Apps;
use crate::desk::Desk;
use crate::errors::{Failure, Result, SlackError};
use crate::events::{
    Event, SlackAppDeletionFailed, SlackAppUninstalled, SlackMessageFailed, SlackMessageRequested,
    SlackTypingExpired, SlackWorkspaceRemovalRequested,
};
use crate::messenger::Messenger;
use crate::queries;
use crate::turns::{BotChanged, HookFailed, Turn};

const TYPING_REFRESHES: u32 = 20;

pub struct Hooks<'a> {
    pub desk: &'a Desk,
}

impl Hooks<'_> {
    pub async fn run(&self, call: &HookCall) -> Result<Vec<PluginEvent>> {
        let apps = Apps { desk: self.desk };
        let done = |()| Vec::new();

        match &*call.hook {
            "sync_apps" => apps.sync().await,
            "update_apps" => apps.update_all(read::<BotChanged>(call)?.bot_id).await.map(done),
            "update_icons" => apps.update_icons(read::<BotChanged>(call)?.bot_id).await.map(done),
            "delete_apps" => apps.delete_all(read::<BotChanged>(call)?.bot_id).await,
            "subscribe_defaults" => apps.welcome(&read(call)?).await.map(done),
            "create_app" => apps.create_requested(&read(call)?).await,
            "switch_app" => apps.switch(&read(call)?, call.final_attempt).await.map(done),
            "post_disconnection_notice" => apps.post_disconnection_notice(read(call)?).await,
            "post_preview" => Messenger { desk: self.desk }.post_preview(&read(call)?).await.map(done),
            "remove_workspace" => {
                let SlackWorkspaceRemovalRequested { team_id } = read(call)?;
                apps.remove_workspace(&team_id, call.operation_id).await
            }
            "delete_app" => apps.delete_requested(&read(call)?, call.operation_id).await,
            "report_kept_app" => self.report_kept_app(call).await.map(done),
            "forget_installation" => {
                let app: SlackAppUninstalled = read(call)?;
                queries::update_app_uninstalled(&self.desk.db, &app.app_id).await?;
                self.desk.signals.apps.notify_one();
                Ok(Vec::new())
            }
            "show_typing" => self.show_typing(call).await,
            "keep_typing" => self.keep_typing(read(call)?).await,
            "post_requested" => self.post_requested(read(call)?).await,
            "record_lost_message" => self.record_lost_message(&read(call)?).await,
            hook => Err(Refusal::refused(format!("no hook is named {hook:?}")).into()),
        }
    }

    async fn report_kept_app(&self, call: &HookCall) -> Result {
        let SlackAppDeletionFailed { team_id, app_id, reason, .. } = read(call)?;
        let text = format!(
            "Slack didn't delete the app {app_id} in workspace {team_id}: {reason}. The bot can't read or \
            post there any more, but its app stays in Slack until someone deletes it. A Tanuki admin can \
            see it under Connections."
        );
        let topic = format!("slack-app:{app_id}");
        Ok(self.desk.core.tell_requester(call.event.id, &text, &topic).await?)
    }

    async fn show_typing(&self, call: &HookCall) -> Result<Vec<PluginEvent>> {
        let turn: Turn = read(call)?;
        let event_id = turn.origin_event_id;
        let origin = self.desk.find_origin(event_id).await?;
        let place = origin.ok_or(SlackError::ReplyOrigin { event_id })?.place(turn.bot_id);

        let typing = SlackTypingExpired { place, request_id: call.event.id, refreshes: 0 };
        Messenger { desk: self.desk }.show_typing(typing).await
    }

    async fn keep_typing(&self, typing: SlackTypingExpired) -> Result<Vec<PluginEvent>> {
        if typing.refreshes >= TYPING_REFRESHES || self.desk.has_ended(typing.request_id).await? {
            return Ok(Vec::new());
        }

        let refreshed = SlackTypingExpired { refreshes: typing.refreshes + 1, ..typing };
        Messenger { desk: self.desk }.show_typing(refreshed).await
    }

    async fn post_requested(&self, request: SlackMessageRequested) -> Result<Vec<PluginEvent>> {
        let messenger = Messenger { desk: self.desk };
        let SlackMessageRequested { place, text, initiator_user_id, visible_to } = request;

        let Some(user_id) = visible_to else {
            let posted = messenger.post_message(place, &text, initiator_user_id, None).await?;
            return Ok(vec![posted]);
        };

        if messenger.post_ephemeral(&place, &user_id, &text).await? {
            return Ok(Vec::new());
        }

        Err(SlackError::AppMissing { team_id: place.team_id }.into())
    }

    async fn record_lost_message(&self, failure: &HookFailed) -> Result<Vec<PluginEvent>> {
        let request = self.desk.core.get_event(failure.event_id).await?;

        let Some(request) = request.as_ref().and_then(SlackMessageRequested::read) else {
            return Ok(Vec::new());
        };

        let uncertain = failure.operation_id.is_some();
        Ok(vec![SlackMessageFailed { place: request.place, uncertain }.event()?])
    }
}

fn read<T: DeserializeOwned>(call: &HookCall) -> Result<T> {
    let event = serde_json::from_value(call.event.data.clone().into());
    event.map_err(|error| Failure::Core(Refusal::refused(error)))
}
