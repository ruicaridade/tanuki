use std::collections::BTreeSet;
use std::fmt::{self, Display};
use std::sync::LazyLock;

use futures::{StreamExt, future, stream};
use regex::Regex;
use serde_json::json;
use tanuki_plugin::protocol::{PluginChannel, PluginOpenedChannel};
use tracing::warn;
use uuid::Uuid;

use crate::defaults::{CHANNEL_FIELD, Subscription, TEAM_FIELD};
use crate::desk::Desk;
use crate::errors::Result;
use crate::events::{Event, PUBLIC_MEMORY_ACTOR, Place, SlackMessageReceived, channel_actor, channel_prefix};
use crate::installations::{Installation, Installations};
use crate::queries;

const LISTED_CHANNELS: usize = 40;
const LOOKUPS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    team_id: String,
    channel_id: String,
    thread_ts: Option<String>,
}

impl Target {
    pub fn read(target: &str, source: Option<&SlackMessageReceived>) -> Option<Self> {
        static TARGET: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"^(?:https://app[.]slack[.]com/client/)?([TE][A-Z0-9]{1,31})/([CG][A-Z0-9]{1,31})(?:/([0-9]{1,16}[.][0-9]{1,15}))?/?$",
            )
            .expect("a valid pattern")
        });

        let found = TARGET.captures(target)?;
        let (team_id, channel_id) = (&found[1], &found[2]);
        let source = source.filter(|message| message.team_id == team_id && message.channel_id == channel_id);
        let thread_ts = match found.get(3) {
            Some(thread) => Some(thread.as_str()),
            None => source.and_then(SlackMessageReceived::thread_root),
        };

        Some(Self {
            team_id: team_id.to_owned(),
            channel_id: channel_id.to_owned(),
            thread_ts: thread_ts.map(str::to_owned),
        })
    }

    pub fn answering(message: &SlackMessageReceived) -> Self {
        Self {
            team_id: message.team_id.clone(),
            channel_id: message.channel_id.clone(),
            thread_ts: message.thread_root().map(str::to_owned),
        }
    }

    pub fn place(self, bot_id: Uuid) -> Place {
        Place { bot_id, team_id: self.team_id, channel_id: self.channel_id, thread_ts: self.thread_ts }
    }
}

impl Display for Target {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.team_id, self.channel_id)?;

        match &self.thread_ts {
            Some(thread_ts) => write!(formatter, "/{thread_ts}"),
            None => Ok(()),
        }
    }
}

pub struct ChannelDirectory<'a> {
    pub desk: &'a Desk,
}

impl ChannelDirectory<'_> {
    pub async fn open(&self, bot_id: Uuid, target: &Target) -> Result<PluginOpenedChannel> {
        let apps = queries::list_bot_apps(&self.desk.db, bot_id).await?;
        let usable = apps.into_iter().filter(|app| app.status.usable());
        let teams: BTreeSet<String> = usable.map(|app| app.team_id).collect();
        let arguments = json!({
            "team_id": target.team_id,
            "channel_id": target.channel_id,
            "thread_ts": target.thread_ts,
        });
        let requirements = json!({
            "constraints": [{ "argument": TEAM_FIELD, "values": teams }],
            "subscription": {
                "event_type": SlackMessageReceived::NAME,
                "group": TEAM_FIELD,
                "target": CHANNEL_FIELD,
            },
        });

        Ok(PluginOpenedChannel {
            target: target.to_string(),
            arguments: serde_json::from_value(arguments)?,
            requirements: serde_json::from_value(requirements)?,
        })
    }

    pub async fn list(&self, bot_id: Uuid) -> Result<Vec<PluginChannel>> {
        let mut targets = BTreeSet::new();

        for subscription in self.desk.core.list_subscriptions(&[SlackMessageReceived::NAME]).await? {
            let Subscription { bot_id: subscribed, filter } = serde_json::from_value(subscription)?;
            let place = filter.equal(TEAM_FIELD).zip(filter.equal(CHANNEL_FIELD));

            if let Some((team_id, channel_id)) = place.filter(|_| subscribed == bot_id) {
                targets.extend(Target::read(&format!("{team_id}/{channel_id}"), None));
            }
        }

        let mut found = Vec::new();

        for target in targets.into_iter().take(LISTED_CHANNELS) {
            if let Some(installed) = self.find(bot_id, &target).await? {
                found.push((installed, target));
            }
        }

        let described = stream::iter(found).map(|(installed, target)| self.look_up(installed, target));
        Ok(described.buffered(LOOKUPS).filter_map(future::ready).collect().await)
    }

    pub async fn describe(&self, bot_id: Uuid, target: Target) -> Result<Option<PluginChannel>> {
        match self.find(bot_id, &target).await? {
            Some(installed) => Ok(self.look_up(installed, target).await),
            None => Ok(None),
        }
    }

    async fn find(&self, bot_id: Uuid, target: &Target) -> Result<Option<Installation>> {
        Installations { desk: self.desk }.find(bot_id, &target.team_id).await
    }

    async fn look_up(&self, installed: Installation, target: Target) -> Option<PluginChannel> {
        let Target { team_id, channel_id, .. } = &target;

        let details = match self.desk.api.read_channel(&installed, channel_id).await {
            Ok(details) if details.is_archived => return None,
            Ok(details) => Some(details),
            Err(error) => {
                warn!(app_id = installed.app_id, %error, "slack channel lookup failed");
                None
            }
        };
        let public = details.as_ref().is_some_and(|details| details.is_public());
        let name = details.and_then(|details| details.name);

        Some(PluginChannel {
            label: name
                .map_or_else(|| format!("Slack channel {channel_id}"), |name| format!("#{name} in Slack")),
            conversation_key: channel_prefix(team_id, channel_id),
            memory_actor_id: if public {
                PUBLIC_MEMORY_ACTOR.to_owned()
            } else {
                channel_actor(team_id, channel_id)
            },
            target: target.to_string(),
        })
    }
}
