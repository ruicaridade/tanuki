use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::{BrowserPage, BrowserState};
use tanuki::text;

use crate::browser::models::HelpState;
use crate::models::ComputerState;

const ELEMENT: &str = "The number in brackets in front of the element, from the last text of the page.";

text!(pub Address(1..=4000, trim));
text!(pub Typed(0..=10000));
text!(pub KeyName(1..=32, trim));
text!(pub Reason(1..=500, trim));
text!(pub Ticket(1..=128));

#[schema]
pub struct PageOpen {
    #[schemars(description = "A full address, such as https://example.com/prices.")]
    pub address: Address,
}

#[schema]
#[derive(Default)]
pub struct PageRead {
    #[serde(default)]
    #[schemars(description = "Where to go on reading: the next of the last answer.")]
    pub from: usize,
}

#[schema]
pub struct ElementClick {
    #[schemars(description = ELEMENT)]
    pub element: u32,
}

#[schema]
pub struct PlaceClick {
    #[garde(range(min = 0.0))]
    #[schemars(description = "Pixels from the left edge of the picture.")]
    pub x: f64,
    #[garde(range(min = 0.0))]
    #[schemars(description = "Pixels from the top edge of the picture.")]
    pub y: f64,
}

#[schema]
pub struct ElementType {
    #[schemars(description = ELEMENT)]
    pub element: u32,
    #[schemars(description = "Replaces what the field contains. For a list, the option to choose.")]
    pub text: Typed,
    #[serde(default)]
    #[schemars(description = "Press Enter afterwards.")]
    pub submit: bool,
}

#[schema]
pub struct KeyPress {
    #[schemars(description = "Such as Enter, Escape, Tab, ArrowDown or Control+A.")]
    pub key: KeyName,
}

#[schema]
pub struct PageScroll {
    #[garde(range(min = -20.0, max = 20.0))]
    #[schemars(description = "Screens to move down, or up when negative.")]
    pub pages: f64,
}

#[schema]
pub struct TabChoice {
    pub tab: u32,
    #[serde(default)]
    #[schemars(description = "Close the tab instead of showing it.")]
    pub close: bool,
}

#[schema]
pub struct HelpAsk {
    #[schemars(description = "What the owner should do and why, in one or two sentences they can act on.")]
    pub reason: Reason,
}

#[schema]
pub struct TabDetail {
    pub id: u32,
    pub title: String,
    pub address: String,
    pub active: bool,
}

#[schema]
pub struct PageDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub tabs: Vec<TabDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialog: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub downloads: Vec<String>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
}

impl PageDetail {
    pub fn new(page: BrowserPage, note: Option<String>) -> Self {
        let tabs = page.tabs.into_iter().map(|tab| TabDetail {
            id: tab.id,
            title: tab.title,
            address: tab.address,
            active: tab.active,
        });

        Self {
            note,
            tabs: tabs.collect(),
            dialog: page.dialog,
            downloads: page.downloads,
            text: page.text,
            next: page.next,
        }
    }
}

#[schema]
pub struct HelpDetail {
    pub outcome: HelpState,
    pub note: String,
}

#[schema]
pub struct HelpListItem {
    pub id: Uuid,
    pub reason: String,
    pub created_at: DateTime<Utc>,
}

#[schema]
pub struct BrowserDetail {
    pub help: Vec<HelpListItem>,
    pub controlled: bool,
}

#[schema]
pub struct TicketDetail {
    pub ticket: String,
}

#[schema]
pub struct TicketUse {
    pub ticket: Ticket,
}

#[schema]
#[derive(Default)]
pub enum Holder {
    #[default]
    Nobody,
    You,
    SomeoneElse,
}

#[schema]
pub enum Ending {
    Closed,
    Refused,
    Unavailable,
    TimeUp,
    Lost,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ViewerUpdate {
    Waking { state: ComputerState },
    Screen(BrowserState),
    Control { holder: Holder },
    Ended { reason: Ending },
}
