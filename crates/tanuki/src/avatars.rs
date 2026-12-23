use std::collections::HashMap;
use std::sync::LazyLock;

use include_dir::{Dir, include_dir};
use sha2::{Digest, Sha256};
use strum::IntoEnumIterator;

use crate::error::{Failure, Result, Unexpected};
use crate::schema::avatar::{
    AvatarAnimal, AvatarColor, AvatarExtra, AvatarEyes, AvatarGlasses, AvatarHat, AvatarMouth, BotAvatar,
};

static ASSETS: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/avatars");

static PARTS: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
    ASSETS
        .dirs()
        .flat_map(Dir::files)
        .filter_map(|file| {
            Some((file.path().with_extension("").to_str()?.to_owned(), file.contents_utf8()?.trim()))
        })
        .collect()
});

#[derive(Debug, thiserror::Error, Failure)]
#[error("the avatar couldn't be rendered: {reason}")]
#[failure(name = "AvatarRenderError")]
pub struct AvatarRenderError {
    pub reason: String,
}

pub struct AvatarLayer {
    pub name: &'static str,
    pub options: Vec<(String, &'static str)>,
}

impl AvatarLayer {
    fn of<T: IntoEnumIterator + ToString>(name: &'static str, folder: &str) -> Self {
        let options = T::iter()
            .map(|part| part.to_string())
            .filter_map(|part| Some((part.clone(), *PARTS.get(&format!("{folder}/{part}"))?)))
            .collect();
        Self { name, options }
    }
}

pub fn layers() -> [AvatarLayer; 7] {
    [
        AvatarLayer::of::<AvatarColor>("color", "backgrounds"),
        AvatarLayer::of::<AvatarAnimal>("animal", "animals"),
        AvatarLayer::of::<AvatarEyes>("eyes", "eyes"),
        AvatarLayer::of::<AvatarMouth>("mouth", "mouths"),
        AvatarLayer::of::<AvatarGlasses>("glasses", "glasses"),
        AvatarLayer::of::<AvatarHat>("hat", "hats"),
        AvatarLayer::of::<AvatarExtra>("extra", "extras"),
    ]
}

pub fn compose(avatar: &BotAvatar) -> String {
    let layers = [
        Some(("backgrounds", avatar.color.to_string())),
        Some(("animals", avatar.animal.to_string())),
        Some(("eyes", avatar.eyes.to_string())),
        avatar.mouth.map(|part| ("mouths", part.to_string())),
        avatar.glasses.map(|part| ("glasses", part.to_string())),
        avatar.hat.map(|part| ("hats", part.to_string())),
        avatar.extra.map(|part| ("extras", part.to_string())),
    ];
    let parts: String = layers
        .into_iter()
        .flatten()
        .filter_map(|(folder, part)| PARTS.get(&format!("{folder}/{part}")).copied())
        .collect();

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="512" height="512">{parts}</svg>"#
    )
}

pub fn digest(avatar: &BotAvatar) -> String {
    hex::encode(Sha256::digest(compose(avatar)))
}

pub fn default_for(name: &str) -> BotAvatar {
    let seed = Sha256::digest(name);
    let animals: Vec<_> = AvatarAnimal::iter().collect();
    let colors: Vec<_> = AvatarColor::iter().collect();
    let eyes = [AvatarEyes::Open, AvatarEyes::Sparkle, AvatarEyes::Happy, AvatarEyes::Wink];
    let mouths = [AvatarMouth::Cat, AvatarMouth::Grin, AvatarMouth::Smile];
    let hats = [
        Some(AvatarHat::Leaf),
        Some(AvatarHat::Sprout),
        Some(AvatarHat::Beanie),
        Some(AvatarHat::Yuzu),
        None,
        None,
    ];
    let first = u32::from_be_bytes([seed[0], seed[1], seed[2], seed[3]]) as usize;

    BotAvatar {
        animal: animals[first % animals.len()],
        color: colors[usize::from(seed[4]) % colors.len()],
        eyes: eyes[usize::from(seed[5]) % eyes.len()],
        mouth: Some(mouths[usize::from(seed[6]) % mouths.len()]),
        glasses: None,
        hat: hats[usize::from(seed[7]) % hats.len()],
        extra: None,
    }
}

pub async fn render(avatar: &BotAvatar, size: u32) -> Result<Vec<u8>> {
    let svg = compose(avatar);
    tokio::task::spawn_blocking(move || rasterize(&svg, size)).await?
}

fn rasterize(svg: &str, size: u32) -> Result<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_str(
        svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )
    .map_err(|error| AvatarRenderError { reason: error.to_string() })?;
    let mut canvas = resvg::tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| AvatarRenderError { reason: format!("{size} isn't a valid size") })?;
    let scale = size as f32 / tree.size().width();

    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut canvas.as_mut());
    Ok(canvas.encode_png().map_err(Unexpected::new)?)
}
