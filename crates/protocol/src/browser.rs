use serde::{Deserialize, Serialize};

pub const LARGEST_FRAME: usize = 2 * 1024 * 1024;
pub const LARGEST_BROWSER_MESSAGE: usize = 64 * 1024;
pub const LARGEST_BROWSER_ANSWER: usize = 4 * 1024 * 1024;
pub const LONGEST_ADDRESS: usize = 4_000;
pub const LONGEST_TITLE: usize = 300;
pub const LONGEST_TYPED: usize = 10_000;
pub const MOST_TABS: usize = 8;
pub const MOST_DOWNLOADS: usize = 20;
pub const LONGEST_PAGE: usize = 25_000;

const LONGEST_KEY: usize = 32;
const FARTHEST_SCROLL: f64 = 10_000.0;
const SCREEN: std::ops::RangeInclusive<u32> = 240..=1920;
const JPEG: [u8; 3] = [0xff, 0xd8, 0xff];

pub fn is_frame(content: &[u8]) -> bool {
    content.len() <= LARGEST_FRAME && content.starts_with(&JPEG)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action", deny_unknown_fields)]
pub enum BrowserAction {
    Open { address: String },
    Read { from: usize },
    Look {},
    Click { element: u32 },
    ClickAt { x: f64, y: f64 },
    Type { element: u32, text: String, submit: bool },
    Press { key: String },
    Scroll { pages: f64 },
    Tab { tab: u32, close: bool },
}

impl BrowserAction {
    pub const fn needs_same_page(&self) -> bool {
        !matches!(self, Self::Open { .. } | Self::Read { .. } | Self::Look {})
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserTab {
    pub id: u32,
    pub title: String,
    pub address: String,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserPage {
    pub tabs: Vec<BrowserTab>,
    pub dialog: Option<String>,
    pub downloads: Vec<String>,
    pub text: String,
    pub next: Option<usize>,
    pub picture: Option<String>,
}

impl BrowserPage {
    pub fn bounded(mut self) -> Self {
        bound_tabs(&mut self.tabs);
        self.dialog = self.dialog.map(|text| shortened(&text, LONGEST_TITLE));
        self.downloads.truncate(MOST_DOWNLOADS);

        for download in &mut self.downloads {
            *download = shortened(download, LONGEST_TITLE);
        }

        if let Some((end, _)) = self.text.char_indices().nth(LONGEST_PAGE) {
            self.text.truncate(end);
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserState {
    pub tabs: Vec<BrowserTab>,
    pub dialog: Option<String>,
    pub width: u32,
    pub height: u32,
    pub loading: bool,
}

impl BrowserState {
    pub fn bounded(mut self) -> Self {
        bound_tabs(&mut self.tabs);
        self.dialog = self.dialog.map(|text| shortened(&text, LONGEST_TITLE));
        self
    }
}

fn bound_tabs(tabs: &mut Vec<BrowserTab>) {
    tabs.truncate(MOST_TABS);

    for tab in tabs {
        tab.title = shortened(&tab.title, LONGEST_TITLE);
        tab.address = shortened(&tab.address, LONGEST_ADDRESS);
    }
}

pub fn shortened(text: &str, limit: usize) -> String {
    text.chars().filter(|letter| !letter.is_control()).take(limit).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerAction {
    Move,
    Down,
    Up,
    Scroll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum History {
    Back,
    Forward,
    Reload,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum BrowserInput {
    Take {
        width: u32,
        height: u32,
    },
    Return {},
    Pointer {
        action: PointerAction,
        x: f64,
        y: f64,
        #[serde(default)]
        clicks: u8,
        #[serde(default)]
        right: bool,
        #[serde(default)]
        across: f64,
        #[serde(default)]
        down: f64,
    },
    Key {
        key: String,
        #[serde(default)]
        control: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
    },
    Text {
        text: String,
    },
    Open {
        address: String,
    },
    Go {
        to: History,
    },
    Tab {
        tab: u32,
        close: bool,
    },
}

impl BrowserInput {
    pub fn is_sound(&self) -> bool {
        match self {
            Self::Take { width, height } => SCREEN.contains(width) && SCREEN.contains(height),
            Self::Pointer { x, y, clicks, across, down, .. } => {
                [x, y].into_iter().all(|place| (0.0..=1.0).contains(place))
                    && [across, down].into_iter().all(|distance| distance.abs() <= FARTHEST_SCROLL)
                    && *clicks <= 3
            }
            Self::Key { key, .. } => !key.is_empty() && key.len() <= LONGEST_KEY,
            Self::Text { text } => text.len() <= LONGEST_TYPED,
            Self::Open { address } => address.len() <= LONGEST_ADDRESS,
            Self::Return {} | Self::Go { .. } | Self::Tab { .. } => true,
        }
    }
}
