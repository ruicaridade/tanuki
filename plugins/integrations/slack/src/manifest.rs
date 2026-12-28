use serde::Serialize;
use sha2::{Digest, Sha256};
use tanuki_plugin::BotProfile;

use crate::desk::{CALLBACK_PATH, Desk, EVENTS_PATH};
use crate::errors::Result;

const NAME_LIMIT: usize = 35;
const DESCRIPTION_LIMIT: usize = 140;

pub const BOT_SCOPES: [&str; 13] = [
    "app_mentions:read",
    "channels:history",
    "channels:read",
    "chat:write",
    "files:read",
    "files:write",
    "groups:history",
    "im:history",
    "mpim:history",
    "reactions:read",
    "reactions:write",
    "users:read",
    "users:read.email",
];
const BOT_EVENTS: [&str; 9] = [
    "app_mention",
    "message.channels",
    "message.groups",
    "message.im",
    "message.mpim",
    "reaction_added",
    "reaction_removed",
    "app_uninstalled",
    "tokens_revoked",
];

#[derive(Serialize)]
struct Document<'a> {
    display_information: Display,
    features: Features<'a>,
    oauth_config: Oauth<'a>,
    settings: Settings<'a>,
}

#[derive(Serialize)]
struct Display {
    name: String,
    description: String,
}

#[derive(Serialize)]
struct Features<'a> {
    bot_user: BotUser<'a>,
    app_home: AppHome,
}

#[derive(Serialize)]
struct BotUser<'a> {
    display_name: &'a str,
    always_online: bool,
}

#[derive(Serialize)]
struct AppHome {
    messages_tab_enabled: bool,
    messages_tab_read_only_enabled: bool,
}

#[derive(Serialize)]
struct Oauth<'a> {
    redirect_urls: [String; 1],
    scopes: Scopes<'a>,
}

#[derive(Serialize)]
struct Scopes<'a> {
    bot: &'a [&'a str],
}

#[derive(Serialize)]
struct Settings<'a> {
    event_subscriptions: EventSubscriptions<'a>,
    org_deploy_enabled: bool,
    socket_mode_enabled: bool,
    token_rotation_enabled: bool,
}

#[derive(Serialize)]
struct EventSubscriptions<'a> {
    request_url: String,
    bot_events: &'a [&'a str],
}

pub struct Manifest(String);

impl Manifest {
    pub fn build(profile: &BotProfile, desk: &Desk) -> Result<Self> {
        let bot = &profile.bot;
        let document = Document {
            display_information: Display {
                name: bot.display_name.chars().take(NAME_LIMIT).collect(),
                description: shorten(&profile.description, DESCRIPTION_LIMIT),
            },
            features: Features {
                bot_user: BotUser { display_name: &bot.display_name, always_online: true },
                app_home: AppHome { messages_tab_enabled: true, messages_tab_read_only_enabled: false },
            },
            oauth_config: Oauth {
                redirect_urls: [desk.url(CALLBACK_PATH)?],
                scopes: Scopes { bot: &BOT_SCOPES },
            },
            settings: Settings {
                event_subscriptions: EventSubscriptions {
                    request_url: desk.url(EVENTS_PATH)?,
                    bot_events: &BOT_EVENTS,
                },
                org_deploy_enabled: false,
                socket_mode_enabled: false,
                token_rotation_enabled: false,
            },
        };

        Ok(Self(serde_json::to_string(&document)?))
    }

    pub fn json(&self) -> &str {
        &self.0
    }

    pub fn digest(&self) -> String {
        hex::encode(Sha256::digest(&self.0))
    }
}

fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }

    let kept: String = text.chars().take(limit - 1).collect();
    format!("{}…", kept.trim_end())
}
