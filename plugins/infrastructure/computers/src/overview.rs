use std::collections::HashMap;

use tanuki::prelude::*;
use tanuki::protocol::ComputerIsolation;
use tanuki::services::{Access, Bots};
use tanuki::tracing::warn;

use crate::fleet::Fleet;
use crate::isolation::{Choice, IsolationLevel, choose, refusal};
use crate::models::{Computer, ComputerState, Login, LoginAgent};
use crate::queries;
use crate::schema::{ComputerDetail, ComputerListItem, FleetDetail, LoginDetail, RefusedBot};

const SHOWN_OUTPUT: usize = 2_000;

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
        let logins = queries::list_logins(&self.db, bot.id).await?;
        let can_edit = self.access.allows(bot, Some(user.id), BotAccessLevel::Owner).await?;
        self.db.commit().await?;

        let available = self.choices().await;
        let wanted = bot.config.isolation.computer;
        let chosen = choose(available.as_deref().unwrap_or_default(), wanted).map(|choice| choice.level);
        let awake = computer.as_ref().filter(|computer| computer.state == ComputerState::Awake);
        let level = awake.and_then(|computer| computer.level).or(chosen);

        let mut shown = Vec::new();
        for login in logins {
            let instructions = match awake {
                Some(computer) if can_edit => self.instructions(computer, &login).await,
                _ => None,
            };
            shown.push(LoginDetail {
                agent: login.agent,
                signed_in: login.job_id.is_none(),
                instructions,
                changed_at: login.changed_at,
            });
        }

        Ok(ComputerDetail {
            state: computer.as_ref().map_or(ComputerState::Asleep, |computer| computer.state),
            changed_at: computer.as_ref().map(|computer| computer.changed_at),
            level,
            weak: level == Some(IsolationLevel::Container),
            refusal: available
                .as_deref()
                .ok()
                .filter(|_| chosen.is_none())
                .map(|available| refusal(available, wanted)),
            disk_full: computer.as_ref().is_some_and(Computer::is_full),
            disk_used: computer.as_ref().and_then(|computer| computer.disk_used),
            disk_size: computer.as_ref().and_then(|computer| computer.disk_size),
            background: computer.as_ref().map_or(0, |computer| computer.background),
            problem: computer.and_then(|computer| computer.problem),
            idle_seconds: self.fleet.settings.idle_seconds,
            logins: shown,
            can_edit,
        })
    }

    pub async fn fleet(&self) -> Result<FleetDetail> {
        let bots: HashMap<_, _> = self.bots.list().await?.into_iter().map(|bot| (bot.id, bot)).collect();
        let computers = queries::list_computers(&self.db).await?;
        let awake = queries::count_up(&self.db).await?;
        let waiting = queries::count_state(&self.db, ComputerState::Waiting).await?;
        self.db.commit().await?;

        let available = self.choices().await;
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
                .is_some_and(|choice| choice.level == IsolationLevel::Container),
            levels: available.into_iter().map(|choice| choice.level).collect(),
            problem,
            awake,
            waiting,
            awake_limit: self.fleet.settings.awake_limit.get(),
            computers,
            refused,
        })
    }

    async fn choices(&self) -> std::result::Result<Vec<Choice>, String> {
        self.fleet.host.choices().await.map_err(|error| {
            warn!(%error, "the cluster's isolation levels couldn't be read");
            error.to_string()
        })
    }

    async fn instructions(&self, computer: &Computer, login: &Login) -> Option<String> {
        let job = login.job_id.filter(|_| login.agent == LoginAgent::Codex)?;
        let (_, output) = self.fleet.line(computer).await.ok()?.read(job, 0, false).await.ok()?;
        let text = String::from_utf8_lossy(&output);
        Some(without_colors(&text).chars().take(SHOWN_OUTPUT).collect())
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
        level: computer.level,
        disk_used: computer.disk_used,
        disk_size: computer.disk_size,
        background: computer.background,
        problem: computer.problem,
    }
}

fn without_colors(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |plain, part| {
        plain + part.split_once(|end: char| end.is_ascii_alphabetic()).map_or("", |(_, rest)| rest)
    })
}
