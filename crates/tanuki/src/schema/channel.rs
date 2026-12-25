use crate::schema::schema;
use crate::text;

text!(pub ChannelAddress(1..=400, trim));

impl ChannelAddress {
    pub fn parts(&self) -> Option<(&str, &str)> {
        self.as_str().split_once(':').filter(|(plugin, target)| !plugin.is_empty() && !target.is_empty())
    }
}

pub fn address(plugin: &str, target: &str) -> String {
    format!("{plugin}:{target}")
}

#[schema]
#[derive(Copy)]
pub struct FileAbility {
    #[schemars(description = "The largest file it takes, in bytes")]
    pub max_bytes: u64,
    #[schemars(description = "The largest size of all files in one message together, in bytes")]
    pub max_total_bytes: u64,
    #[schemars(description = "How many files one message can carry")]
    pub max_files: usize,
}

#[schema]
#[derive(Copy, Default)]
pub struct ChannelAbilities {
    #[schemars(description = "The longest text one message can have, or nothing without a limit")]
    pub max_characters: Option<usize>,
    #[schemars(description = "The files it takes, or nothing when it takes text only")]
    pub files: Option<FileAbility>,
}

#[schema]
pub struct ChannelListItem {
    #[schemars(description = "The address to give send_message as its channel")]
    pub channel: String,
    pub label: String,
    #[schemars(description = "Whether this is the conversation you're answering")]
    pub current: bool,
    pub abilities: ChannelAbilities,
}
