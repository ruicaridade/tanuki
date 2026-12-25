use std::collections::BTreeSet;
use std::fmt::{self, Display};
use std::sync::LazyLock;

use futures::{StreamExt, future, stream};
use regex::Regex;
use serde_json::json;
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::plugin::{Channel, FilePosting, OpenedChannel, Posting};
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::channel::FileAbility;
use tanuki::schema::permission::ArgumentRule;
use tanuki::tracing::warn;
use tanuki::turn::{SubscriptionRule, ToolRequirements};

use crate::api::SlackApi;
use crate::conversations::equal;
use crate::defaults::{CHANNEL_FIELD, TEAM_FIELD};
use crate::events::{Place, SlackMessageReceived, channel_actor, channel_prefix};
use crate::files::FILE_LIMIT;
use crate::installations::{Installation, Installations};
use crate::queries;

const MESSAGE_CHARACTERS: usize = 12_000;
const MESSAGE_FILES: usize = 10;
const MESSAGE_BYTES: u64 = 2 * FILE_LIMIT;
const LISTED_CHANNELS: usize = 40;
const LOOKUPS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    team_id: String,
    channel_id: String,
    thread_ts: Option<String>,
}

impl Target {
    pub fn read(target: &str, source: Option<&Occurrence>) -> Option<Self> {
        static TARGET: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"^(?:https://app[.]slack[.]com/client/)?([TE][A-Z0-9]{1,31})/([CG][A-Z0-9]{1,31})(?:/([0-9]{1,16}[.][0-9]{1,15}))?/?$",
            )
            .expect("a valid pattern")
        });

        let found = TARGET.captures(target)?;
        let (team_id, channel_id) = (&found[1], &found[2]);
        let source = source
            .and_then(Occurrence::on::<SlackMessageReceived>)
            .filter(|message| message.team_id == team_id && message.channel_id == channel_id);
        let thread_ts = match found.get(3) {
            Some(thread) => Some(thread.as_str()),
            None => source.as_ref().and_then(|message| message.thread_root()),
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

pub fn posting() -> Posting {
    let message = ToolPermission {
        external_write: false,
        ..ToolPermission::new(
            "send_slack_message",
            "Write in a Slack channel or thread it's subscribed to, other than the one it's answering.",
        )
    };
    let file = ToolPermission::new(
        "send_slack_file",
        "Share files from its workspace in Slack, for people to download.",
    );

    Posting {
        permission: message.arguments([TEAM_FIELD, CHANNEL_FIELD, "thread_ts", "text"]),
        max_characters: Some(MESSAGE_CHARACTERS),
        files: Some(FilePosting {
            permission: file.arguments(["path", "text"]),
            ability: FileAbility {
                max_bytes: FILE_LIMIT,
                max_total_bytes: MESSAGE_BYTES,
                max_files: MESSAGE_FILES,
            },
        }),
    }
}

#[derive(Service)]
pub struct ChannelDirectory {
    db: Db,
    api: Dep<SlackApi>,
    installations: Dep<Installations>,
}

impl ChannelDirectory {
    pub async fn open(&self, bot: &Bot, target: &Target) -> Result<OpenedChannel> {
        let apps = queries::list_bot_apps(&self.db, bot.id).await?;
        let teams = apps.into_iter().filter(|app| app.status.usable()).map(|app| app.team_id).collect();
        let arguments = json!({
            "team_id": target.team_id,
            "channel_id": target.channel_id,
            "thread_ts": target.thread_ts,
        });

        Ok(OpenedChannel {
            target: target.to_string(),
            arguments: serde_json::from_value(arguments)?,
            requirements: ToolRequirements {
                constraints: vec![ArgumentRule {
                    argument: TEAM_FIELD.to_owned(),
                    values: Some(teams),
                    prefix: None,
                }],
                subscription: Some(SubscriptionRule {
                    event_type: SlackMessageReceived::NAME.to_owned(),
                    group: TEAM_FIELD.to_owned(),
                    target: CHANNEL_FIELD.to_owned(),
                }),
                ..ToolRequirements::default()
            },
        })
    }

    pub async fn list(&self, bot: &Bot) -> Result<Vec<Channel>> {
        let subscribed = subscriptions::list_bot_subscriptions(&self.db, bot.id).await?;
        let targets: BTreeSet<Target> = subscribed
            .iter()
            .filter(|subscription| subscription.event_type == SlackMessageReceived::NAME)
            .filter_map(|subscription| {
                let filter = &subscription.filter;
                let place = format!("{}/{}", equal(filter, TEAM_FIELD)?, equal(filter, CHANNEL_FIELD)?);
                Target::read(&place, None)
            })
            .collect();
        let mut found = Vec::new();

        for target in targets.into_iter().take(LISTED_CHANNELS) {
            if let Some(installed) = self.installations.find(bot.id, &target.team_id).await? {
                found.push((installed, target));
            }
        }

        let described = stream::iter(found).map(|(installed, target)| self.look_up(installed, target));
        Ok(described.buffered(LOOKUPS).filter_map(future::ready).collect().await)
    }

    pub async fn describe(&self, bot: &Bot, target: Target) -> Result<Option<Channel>> {
        match self.installations.find(bot.id, &target.team_id).await? {
            Some(installed) => Ok(self.look_up(installed, target).await),
            None => Ok(None),
        }
    }

    async fn look_up(&self, installed: Installation, target: Target) -> Option<Channel> {
        let Target { team_id, channel_id, .. } = &target;

        let details = match self.api.read_channel(&installed, channel_id).await {
            Ok(details) if details.is_archived => return None,
            Ok(details) => Some(details),
            Err(error) => {
                warn!(app_id = installed.app_id, %error, "slack channel lookup failed");
                None
            }
        };
        let public = details.as_ref().is_some_and(|details| details.is_public());
        let name = details.and_then(|details| details.name);

        Some(Channel {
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
