use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use uuid::Uuid;

use crate::error::Result;
use crate::event::{Kind, On};
use crate::events::{
    BotNoticeFailed, BotNoticePosted, BotNoticeRequested, BotReplyFailed, BotReplyPosted, BotTurnCompleted,
    BotTurnSkipped, HookFailed, Turn, TurnDelivery, TurnEvent, TurnSkipReason,
};
use crate::hooks::{Hook, HookError};
use crate::plugin::Plugin;
use crate::scope::{Dep, Scope};

const MINUTE: u64 = 60;
const REPORT_DELAY: Duration = Duration::from_secs(MINUTE);
const NOTICE_DELAYS: [Duration; 4] = [
    Duration::from_secs(10 * MINUTE),
    Duration::from_secs(60 * MINUTE),
    Duration::from_secs(6 * 60 * MINUTE),
    Duration::from_secs(24 * 60 * MINUTE),
];

#[async_trait]
pub trait Replies<Origin: ?Sized + Send + Sync>: Send + Sync {
    async fn post_reply(&self, turn: &On<BotTurnCompleted>, origin: &On<Origin>) -> Result;

    async fn post_notice(&self, notice: &On<BotNoticeRequested>, origin: &On<Origin>) -> Result;

    async fn mark_hop_limit(&self, turn: &On<BotTurnSkipped>, origin: &On<Origin>) -> Result;

    async fn refuse_access(&self, turn: &On<BotTurnSkipped>, origin: &On<Origin>) -> Result<bool>;
}

#[async_trait]
pub trait ReplyChannel: Plugin {
    type Origin: ?Sized + Send + Sync + 'static;

    fn reply_receipt(&self) -> Option<&'static Kind> {
        None
    }

    async fn replies(&self, scope: &Scope) -> Result<Dep<dyn Replies<Self::Origin>>>;
}

pub trait AnswersPeople: Send + Sync {
    fn receipt(&self) -> Option<&'static Kind>;

    fn answers(&self, kind: &Kind) -> bool;
}

impl<T: ReplyChannel> AnswersPeople for T {
    fn receipt(&self) -> Option<&'static Kind> {
        self.reply_receipt()
    }

    fn answers(&self, kind: &Kind) -> bool {
        kind.is::<T::Origin>()
    }
}

struct Channel<T>(Arc<T>);

impl<T> Clone for Channel<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

pub fn hooks<T: ReplyChannel>(owner: Arc<T>) -> Vec<Hook> {
    let name = owner.name().to_owned();
    let channel = Channel(owner);
    let answered = |channel: &Channel<T>| {
        let channel = channel.clone();
        move |turn: &Turn| channel.answers(turn)
    };

    let completed = answered(&channel);
    let refused = answered(&channel);
    let limited = answered(&channel);
    let (replying, noticing, refusing, limiting, losing, repeating) = (
        channel.clone(),
        channel.clone(),
        channel.clone(),
        channel.clone(),
        channel.clone(),
        channel.clone(),
    );
    let host = name.clone();
    let reply_hook = format!("{name}.post_reply");
    let notice_hook = format!("{name}.post_notice");

    vec![
        Hook::on::<BotTurnCompleted>(&name, "post_reply")
            .when(move |event| completed(&event.turn))
            .external_write()
            .silent_failure()
            .run(move |event, scope| {
                let channel = replying.clone();
                async move { channel.post_reply(event, scope).await }
            }),
        Hook::on::<BotNoticeRequested>(&name, "post_notice")
            .when(move |event| event.conversation.plugin == host)
            .silent_failure()
            .run(move |event, scope| {
                let channel = noticing.clone();
                async move { channel.post_notice(event, scope).await }
            }),
        Hook::on::<BotTurnSkipped>(&name, "refuse_access")
            .when(move |event| event.reason == TurnSkipReason::AccessDenied && refused(&event.turn))
            .external_write()
            .run(move |event, scope| {
                let channel = refusing.clone();
                async move { channel.refuse_access(event, scope).await }
            }),
        Hook::on::<BotTurnSkipped>(&name, "mark_hop_limit")
            .when(move |event| event.reason == TurnSkipReason::HopLimit && limited(&event.turn))
            .silent_failure()
            .run(move |event, scope| {
                let channel = limiting.clone();
                async move { channel.mark_hop_limit(event, scope).await }
            }),
        Hook::on::<HookFailed>(&name, "record_lost_reply")
            .when(move |event| event.hook == reply_hook)
            .run(move |event, scope| {
                let channel = losing.clone();
                async move { channel.record_lost_reply(event, scope).await }
            }),
        Hook::on::<HookFailed>(&name, "repeat_notice")
            .when(move |event| event.hook == notice_hook)
            .run(move |event, scope| {
                let channel = repeating.clone();
                async move { channel.repeat_notice(event, scope).await }
            }),
    ]
}

impl<T: ReplyChannel> Channel<T> {
    fn answers(&self, turn: &Turn) -> bool {
        turn.origin_plugin.as_deref() == Some(self.0.name()) && turn.delivery == TurnDelivery::Origin
    }

    async fn origin(&self, event_id: Uuid, scope: &Scope) -> Result<On<T::Origin>> {
        let found = scope.events().get_as::<T::Origin>(event_id).await?;
        found.ok_or_else(|| HookError::ReplyOrigin(event_id).into())
    }

    async fn post_reply(&self, event: On<BotTurnCompleted>, scope: Scope) -> Result {
        let origin = self.origin(event.turn.origin_event_id, &scope).await?;
        self.0.replies(&scope).await?.post_reply(&event, &origin).await?;

        if !event.silent {
            let posted = BotReplyPosted {
                bot_id: event.turn.bot_id,
                plugin: self.0.name().to_owned(),
            };
            scope.events().emit(posted).await?;
        }

        Ok(())
    }

    async fn post_notice(&self, event: On<BotNoticeRequested>, scope: Scope) -> Result {
        let told = &event.conversation;
        let origin = scope
            .events()
            .log()
            .parse(&told.event_type, told.payload.clone())?;
        let origin = origin
            .on::<T::Origin>()
            .ok_or_else(|| HookError::ReplyOrigin(origin.id()))?;

        self.0.replies(&scope).await?.post_notice(&event, &origin).await?;
        self.posted(event.bot_id, &scope).await
    }

    async fn refuse_access(&self, event: On<BotTurnSkipped>, scope: Scope) -> Result {
        let origin = self.origin(event.turn.origin_event_id, &scope).await?;

        if self
            .0
            .replies(&scope)
            .await?
            .refuse_access(&event, &origin)
            .await?
        {
            self.posted(event.turn.bot_id, &scope).await?;
        }

        Ok(())
    }

    async fn mark_hop_limit(&self, event: On<BotTurnSkipped>, scope: Scope) -> Result {
        let origin = self.origin(event.turn.origin_event_id, &scope).await?;
        self.0
            .replies(&scope)
            .await?
            .mark_hop_limit(&event, &origin)
            .await
    }

    async fn record_lost_reply(&self, event: On<HookFailed>, scope: Scope) -> Result {
        let Some(lost) = scope.events().get(event.event_id).await? else {
            return Ok(());
        };
        let Some(turn) = lost.on::<dyn TurnEvent>() else {
            return Ok(());
        };

        if lost
            .on::<BotTurnCompleted>()
            .is_some_and(|completed| completed.silent)
        {
            return Ok(());
        }

        let failed = BotReplyFailed {
            turn: turn.turn().clone(),
            uncertain: event.operation_id.is_some(),
        };
        scope.events().emit_after(REPORT_DELAY, failed).await?;
        Ok(())
    }

    async fn repeat_notice(&self, event: On<HookFailed>, scope: Scope) -> Result {
        let Some(notice) = scope
            .events()
            .get_as::<BotNoticeRequested>(event.event_id)
            .await?
        else {
            return Ok(());
        };

        let Some(delay) = NOTICE_DELAYS.get(notice.repeats) else {
            let failed = BotNoticeFailed {
                bot_id: notice.bot_id,
                text: notice.text.clone(),
            };
            scope.events().emit(failed).await?;
            return Ok(());
        };

        let repeated = BotNoticeRequested {
            repeats: notice.repeats + 1,
            ..notice.body().as_ref().clone()
        };
        scope.events().emit_after(*delay, repeated).await?;
        Ok(())
    }

    async fn posted(&self, bot_id: Uuid, scope: &Scope) -> Result {
        let posted = BotNoticePosted {
            bot_id,
            plugin: self.0.name().to_owned(),
        };
        scope.events().emit(posted).await?;
        Ok(())
    }
}
