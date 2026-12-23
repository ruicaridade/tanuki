use tanuki::Result;
use tanuki::event::{EventSink, On};
use tanuki::events::{
    ApprovalRequested, BotReplyFailed, BotSubscriptionCreated, BotTurnCompleted, BotTurnFailed,
    BotTurnSkipped, HookFailed, OperationBlocked, TurnDelivery, TurnSkipReason,
};
use tanuki::hooks::{Owner, hooks};
use tanuki::scope::Dep;
use tanuki::services::{Access, Bots, Notices};

use crate::engine::HookRegistry;
use crate::services::NoticeService;

const FAILED: &str = "failed";
const NOT_STARTED: &str = "Sorry, I couldn't start on that. Something went wrong on my side.";
const REPLY_REFUSED: &str =
    "Sorry, I couldn't post my reply here. Please ask me again, or ask for a shorter answer if it was long.";
const REPLY_UNCONFIRMED: &str =
    "I sent a reply, but nothing confirmed that it arrived. If you can't see it, please ask me again.";
const CREATOR_REFUSED: &str = "A run didn't start, because the person who set it up can no longer edit me.";
const PAUSED: &str = "I'm paused, so I couldn't finish this.";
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

    #[hook]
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

    #[hook]
    async fn report_lost_reply(&self, lost: On<BotReplyFailed>, notices: Dep<dyn Notices>) -> Result {
        let text = if lost.uncertain { REPLY_UNCONFIRMED } else { REPLY_REFUSED };
        notices.tell_requester(lost.occurrence(), text, FAILED).await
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
    async fn report_paused(
        &self,
        blocked: On<OperationBlocked>,
        events: EventSink,
        notices: Dep<dyn Notices>,
    ) -> Result {
        let turn = match blocked.envelope().causation_id {
            Some(cause) => events.get_as::<BotTurnCompleted>(cause).await?,
            None => None,
        };

        if turn.is_some_and(|turn| turn.silent) {
            return Ok(());
        }

        notices.tell_requester(blocked.occurrence(), PAUSED, FAILED).await
    }

    #[hook]
    async fn ask_for_approval(
        &self,
        asked: On<ApprovalRequested>,
        notices: Dep<dyn Notices>,
        bots: Dep<dyn Bots>,
        access: Dep<dyn Access>,
    ) -> Result {
        let owners = match bots.find(asked.bot_id).await? {
            Some(bot) => access.owner_emails(&bot).await?,
            None => Vec::new(),
        };
        let owners = if owners.is_empty() { ADMINS.to_owned() } else { owners.join(" or ") };
        let text = format!(
            "I need approval to use {} before I can go on. Ask {owners} to approve it in Tanuki.",
            asked.tool
        );
        notices.tell_requester(asked.occurrence(), &text, &format!("approval:{}", asked.approval_id)).await
    }
}

fn describe(hook: &str) -> String {
    let (owner, step) = hook.split_once('.').unwrap_or((hook, ""));
    format!("{} ({})", step.replace('_', " "), owner.replace('_', " "))
}
