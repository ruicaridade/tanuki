use std::collections::BTreeMap;
use std::sync::LazyLock;

use tanuki::models::Bot;
use tanuki::protocol::BotThinking;
use tanuki::schema::access::BotAccessLevel;
use tanuki::schema::avatar::{
    AvatarAnimal, AvatarColor, AvatarEyes, AvatarGlasses, AvatarHat, AvatarMouth, BotAvatar,
};
use tanuki::schema::bot::BotConfig;
use tanuki::tool::{DeclaredTools, ToolGrant};

use crate::prompts::PROMPTS;
use crate::queries::bot::BotDefinition;
use crate::tools::{BotBuilderTool, ConnectionTool, TeamBuilderTool};

pub struct BuiltinBot {
    pub name: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub soul: LazyLock<String>,
    pub config: fn() -> BotConfig,
    pub avatar: BotAvatar,
    pub grants: &'static [ToolGrant],
    pub open_to_everyone: Option<BotAccessLevel>,
}

pub static BUILTIN_BOTS: [BuiltinBot; 1] = [BuiltinBot {
    name: "geppetto",
    display_name: "Geppetto",
    description: "Interviews people about the bot they want, then creates or changes it.",
    soul: LazyLock::new(|| {
        let tools = BotBuilderTool::declared()
            .iter()
            .chain(ConnectionTool::declared())
            .chain(TeamBuilderTool::declared());
        let names: BTreeMap<_, _> = tools.map(|tool| (tool.name, tool.name)).collect();
        PROMPTS.render("geppetto.md.j2", names).expect("the prompt names only tools that exist")
    }),
    config: || BotConfig { thinking: BotThinking::Deep, ..BotConfig::default() },
    avatar: BotAvatar {
        animal: AvatarAnimal::Tanuki,
        color: AvatarColor::Cocoa,
        eyes: AvatarEyes::Open,
        mouth: Some(AvatarMouth::Smile),
        glasses: Some(AvatarGlasses::Round),
        hat: Some(AvatarHat::Beret),
        extra: None,
    },
    grants: &[ToolGrant::BotBuilder],
    open_to_everyone: Some(BotAccessLevel::Use),
}];

impl BuiltinBot {
    pub fn named(name: &str) -> Option<&'static Self> {
        BUILTIN_BOTS.iter().find(|builtin| builtin.name == name)
    }

    pub fn of(bot: &Bot) -> Option<&'static Self> {
        bot.builtin.then(|| Self::named(&bot.name)).flatten()
    }

    pub fn definition(&self, model_id: &str) -> BotDefinition {
        BotDefinition {
            name: self.name.to_owned(),
            display_name: self.display_name.to_owned(),
            description: self.description.to_owned(),
            soul: self.soul.clone(),
            model_id: model_id.to_owned(),
            tools: Vec::new(),
            config: (self.config)(),
            avatar: self.avatar.clone(),
            can_join_teams: false,
        }
    }
}

pub fn grants(bot: &Bot) -> &'static [ToolGrant] {
    BuiltinBot::of(bot).map_or(&[], |builtin| builtin.grants)
}

pub fn open_level(bot: &Bot) -> Option<BotAccessLevel> {
    BuiltinBot::of(bot)?.open_to_everyone
}
