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

#[cfg(test)]
mod tests {
    use tanuki::services::Identities;
    use tanuki_testing::rehearsal::{ADMIN, Rehearsal, echo};
    use tanuki_testing::rooms::RoomClosed;
    use tanuki_testing::{emit, request_turn, scope};

    use super::*;
    use crate::Activity;

    #[tokio::test]
    async fn only_editors_see_turns_of_a_conversation_that_turned_private() {
        let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(Activity)).await;
        let bot = rehearsal.add_bot("scout").await;
        let opened = scope(&rehearsal.running);
        let identities = opened.get::<dyn Identities>().await.unwrap();
        let owner = identities.ensure_user(ADMIN).await.unwrap();
        let reader = identities.ensure_user("reader@example.org").await.unwrap();
        let access = opened.get::<dyn Access>().await.unwrap();
        access.grant(&bot, &reader.email, BotAccessLevel::Use, Some(owner.id)).await.unwrap();
        opened.db().commit().await.unwrap();

        request_turn(&rehearsal.running, &bot, "lobby", false).await;
        request_turn(&rehearsal.running, &bot, "hall", false).await;
        rehearsal.settle().await;

        let activity = opened.get::<ActivityService>().await.unwrap();
        let shown = async |user: &User| {
            let filter = TurnFilter { bot_id: None, before: None, days: None };
            let turns = activity.turns(user, &filter).await.unwrap();
            let usage = activity.usage(user, &UsageFilter { bot_id: None, days: 7 }).await.unwrap();
            opened.db().commit().await.unwrap();
            (turns.iter().map(|turn| turn.private).collect::<Vec<_>>(), usage.total.turns)
        };
        assert_eq!(shown(&reader).await, (vec![false, false], 2));

        emit(&rehearsal.running, RoomClosed { room: "lobby".to_owned() }).await;
        rehearsal.settle().await;
        request_turn(&rehearsal.running, &bot, "lobby", false).await;
        rehearsal.settle().await;

        assert_eq!(shown(&reader).await, (vec![false], 1));
        assert_eq!(shown(&owner).await, (vec![true, false, true], 3));

        rehearsal.stop().await;
    }
}
