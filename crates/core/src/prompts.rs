use std::sync::LazyLock;

use include_dir::{Dir, include_dir};
use tanuki::prompts::Prompts;

static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");

pub static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));
