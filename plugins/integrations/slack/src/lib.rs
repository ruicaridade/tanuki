mod api;
mod apps;
mod channels;
mod conversations;
mod defaults;
mod errors;
mod events;
mod files;
mod installations;
mod intake;
mod manifest;
mod members;
mod messenger;
mod models;
mod queries;
mod replies;
mod routes;
mod schema;
mod setup;
#[cfg(test)]
mod tests;
mod tools;
mod transfers;
mod wire;
mod workspaces;

use std::sync::LazyLock;

use axum::extract::Request;
use axum::middleware::from_extractor;
use axum::response::IntoResponse;
use include_dir::{Dir, include_dir};
use serde_json::json;
use tanuki::hooks::HookError;
use tanuki::http::{AdminUser, Json, OpenApiRouter, StatusCode, read_body};
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::schema::turn::TurnInput;
use tanuki::services::Notices;

use crate::api::SlackApi;
use crate::apps::Apps;
use crate::channels::{ChannelDirectory, Target};
use crate::conversations::Conversations;
use crate::errors::SlackError;
use crate::intake::{Intake, Signature};
use crate::messenger::Messenger;
use crate::schema::SlackChallengeDetail;
use crate::tools::SlackAppTool;
use crate::transfers::{Transfers, Unsaved};
use crate::wire::Envelope;

pub use crate::events::*;

const NAME: &str = "slack";
const BODY_LIMIT: usize = 512 * 1024;
const POST_REQUESTED: &str = "slack.post_requested";
const TYPING_REFRESHES: u32 = 20;
const LOST_CHANNEL: &str = "the message names no Slack channel";
const NO_WORKSPACE: &str = "you have no workspace to save files in";

static MIGRATIONS: Migrator = sqlx::migrate!();
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin("slack", roles(EventSource, TurnSource, Observer, Channels, ReplyChannel, DashboardRoutes))]
#[derive(Default)]
pub struct Slack;

#[async_trait]
impl Plugin for Slack {
    fn permissions(&self) -> Vec<ToolPermission> {
        [SlackAppTool::permissions(), channels::posting().permissions()].concat()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(SlackApi::connect()?));
        Ok(())
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        let transfers = scope.get::<Transfers>().await?;
        let turn = PluginTurn::default().tool(scope.get::<SlackAppTool>().await?.into_inner());

        let Some(message) = context.origin.as_ref().and_then(Occurrence::on::<SlackMessageReceived>) else {
            return Ok(turn);
        };

        if context.workspace.is_none() {
            let unsaved = files::pending(&message.files)
                .map(|(number, _)| Unsaved { number, reason: NO_WORKSPACE.to_owned() })
                .collect();
            return Ok(PluginTurn { instructions: describe_unsaved(unsaved)?, ..turn });
        }

        let bot = context.bot.clone();

        Ok(turn.on_prepare(move |workspace| {
            let (transfers, bot, message) = (transfers.clone(), bot.clone(), message.clone());
            Box::pin(async move { describe_unsaved(transfers.save(&bot, &message, workspace).await?) })
        }))
    }
}

#[async_trait]
impl EventSource for Slack {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        let intake = scope.get::<Intake>().await?;
        let (head, body) = request.into_parts();
        let body = read_body(body, BODY_LIMIT).await?;
        let body = str::from_utf8(&body).map_err(|_| SlackError::Event)?;

        let accepted = |event: Option<Occurrence>| Ingress {
            response: StatusCode::OK.into_response(),
            events: event.into_iter().collect(),
        };

        Ok(match intake.verify(Signature::read(&head.headers, body)?).await? {
            Envelope::UrlVerification { challenge } => {
                Ingress { response: Json(SlackChallengeDetail { challenge }).into_response(), events: vec![] }
            }
            Envelope::EventCallback(callback) => accepted(intake.read(*callback).await?),
            Envelope::AppRateLimited { .. } => accepted(None),
        })
    }
}

#[async_trait]
impl TurnSource for Slack {
    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>> {
        let message = event.on::<SlackMessageReceived>().ok_or(SlackError::Event)?;
        scope.get::<Conversations>().await?.compose(&message, bot).await.map(Some)
    }

    async fn initiator(&self, scope: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>> {
        let Some(message) = event.on::<SlackMessageReceived>() else {
            return Ok(None);
        };

        scope.get::<Conversations>().await?.find_initiator(&message).await
    }
}

#[async_trait]
impl Observer for Slack {
    async fn refuses(&self, scope: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>> {
        scope.get::<Conversations>().await?.refuses(bot, &draft.filter).await
    }
}

#[async_trait]
impl ReplyChannel for Slack {
    type Origin = SlackMessageReceived;

    fn reply_receipt(&self) -> Option<&'static Kind> {
        Some(SlackMessagePosted::kind())
    }

    async fn replies(&self, scope: &Scope) -> Result<Dep<dyn Replies<SlackMessageReceived>>> {
        scope.get().await
    }
}

impl ActionInfo for Slack {
    fn target_hint(&self) -> &'static str {
        "Paste an app.slack.com/client link or T…/C… with an optional /thread timestamp. \
        A matching source thread in this channel is reused."
    }

    fn receipt(&self) -> Option<&'static Kind> {
        Some(SlackMessagePosted::kind())
    }
}

#[async_trait]
impl Channels for Slack {
    fn posting(&self) -> Posting {
        channels::posting()
    }

    fn conversation_target(&self, event: &Occurrence) -> Option<String> {
        let message = event.on::<SlackMessageReceived>().filter(|message| !message.is_direct())?;
        Some(Target::answering(&message).to_string())
    }

    async fn list_channels(&self, scope: &Scope, bot: &Bot) -> Result<Vec<Channel>> {
        scope.get::<ChannelDirectory>().await?.list(bot).await
    }

    async fn describe_channel(&self, scope: &Scope, bot: &Bot, target: &str) -> Result<Option<Channel>> {
        match Target::read(target, None) {
            Some(target) => scope.get::<ChannelDirectory>().await?.describe(bot, target).await,
            None => Ok(None),
        }
    }

    async fn open_channel(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        source: Option<&Occurrence>,
    ) -> Result<Option<OpenedChannel>> {
        let Some(target) = Target::read(target, source) else {
            return Ok(None);
        };

        scope.get::<ChannelDirectory>().await?.open(bot, &target).await.map(Some)
    }

    async fn post(&self, scope: &Scope, message: &On<BotMessageRequested>, target: &str) -> Result {
        let target = Target::read(target, None).ok_or(SlackError::Target { reason: LOST_CHANNEL })?;
        let place = target.place(message.bot_id);
        scope.get::<Messenger>().await?.post_bot_message(place, message, None).await
    }
}

impl DashboardRoutes for Slack {
    fn dashboard_routes(&self) -> OpenApiRouter {
        OpenApiRouter::new().nest("/slack", routes::management().route_layer(from_extractor::<AdminUser>()))
    }
}

#[hooks]
impl Slack {
    #[hook]
    async fn sync_apps(&self, _: On<TanukiStarted>, apps: Dep<Apps>) -> Result {
        apps.sync().await
    }

    #[hook]
    async fn update_apps(&self, bot: On<BotUpdated>, apps: Dep<Apps>) -> Result {
        apps.update_all(bot.bot_id).await
    }

    #[hook]
    async fn update_icons(&self, bot: On<BotAvatarChanged>, apps: Dep<Apps>) -> Result {
        apps.update_icons(bot.bot_id, &bot.avatar).await
    }

    #[hook]
    async fn delete_apps(&self, bot: On<BotDeleted>, apps: Dep<Apps>) -> Result {
        apps.delete_all(bot.bot_id).await
    }

    #[hook]
    async fn subscribe_defaults(&self, app: On<SlackAppInstalled>, apps: Dep<Apps>) -> Result {
        apps.welcome(&app).await
    }

    #[hook(external_write, partition = |request| app_partition(request.slack_app_id))]
    async fn create_app(&self, request: On<SlackAppRequested>, apps: Dep<Apps>) -> Result {
        apps.create_requested(&request).await
    }

    #[hook(external_write)]
    async fn post_preview(
        &self,
        preview: On<SlackAvatarPreviewRequested>,
        messenger: Dep<Messenger>,
    ) -> Result {
        messenger.post_preview(&preview).await
    }

    #[hook]
    async fn remove_workspace(&self, request: On<SlackWorkspaceRemovalRequested>, apps: Dep<Apps>) -> Result {
        apps.remove_workspace(&request.team_id).await
    }

    #[hook(partition = |request| app_partition(request.slack_app_id))]
    async fn delete_app(&self, request: On<SlackAppDeletionRequested>, apps: Dep<Apps>) -> Result {
        apps.delete_requested(&request).await
    }

    #[hook]
    async fn report_kept_app(&self, kept: On<SlackAppDeletionFailed>, notices: Dep<dyn Notices>) -> Result {
        let SlackAppDeletionFailed { team_id, app_id, reason, .. } = &*kept;
        let text = format!(
            "Slack didn't delete the app {app_id} in workspace {team_id}: {reason}. The bot can't read or \
            post there any more, but its app stays in Slack until someone deletes it. A Tanuki admin can \
            see it under Connections."
        );
        notices.tell_requester(kept.occurrence(), &text, &format!("slack-app:{app_id}")).await
    }

    #[hook]
    async fn forget_installation(&self, app: On<SlackAppUninstalled>, db: Db) -> Result {
        queries::update_app_uninstalled(&db, &app.app_id).await
    }

    #[hook(when = |request| request.turn.answered_by(NAME), silent_failure)]
    async fn show_typing(
        &self,
        request: On<BotTurnRequested>,
        events: EventSink,
        messenger: Dep<Messenger>,
    ) -> Result {
        let origin_id = request.turn.origin_event_id;
        let origin = events.get_as::<SlackMessageReceived>(origin_id).await?;
        let place = origin.ok_or(HookError::ReplyOrigin(origin_id))?.place(request.bot_id());

        messenger.show_typing(SlackTypingExpired { place, request_id: request.id(), refreshes: 0 }).await
    }

    #[hook(silent_failure)]
    async fn keep_typing(
        &self,
        typing: On<SlackTypingExpired>,
        events: EventSink,
        messenger: Dep<Messenger>,
    ) -> Result {
        let ended = events.exists_caused(typing.request_id, &TURN_OUTCOMES).await?;

        if ended || typing.refreshes >= TYPING_REFRESHES {
            return Ok(());
        }

        let refreshed =
            SlackTypingExpired { refreshes: typing.refreshes + 1, ..typing.body().as_ref().clone() };
        messenger.show_typing(refreshed).await
    }

    #[hook(external_write)]
    async fn post_requested(&self, request: On<SlackMessageRequested>, messenger: Dep<Messenger>) -> Result {
        let (place, text) = (&request.place, &request.text);

        let Some(user_id) = &request.visible_to else {
            return messenger.post_message(place.clone(), text, request.initiator_user_id, None).await;
        };

        if messenger.post_ephemeral(place, user_id, text).await? {
            return Ok(());
        }

        Err(SlackError::AppMissing { team_id: place.team_id.clone() }.into())
    }

    #[hook(when = |failure| failure.hook == POST_REQUESTED)]
    async fn record_lost_message(&self, failure: On<HookFailed>, events: EventSink) -> Result {
        let Some(request) = events.get_as::<SlackMessageRequested>(failure.event_id).await? else {
            return Ok(());
        };

        let place = request.place.clone();
        events.emit(SlackMessageFailed { place, uncertain: failure.operation_id.is_some() }).await?;
        Ok(())
    }
}

fn app_partition(slack_app_id: Uuid) -> String {
    format!("slack-app:{slack_app_id}")
}

fn describe_unsaved(unsaved: Vec<Unsaved>) -> Result<Option<String>> {
    if unsaved.is_empty() {
        return Ok(None);
    }

    PROMPTS.render("attachments.md.j2", json!({ "unsaved": unsaved })).map(Some)
}
