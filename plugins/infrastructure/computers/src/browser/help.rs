use chrono::TimeDelta;
use tanuki::clock::utc_now;
use tanuki::context::Context;
use tanuki::hooks::HookWaiting;
use tanuki::prelude::*;
use tanuki::protocol::TurnActivity;
use tanuki::queries::activity as activities;
use tanuki::services::{Access, Bots, Notices};

use crate::browser::models::{HelpRequest, HelpState};
use crate::browser::queries;
use crate::browser::schema::HelpDetail;
use crate::errors::ComputerError;
use crate::events::{HelpRequested, HelpSettled, help_topic};

const HELP_LASTS: TimeDelta = TimeDelta::hours(1);
const PLUGIN: &str = "computers";
const ADMINS: &str = "a Tanuki admin";
const NOBODY_CAME: &str =
    "Nobody took over my browser within an hour, so I stopped waiting and went on without it.";

#[derive(Service)]
pub struct HelpService {
    events: EventSink,
    context: Dep<Context>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    notices: Dep<dyn Notices>,
}

impl HelpService {
    fn db(&self) -> &Db {
        self.events.db()
    }

    pub async fn ask(&self, context: &ToolContext, reason: &str) -> Result<HelpDetail> {
        let turn = context.request().ok_or(ComputerError::CannotWait)?;
        let workflow_id = context.workflow_id.clone().ok_or(ComputerError::CannotWait)?;
        let bot_id = context.bot.id;
        queries::lock_browser(self.db(), bot_id).await?;

        let Some(asked) = queries::find_help(self.db(), turn.id()).await? else {
            let help = HelpRequest {
                id: Uuid::new_v4(),
                bot_id,
                turn_id: turn.id(),
                workflow_id,
                reason: reason.to_owned(),
                state: HelpState::Waiting,
                created_at: utc_now(),
            };
            queries::create_help(self.db(), &help, utc_now() + HELP_LASTS).await?;
            let requested = HelpRequested { bot_id, request_id: help.id, reason: help.reason };
            self.events.emit(requested).await?;
            return Err(HookWaiting { topic: help_topic(help.id) }.into());
        };

        let note = match asked.state {
            HelpState::Waiting => return Err(HookWaiting { topic: help_topic(asked.id) }.into()),
            HelpState::HandedBack => {
                "Your owner used the browser and handed it back. Read the page before you go on."
            }
            HelpState::Left => {
                "Someone used the browser and left without handing it back, so they may not have finished. \
                Read the page before you go on."
            }
            HelpState::Expired => {
                "Nobody took over within an hour. Go on without what you asked for, or say what is missing."
            }
        };
        queries::delete_help(self.db(), turn.id()).await?;
        Ok(HelpDetail { outcome: asked.state, note: note.to_owned() })
    }

    pub async fn settle(&self, bot_id: Uuid, outcome: HelpState) -> Result {
        for help in queries::update_help(self.db(), bot_id, outcome).await? {
            self.announce(help).await?;
        }
        Ok(())
    }

    pub async fn expire(&self) -> Result {
        for help in queries::update_expired_help(self.db()).await? {
            self.announce(help).await?;
        }
        Ok(())
    }

    pub async fn forget_turn(&self, turn_id: Uuid) -> Result {
        queries::delete_help(self.db(), turn_id).await
    }

    async fn announce(&self, help: HelpRequest) -> Result {
        let settled = HelpSettled {
            bot_id: help.bot_id,
            request_id: help.id,
            workflow_id: help.workflow_id,
            expired: help.state == HelpState::Expired,
        };
        let mut settled = settled.draft();

        if let Some(turn) = self.events.get(help.turn_id).await? {
            settled = settled.caused_by(&turn.envelope);
        }

        self.events.emit(settled).await?;
        Ok(())
    }

    pub async fn tell_owner(&self, asked: &On<HelpRequested>) -> Result {
        let Some(bot) = self.bots.find(asked.bot_id).await? else { return Ok(()) };
        let owners = self.access.owner_emails(&bot).await?;
        let owners = if owners.is_empty() { ADMINS.to_owned() } else { owners.join(" or ") };

        let public = self.context.settings.public_url.as_ref();
        let public = public.map(|url| url.as_str().trim_end_matches('/'));
        let link = public.zip(self.context.registry.bot_tab_path(&bot.name, PLUGIN));
        let link = link.map(|(public, path)| format!("{public}{path}"));

        let reason = asked.reason.trim_end_matches('.');
        let ask =
            format!("I need someone to take over my browser. {reason}. {owners} can do that within an hour");
        let (text, shown) = match link {
            Some(link) => (format!("{ask}: {link}"), format!("{ask}: <{link}>")),
            None => {
                let text = format!("{ask}, on {}'s page in Tanuki.", bot.display_name);
                (text.clone(), text)
            }
        };

        if let Some(turn_id) = asked.envelope().causation_id {
            activities::update_turn_activity(self.db(), turn_id, &TurnActivity::told(&shown)).await?;
        }
        self.notices.tell_requester(asked.occurrence(), &text, &help_topic(asked.request_id)).await
    }

    pub async fn tell_expiry(&self, settled: &On<HelpSettled>) -> Result {
        let topic = format!("{}:expired", help_topic(settled.request_id));
        self.notices.tell_requester(settled.occurrence(), NOBODY_CAME, &topic).await
    }
}
