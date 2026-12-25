use tanuki::Result;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::event::{EventSink, On};
use tanuki::events::{
    ApprovalRequested, BotMessageFailed, BotReplyFailed, BotSubscriptionCreated, BotTurnCompleted,
    BotTurnFailed, BotTurnSkipped, HookFailed, OperationBlocked, TurnDelivery, TurnSkipReason,
};
use tanuki::hooks::{Owner, hooks};
use tanuki::scope::Dep;
use tanuki::services::{Access, Bots, Notices};
use uuid::Uuid;

use crate::engine::HookRegistry;
use crate::queries::user as users;
use crate::services::NoticeService;
use crate::services::message::MessageService;

const FAILED: &str = "failed";
const UNANSWERED: &str = "unanswered";
const NOT_STARTED: &str = "Sorry, I couldn't start on that. Something went wrong on my side.";
const REPLY_REFUSED: &str =
    "Sorry, I couldn't post my reply here. Please ask me again, or ask for a shorter answer if it was long.";
const REPLY_UNCONFIRMED: &str =
    "I sent a reply, but nothing confirmed that it arrived. If you can't see it, please ask me again.";
const CREATOR_REFUSED: &str = "A run didn't start, because the person who set it up can no longer edit me.";
const TOO_MANY_WAITING: &str =
    "You have 100 requests waiting already. Please ask again once some of them are done.";
const ANOTHER_CHANNEL: &str = "another channel";
const PAUSED: &str = "I'm paused, so I couldn't finish this.";
const APPROVAL_TIME: &str = "an hour";
const ADMINS: &str = "a Tanuki admin";

pub struct NoticeHooks;

impl Owner for NoticeHooks {
    fn name(&self) -> &str {
        "notices"
    }
}

#[hooks]
impl NoticeHooks {
    #[hook]
    async fn remember_home(
        &self,
        created: On<BotSubscriptionCreated>,
        notices: Dep<NoticeService>,
    ) -> Result {
        notices.remember_home(created.subscription_id, created.occurrence()).await
    }

    #[hook(when = |completed| completed.notice.is_some())]
    async fn report_missing_answer(
        &self,
        completed: On<BotTurnCompleted>,
        notices: Dep<dyn Notices>,
    ) -> Result {
        match &completed.notice {
            Some(notice) => notices.tell_requester(completed.occurrence(), notice, UNANSWERED).await,
            None => Ok(()),
        }
    }

    #[hook(when = |failed| failed.turn.task_id.is_none())]
    async fn report_failed_turn(&self, failed: On<BotTurnFailed>, notices: Dep<dyn Notices>) -> Result {
        let text = format!("Sorry, I couldn't finish that. {}.", failed.reason.trim_end_matches('.'));
        notices.tell_requester(failed.occurrence(), &text, FAILED).await
    }

    #[hook(when = |turn| {
        turn.reason == TurnSkipReason::AccessDenied && turn.turn.delivery == TurnDelivery::None
    })]
    async fn report_refused_automation(
        &self,
        skipped: On<BotTurnSkipped>,
        notices: Dep<dyn Notices>,
    ) -> Result {
        match skipped.subscription_id {
            Some(automation) => {
                notices.tell_home(automation, skipped.occurrence(), CREATOR_REFUSED, FAILED).await
            }
            None => Ok(()),
        }
    }

    #[hook(when = |turn| turn.reason == TurnSkipReason::TooManyWaiting)]
    async fn report_crowded_turn(&self, skipped: On<BotTurnSkipped>, notices: Dep<dyn Notices>) -> Result {
        notices.tell_requester(skipped.occurrence(), TOO_MANY_WAITING, FAILED).await
    }

    #[hook]
    async fn report_lost_reply(&self, lost: On<BotReplyFailed>, notices: Dep<dyn Notices>) -> Result {
        let text = if lost.uncertain { REPLY_UNCONFIRMED } else { REPLY_REFUSED };
        let topic = lost.message_id.map_or_else(|| FAILED.to_owned(), topic_of);
        notices.tell_requester(lost.occurrence(), text, &topic).await
    }

    #[hook]
    async fn report_lost_message(
        &self,
        lost: On<BotMessageFailed>,
        messages: Dep<MessageService>,
        notices: Dep<dyn Notices>,
    ) -> Result {
        let place = messages.find_label(&lost).await?.unwrap_or_else(|| ANOTHER_CHANNEL.to_owned());
        let text = if lost.uncertain {
            format!("I sent a message to {place}, but nothing confirmed that it arrived. Please check there.")
        } else {
            format!("Sorry, I couldn't post my message to {place}.")
        };
        notices.tell_requester(lost.occurrence(), &text, &topic_of(lost.message_id)).await
    }

    #[hook]
    async fn report_failed_hook(
        &self,
        failure: On<HookFailed>,
        events: EventSink,
        hooks: Dep<HookRegistry>,
        notices: Dep<NoticeService>,
    ) -> Result {
        let declared = hooks.resolve(&failure.hook);

        if declared.as_ref().is_some_and(|hook| hook.silent_failure) {
            return Ok(());
        }

        let Some(event) = events.get(failure.event_id).await? else {
            return Ok(());
        };

        if let Some(automation) = declared.and_then(|hook| hook.subscription_id) {
            return notices.tell_subscriber(automation, &event, NOT_STARTED, FAILED).await;
        }

        let step = describe(&failure.hook);
        let text = match failure.operation_id {
            None => format!("Sorry, one step of this failed: {step}."),
            Some(_) => format!(
                "I couldn't confirm one step of this: {step}. Please check whether it happened before asking again."
            ),
        };
        notices.tell_requester(&event, &text, FAILED).await
    }

    #[hook]
    async fn report_paused(&self, blocked: On<OperationBlocked>, notices: Dep<dyn Notices>) -> Result {
        notices.tell_requester(blocked.occurrence(), PAUSED, FAILED).await
    }

    #[hook]
    async fn ask_for_approval(
        &self,
        asked: On<ApprovalRequested>,
        db: Db,
        context: Dep<Context>,
        notices: Dep<NoticeService>,
        bots: Dep<dyn Bots>,
        access: Dep<dyn Access>,
    ) -> Result {
        let Some(bot) = bots.find(asked.bot_id).await? else {
            return Ok(());
        };

        let owners = access.owner_emails(&bot).await?;
        let owners = if owners.is_empty() { ADMINS.to_owned() } else { owners.join(" or ") };
        let mut confirmers = Vec::new();

        for user_id in &asked.confirmers {
            confirmers.extend(users::find_user(&db, *user_id).await?.map(|user| user.email));
        }

        let (needs, does) = if notices.is_errand(asked.occurrence()).await? {
            (format!("{} needs", bot.display_name), format!("{} is", bot.display_name))
        } else {
            ("I need".to_owned(), "I'm".to_owned())
        };

        let tool = &asked.tool;
        let request = if confirmers.is_empty() {
            format!("{needs} approval to use {tool} to go on with this. Ask {owners} to approve it")
        } else {
            let confirmers = confirmers.join(" or ");
            format!(
                "Please check what {does} about to do with {tool} first. {confirmers} can confirm it, \
                and so can {owners},"
            )
        };
        let public = context.settings.public_url.as_ref().map(|url| url.as_str().trim_end_matches('/'));
        let place = match (public, context.registry.approvals_path(&bot.name)) {
            (Some(public), Some(path)) => format!("in Tanuki within {APPROVAL_TIME}: {public}{path}"),
            _ => format!("in Tanuki within {APPROVAL_TIME}, on {}'s page.", bot.display_name),
        };
        let text = format!("{request} {place}");
        notices.tell_requester(asked.occurrence(), &text, &format!("approval:{}", asked.approval_id)).await
    }
}

fn topic_of(message_id: Uuid) -> String {
    format!("message:{message_id}")
}

fn describe(hook: &str) -> String {
    let (owner, step) = hook.split_once('.').unwrap_or((hook, ""));
    format!("{} ({})", step.replace('_', " "), owner.replace('_', " "))
}
