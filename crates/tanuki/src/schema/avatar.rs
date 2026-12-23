use serde_json::Value;
use strum::IntoEnumIterator;

use crate::schema::schema;

#[schema]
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

#[schema]
#[derive(Default)]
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

#[schema]
#[derive(Default)]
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

#[schema]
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

#[schema]
pub enum AvatarGlasses {
    Round,
    Square,
    Shades,
    Hearts,
}

#[schema]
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

#[schema]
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

#[schema]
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

impl BotAvatar {
    pub fn upgrade(mut value: Value) -> Value {
        let Some(fields) = value.as_object_mut() else {
            return value;
        };
        let Some(shape) = fields.remove("shape") else {
            return value;
        };
        let ears = fields.remove("ears").filter(|ears| !ears.is_null());

        let animal = ears.or_else(|| animal_of(shape.as_str()?).map(|animal| animal.to_string().into()));
        fields.insert("animal".to_owned(), animal.unwrap_or(Value::Null));

        value
    }

    pub fn animals() -> Vec<AvatarAnimal> {
        AvatarAnimal::iter().collect()
    }
}

fn animal_of(shape: &str) -> Option<AvatarAnimal> {
    Some(match shape {
        "round" => AvatarAnimal::Tanuki,
        "squircle" => AvatarAnimal::Tiger,
        "pill" => AvatarAnimal::Bunny,
        "bean" => AvatarAnimal::Otter,
        "drop" => AvatarAnimal::Fox,
        "ghost" => AvatarAnimal::Seal,
        "onigiri" => AvatarAnimal::Penguin,
        "cloud" => AvatarAnimal::Koala,
        "star" => AvatarAnimal::RedPanda,
        _ => return None,
    })
}
