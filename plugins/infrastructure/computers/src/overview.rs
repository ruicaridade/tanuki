use std::collections::HashMap;

use tanuki::prelude::*;
use tanuki::protocol::{ComputerIsolation, IsolationLevel, IsolationOffer};
use tanuki::services::{Access, Bots};
use tanuki::tracing::warn;

use crate::fleet::Fleet;
use crate::isolation::{choose, refusal};
use crate::models::{Computer, ComputerState};
use crate::queries;
use crate::schema::{ComputerDetail, ComputerListItem, FleetDetail, RefusedBot};

#[derive(Service)]
pub struct Overview {
    db: Db,
    fleet: Dep<Fleet>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
}

impl Overview {
    pub async fn computer(&self, bot: &Bot, user: &User) -> Result<ComputerDetail> {
        let computer = queries::find_computer(&self.db, bot.id).await?;
        let can_edit = self.access.allows(bot, Some(user.id), BotAccessLevel::Owner).await?;
        self.db.commit().await?;

        let available = self.offers().await;
        let wanted = bot.config.isolation.computer;
        let chosen = choose(available.as_deref().unwrap_or_default(), wanted).cloned();
        let awake = computer.as_ref().filter(|computer| computer.state == ComputerState::Awake);
        let offered = chosen.is_some();
        let isolation = awake.and_then(|computer| computer.isolation.as_deref().cloned()).or(chosen);

        Ok(ComputerDetail {
            state: computer.as_ref().map_or(ComputerState::Asleep, |computer| computer.state),
            changed_at: computer.as_ref().map(|computer| computer.changed_at),
            weak: isolation.as_ref().is_some_and(|isolation| isolation.level == IsolationLevel::Container),
            isolation: isolation.map(|isolation| isolation.name),
            refusal: available
                .as_deref()
                .ok()
                .filter(|_| !offered)
                .map(|available| refusal(available, wanted)),
            disk_full: computer.as_ref().is_some_and(Computer::is_full),
            disk_used: computer.as_ref().and_then(|computer| computer.disk_used),
            disk_size: computer.as_ref().and_then(|computer| computer.disk_size),
            background: computer.as_ref().map_or(0, |computer| computer.background),
            problem: computer.and_then(|computer| computer.problem),
            idle_seconds: self.fleet.settings.idle_seconds,
            browser: self.fleet.settings.browser,
            can_edit,
        })
    }

    pub async fn fleet(&self) -> Result<FleetDetail> {
        let bots: HashMap<_, _> = self.bots.list().await?.into_iter().map(|bot| (bot.id, bot)).collect();
        let computers = queries::list_computers(&self.db).await?;
        let awake = queries::count_up(&self.db).await?;
        let waiting = queries::count_state(&self.db, ComputerState::Waiting).await?;
        self.db.commit().await?;

        let available = self.offers().await;
        let problem = available.as_ref().err().cloned();
        let available = available.unwrap_or_default();
        let mut refused: Vec<_> = bots
            .values()
            .filter(|_| problem.is_none())
            .filter(|bot| choose(&available, bot.config.isolation.computer).is_none())
            .map(refused_bot)
            .collect();
        refused.sort_by(|left, right| left.bot.cmp(&right.bot));
        let mut computers: Vec<_> = computers
            .into_iter()
            .filter_map(|computer| Some(list_item(bots.get(&computer.bot_id)?, computer)))
            .collect();
        computers.sort_by(|left, right| left.bot.cmp(&right.bot));

        Ok(FleetDetail {
            weak: choose(&available, ComputerIsolation::Any)
                .is_some_and(|offer| offer.level == IsolationLevel::Container),
            isolation: available.into_iter().map(|offer| offer.name).collect(),
            problem,
            awake,
            waiting,
            awake_limit: self.fleet.settings.awake_limit.get(),
            computers,
            refused,
        })
    }

    async fn offers(&self) -> std::result::Result<Vec<IsolationOffer>, String> {
        let offer = self.fleet.adapter.offer().await.map_err(|error| {
            warn!(%error, "what runs the computers didn't say what it offers");
            error.to_string()
        })?;
        Ok(offer.isolation)
    }
}

fn refused_bot(bot: &Bot) -> RefusedBot {
    RefusedBot {
        bot: bot.name.clone(),
        display_name: bot.display_name.clone(),
        needs: bot.config.isolation.computer,
    }
}

fn list_item(bot: &Bot, computer: Computer) -> ComputerListItem {
    ComputerListItem {
        bot: bot.name.clone(),
        display_name: bot.display_name.clone(),
        state: computer.state,
        isolation: computer.isolation.map(|isolation| isolation.0.name),
        disk_used: computer.disk_used,
        disk_size: computer.disk_size,
        background: computer.background,
        problem: computer.problem,
    }
}
