use chrono::TimeDelta;
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::services::{Access, Bots};

use crate::models::TurnScope;
use crate::queries;
use crate::schema::{EventFilter, EventListItem, TurnFilter, TurnListItem, UsageDetail, UsageFilter};

const PAGE_SIZE: i64 = 40;

#[derive(Service)]
pub struct ActivityService {
    db: Db,
    context: Dep<Context>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
}

impl ActivityService {
    pub async fn usage(&self, user: &User, filter: &UsageFilter) -> Result<UsageDetail> {
        let scope = self.turn_scope(user, filter.bot_id, Some(filter.days)).await?;
        let mut rows = queries::list_usage(&self.db, &scope).await?;
        let total = rows.remove(0);
        Ok(UsageDetail { total, bots: rows })
    }

    pub async fn turns(&self, user: &User, filter: &TurnFilter) -> Result<Vec<TurnListItem>> {
        let scope = self.turn_scope(user, filter.bot_id, filter.days).await?;
        let outcomes = [BotTurnCompleted::NAME, BotTurnSkipped::NAME, BotTurnFailed::NAME].map(str::to_owned);
        queries::list_turns(&self.db, &scope, &outcomes, filter.before, PAGE_SIZE).await
    }

    pub async fn events(&self, user: &User, filter: &EventFilter) -> Result<Vec<EventListItem>> {
        let visible = self.visible(user, filter.bot_id).await?;
        let bot_ids: Vec<_> = visible.into_iter().map(|(bot_id, _)| bot_id).collect();
        let kinds = self.context.registry.kinds().filter(|kind| kind.activity);
        let event_types: Vec<_> = kinds.map(|kind| kind.name.to_owned()).collect();
        queries::list_events(&self.db, &bot_ids, &event_types, filter.before, PAGE_SIZE).await
    }

    async fn turn_scope(&self, user: &User, bot_id: Option<Uuid>, days: Option<i64>) -> Result<TurnScope> {
        let visible = self.visible(user, bot_id).await?;
        let editable = visible.iter().filter(|(_, level)| *level != BotAccessLevel::Use);

        Ok(TurnScope {
            editable: editable.map(|(bot_id, _)| bot_id.clone()).collect(),
            bot_ids: visible.into_iter().map(|(bot_id, _)| bot_id).collect(),
            automation_sources: self.automation_sources(),
            since: days.map(|days| utc_now() - TimeDelta::days(days)),
        })
    }

    async fn visible(&self, user: &User, bot_id: Option<Uuid>) -> Result<Vec<(String, BotAccessLevel)>> {
        let bots = self.bots.list().await?;
        let levels = self.access.levels(&bots, Some(user.id)).await?;
        let asked = levels.into_iter().filter(|(visible, _)| bot_id.is_none_or(|bot_id| bot_id == *visible));
        Ok(asked.map(|(bot_id, level)| (bot_id.to_string(), level)).collect())
    }

    fn automation_sources(&self) -> Vec<String> {
        let plugins = self.context.registry.plugins().iter();
        let shown = plugins
            .filter(|plugin| plugin.turn_source().is_some_and(TurnSource::show_instructions_to_editors));
        shown
            .flat_map(|plugin| [plugin.name()].into_iter().chain(plugin.previous_names().iter().copied()))
            .map(str::to_owned)
            .collect()
    }
}
