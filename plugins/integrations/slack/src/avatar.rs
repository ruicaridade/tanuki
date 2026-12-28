use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarAnimal {
    Tanuki,
    Fox,
    Cat,
    Shiba,
    Bunny,
    Panda,
    Bear,
    Koala,
    Otter,
    Tiger,
    RedPanda,
    Mouse,
    Frog,
    Axolotl,
    Penguin,
    Seal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarColor {
    Tangerine,
    Lemon,
    Lime,
    #[default]
    Mint,
    Sky,
    Grape,
    Rose,
    Cocoa,
    Slate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarEyes {
    #[default]
    Open,
    Wide,
    Sparkle,
    Happy,
    Closed,
    Wink,
    Lidded,
    Dots,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarMouth {
    Smile,
    Grin,
    Oh,
    Smirk,
    Flat,
    Cat,
    Blep,
    Fang,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarGlasses {
    Round,
    Square,
    Shades,
    Hearts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarHat {
    Leaf,
    Sprout,
    Duck,
    Yuzu,
    Beret,
    Beanie,
    Wizard,
    Crown,
    Cap,
    Party,
    Tophat,
    Chef,
    Antenna,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvatarExtra {
    Bowtie,
    Scarf,
    Bell,
    Bandana,
    Flower,
    Star,
    Blush,
    Freckles,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BotAvatar {
    #[serde(default)]
    #[schemars(description = "Pastel backdrop behind the animal.")]
    pub color: AvatarColor,
    #[serde(default)]
    pub eyes: AvatarEyes,
    #[serde(default = "smile")]
    pub mouth: Option<AvatarMouth>,
    #[serde(default)]
    pub glasses: Option<AvatarGlasses>,
    #[serde(default)]
    pub hat: Option<AvatarHat>,
    #[serde(default)]
    pub extra: Option<AvatarExtra>,
    pub animal: AvatarAnimal,
}

fn smile() -> Option<AvatarMouth> {
    Some(AvatarMouth::Smile)
}
