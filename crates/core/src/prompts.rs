use std::sync::LazyLock;

use include_dir::{Dir, include_dir};
use tanuki::prompts::Prompts;

pub const BOT: &str = "bot.md.j2";
pub const TURN_CONTEXT: &str = "turn_context.md.j2";

static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
pub static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));
