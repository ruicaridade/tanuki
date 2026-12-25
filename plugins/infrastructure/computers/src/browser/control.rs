use std::fmt::Write;

use chrono::TimeDelta;
use rand::RngExt;
use rand::distr::Alphanumeric;
use sha2::{Digest, Sha256};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::services::{Access, Bots};

use crate::browser::help::HelpService;
use crate::browser::models::{HelpState, Viewer};
use crate::browser::queries;
use crate::browser::schema::{BrowserDetail, HelpListItem, Holder};
use crate::errors::ComputerError;
use crate::events::{ControlReturned, ControlTaken};

const TICKET_LASTS: TimeDelta = TimeDelta::seconds(30);
const LEASE_LASTS: TimeDelta = TimeDelta::seconds(60);
const TICKET_LENGTH: usize = 48;
const MOST_VIEWERS: i64 = 4;

#[derive(Service)]
pub struct ControlService {
    events: EventSink,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    help: Dep<HelpService>,
}

impl ControlService {
    fn db(&self) -> &Db {
        self.events.db()
    }

    pub async fn describe(&self, bot: &Bot) -> Result<BrowserDetail> {
        self.settle_lapsed(bot.id).await?;
        let waiting = queries::list_waiting_help(self.db(), bot.id).await?;
        let control = queries::find_control(self.db(), bot.id).await?;

        Ok(BrowserDetail {
            help: waiting
                .into_iter()
                .map(|help| HelpListItem { id: help.id, reason: help.reason, created_at: help.created_at })
                .collect(),
            controlled: control.is_some_and(|control| !control.returned),
        })
    }

    pub async fn invite(&self, bot: &Bot, user: &User) -> Result<String> {
        queries::lock_browser(self.db(), bot.id).await?;
        if queries::count_viewers(self.db(), bot.id).await? >= MOST_VIEWERS {
            return Err(ComputerError::TooManyViewers.into());
        }

        let ticket: String =
            rand::rng().sample_iter(Alphanumeric).take(TICKET_LENGTH).map(char::from).collect();
        let viewer = Viewer { id: Uuid::new_v4(), bot_id: bot.id, user_id: user.id };
        queries::create_viewer(self.db(), viewer, &digest(&ticket), utc_now() + TICKET_LASTS).await?;
        Ok(ticket)
    }

    pub async fn admit(&self, name: &str, ticket: &str) -> Result<Viewer> {
        let until = utc_now() + LEASE_LASTS;
        let viewer = queries::update_opened(self.db(), &digest(ticket), until).await?;
        let viewer = viewer.ok_or(ComputerError::NoSuchView)?;

        match self.find_owned(viewer).await? {
            Some(bot) if bot.name == name => Ok(viewer),
            _ => Err(ComputerError::NoSuchView.into()),
        }
    }

    pub async fn find_owned(&self, viewer: Viewer) -> Result<Option<Bot>> {
        let Some(bot) = self.bots.find(viewer.bot_id).await? else { return Ok(None) };
        let owned = self.access.allows(&bot, Some(viewer.user_id), BotAccessLevel::Owner).await?;
        Ok(owned.then_some(bot))
    }

    pub async fn renew(&self, viewer: Viewer) -> Result<Option<Holder>> {
        let until = utc_now() + LEASE_LASTS;
        let known = queries::update_viewer(self.db(), viewer.id, until).await?;

        if !known || self.find_owned(viewer).await?.is_none() {
            return Ok(None);
        }

        queries::extend_control(self.db(), viewer.id, until).await?;
        self.settle_lapsed(viewer.bot_id).await?;
        let control = queries::find_control(self.db(), viewer.bot_id).await?;

        Ok(Some(match control {
            Some(control) if control.returned => Holder::Nobody,
            Some(control) if control.viewer_id == viewer.id => Holder::You,
            Some(_) => Holder::SomeoneElse,
            None => Holder::Nobody,
        }))
    }

    pub async fn take(&self, viewer: Viewer) -> Result<bool> {
        queries::lock_browser(self.db(), viewer.bot_id).await?;
        if self.find_owned(viewer).await?.is_none() {
            return Ok(false);
        }

        self.settle_lapsed(viewer.bot_id).await?;
        let before = queries::find_control(self.db(), viewer.bot_id).await?;
        let taken = queries::save_control(self.db(), viewer, utc_now() + LEASE_LASTS).await?;

        if taken && before.is_none_or(|control| control.returned) {
            self.events.emit(ControlTaken { bot_id: viewer.bot_id, user_id: viewer.user_id }).await?;
        }
        Ok(taken)
    }

    pub async fn give_back(&self, viewer: Viewer, outcome: HelpState) -> Result {
        queries::lock_browser(self.db(), viewer.bot_id).await?;

        if queries::update_returned(self.db(), viewer).await? {
            self.announce_return(viewer.bot_id, viewer.user_id, outcome).await?;
        }
        Ok(())
    }

    pub async fn forget_viewer(&self, viewer: Viewer) -> Result {
        queries::delete_viewer(self.db(), viewer.id).await
    }

    pub async fn check_free(&self, bot_id: Uuid) -> Result<bool> {
        self.settle_lapsed(bot_id).await?;

        match queries::find_control(self.db(), bot_id).await? {
            Some(control) if !control.returned => Err(ComputerError::Held.into()),
            control => Ok(control.is_some()),
        }
    }

    pub async fn acknowledge_return(&self, bot_id: Uuid) -> Result {
        queries::delete_returned(self.db(), bot_id).await
    }

    pub async fn tend(&self) -> Result {
        queries::delete_expired_viewers(self.db()).await?;

        for bot_id in queries::list_lapsed(self.db()).await? {
            self.settle_lapsed(bot_id).await?;
        }

        self.help.expire().await
    }

    pub async fn forget_bot(&self, bot_id: Uuid) -> Result {
        queries::delete_browser(self.db(), bot_id).await
    }

    async fn settle_lapsed(&self, bot_id: Uuid) -> Result {
        match queries::update_lapsed(self.db(), bot_id).await? {
            Some(user_id) => self.announce_return(bot_id, user_id, HelpState::Left).await,
            None => Ok(()),
        }
    }

    async fn announce_return(&self, bot_id: Uuid, user_id: Uuid, outcome: HelpState) -> Result {
        let handed_back = outcome == HelpState::HandedBack;
        self.events.emit(ControlReturned { bot_id, user_id, handed_back }).await?;
        self.help.settle(bot_id, outcome).await
    }
}

fn digest(ticket: &str) -> String {
    let mut written = String::new();
    for byte in Sha256::digest(ticket) {
        let _ = write!(written, "{byte:02x}");
    }
    written
}
