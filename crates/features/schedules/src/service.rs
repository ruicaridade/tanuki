use chrono::{DateTime, Utc};
use tanuki::clock::utc_now;
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::subscription::{ConditionValue, SubscriptionOrigin};
use tanuki::services::{Access, Author, Subscriptions};

use crate::errors::ScheduleError;
use crate::events::{ScheduleTriggered, TimerReviewRequested, WakeRequested, trigger_key};
use crate::recurrence::is_repeated;
use crate::schema::{ScheduleCreate, ScheduleDetail, ScheduleRunDetail, ScheduleTiming, bot_prefix};

#[derive(Service)]
pub struct ScheduleService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
    subscriptions: Dep<dyn Subscriptions>,
    access: Dep<dyn Access>,
}

pub async fn list_schedules(db: &Db, bot_id: Option<Uuid>) -> Result<Vec<Schedule>> {
    let active =
        subscriptions::list_active_subscriptions(db, ScheduleTriggered::NAME, utc_now(), bot_id).await?;
    let mut schedules = Vec::new();

    for subscription in active {
        let timing = ScheduleTiming::from_filter(&subscription.filter)?;
        let Some(cron) = &timing.cron else {
            continue;
        };
        let prefix = bot_prefix(subscription.bot_id);

        for (index, expression) in cron.expressions().enumerate() {
            let name = match index {
                0 => format!("{prefix}{}", subscription.id),
                _ => format!("{prefix}{index}:{}", subscription.id),
            };
            schedules.push(Schedule::new(name, expression).in_timezone(timing.timezone.name()));
        }
    }

    Ok(schedules)
}

impl ScheduleService {
    pub async fn create(&self, bot: &Bot, draft: ScheduleCreate, author: &Author) -> Result<ScheduleDetail> {
        let timing = draft.timing();
        let reviewed = self.context.registry.handled(TimerReviewRequested::NAME)
            && author.origin == SubscriptionOrigin::Bot;

        if let Some(user_id) = author.user_id.filter(|_| reviewed) {
            let draft_id = Uuid::now_v7();
            let subscription = draft.subscription();

            self.events
                .emit(TimerReviewRequested { bot_id: bot.id, draft_id, user_id, subscription })
                .await?;
            return Ok(ScheduleDetail {
                verification_pending: true,
                subscription_id: draft_id,
                next_run: timing.next_after(utc_now())?,
            });
        }

        let subscription = self.subscriptions.subscribe(bot, draft.subscription(), author).await?;
        Ok(ScheduleDetail {
            verification_pending: false,
            subscription_id: subscription.id,
            next_run: timing.next_after(subscription.created_at)?,
        })
    }

    pub async fn start(&self, bot_id: Uuid, subscription_id: Uuid) -> Result {
        let Some(subscription) = self.find(subscription_id).await? else {
            return Ok(());
        };
        let Some(run_at) = ScheduleTiming::from_filter(&subscription.filter)?.run_at else {
            return self.sync_bot(bot_id).await;
        };

        let at = run_at.to_utc();
        let delay = (at - utc_now()).to_std().unwrap_or_default();
        let wake = WakeRequested { subscription_id, at };
        self.events
            .emit_after(delay, wake.keyed(format!("{}:{subscription_id}", WakeRequested::NAME)))
            .await?;
        Ok(())
    }

    pub async fn wake(&self, subscription_id: Uuid, at: DateTime<Utc>) -> Result {
        let Some(subscription) = self.find(subscription_id).await? else {
            return Ok(());
        };
        let timing = ScheduleTiming::from_filter(&subscription.filter)?;

        if timing.run_at.is_some_and(|run_at| run_at == at) {
            self.trigger(&subscription, timing, at, false).await?;
        }

        Ok(())
    }

    pub async fn sync_bot(&self, bot_id: Uuid) -> Result {
        let schedules = list_schedules(&self.db, Some(bot_id)).await?;
        self.context.scheduler.reconcile(&schedules, Some(&bot_prefix(bot_id))).await
    }

    pub async fn fire(&self, name: &str, at: DateTime<Utc>) -> Result {
        let target = name.rsplit(':').next().and_then(|id| id.parse().ok());
        let subscription = match target {
            Some(id) => self.find(id).await?,
            None => None,
        };
        let Some(subscription) = subscription else {
            return self.context.scheduler.remove(name).await;
        };
        let timing = ScheduleTiming::from_filter(&subscription.filter)?;

        if timing.cron.is_some() && !is_repeated(at.with_timezone(&timing.timezone)) {
            self.trigger(&subscription, timing, at, false).await?;
        }

        Ok(())
    }

    pub async fn run_now(&self, bot: &Bot, subscription_id: Uuid) -> Result<ScheduleRunDetail> {
        let found = self.find(subscription_id).await?.filter(|found| found.bot_id == bot.id);
        let subscription = found.ok_or(ScheduleError::NotFound { id: subscription_id })?;
        let timing = ScheduleTiming::from_filter(&subscription.filter)?;

        self.trigger(&subscription, timing, utc_now(), true).await
    }

    pub async fn can_run(&self, bot: &Bot, subscription_id: Uuid) -> Result<bool> {
        match self.find(subscription_id).await? {
            Some(found) if found.bot_id == bot.id => {
                self.access.allows(bot, found.created_by_user_id, BotAccessLevel::Edit).await
            }
            _ => Ok(false),
        }
    }

    async fn find(&self, subscription_id: Uuid) -> Result<Option<Subscription>> {
        let found = subscriptions::find_subscription(&self.db, subscription_id).await?;
        Ok(found.filter(|subscription| {
            subscription.event_type == ScheduleTriggered::NAME
                && subscription.expires_at.is_none_or(|expires_at| expires_at > utc_now())
        }))
    }

    async fn trigger(
        &self,
        subscription: &Subscription,
        timing: ScheduleTiming,
        at: DateTime<Utc>,
        manual: bool,
    ) -> Result<ScheduleRunDetail> {
        let conditions = &subscription.filter.conditions;
        let run_at = conditions.iter().find(|condition| &*condition.field == "run_at");
        let run_at = run_at.and_then(|condition| match &condition.value {
            Some(ConditionValue::Text(text)) => Some(text.clone()),
            _ => None,
        });

        let triggered = ScheduleTriggered {
            subscription_ids: [subscription.id].into(),
            cron: timing.cron.map(String::from),
            run_at,
            timezone: timing.timezone.name().to_owned(),
            at,
            manual,
            direct: subscription.instruction.is_none(),
        }
        .draft()
        .only_for([subscription.id]);
        let triggered = if manual { triggered } else { triggered.keyed(trigger_key(subscription.id, at)) };

        Ok(ScheduleRunDetail { event_id: self.events.emit(triggered).await?.id })
    }
}
