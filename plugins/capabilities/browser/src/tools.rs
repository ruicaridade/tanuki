use tanuki::prelude::*;
use tanuki::tool::ToolImage;
use tokio::sync::Mutex;

use crate::schema::{ElementClick, KeyEntry, PageDetail, PageOpen, TextEntry};
use crate::tab::BrowserTab;

pub struct BrowserTool {
    tab: Arc<Mutex<BrowserTab>>,
}

#[tools("browser")]
impl BrowserTool {
    pub fn new(tab: Arc<Mutex<BrowserTab>>) -> Self {
        Self { tab }
    }

    #[tool(
        "Open a URL in your browser. Returns the page's accessibility snapshot, where [ref=...] marks \
        elements you can click or type into.",
        read_only
    )]
    async fn browse(&self, target: PageOpen) -> Result<PageDetail> {
        Ok(self.tab.lock().await.open(target.url.as_str()).await?)
    }

    #[tool("Read the current page's snapshot again, as after it changed on its own.", read_only)]
    async fn read_page(&self) -> Result<PageDetail> {
        Ok(self.tab.lock().await.read().await?)
    }

    #[tool("Click an element by its ref. Returns the page after the click.")]
    async fn click(&self, target: ElementClick) -> Result<PageDetail> {
        Ok(self.tab.lock().await.click(&target.reference).await?)
    }

    #[tool(
        "Replace the text in an input by its ref, optionally pressing Enter. Returns the page afterwards."
    )]
    async fn type_text(&self, entry: TextEntry) -> Result<PageDetail> {
        Ok(self.tab.lock().await.fill(&entry.reference, &entry.text, entry.submit).await?)
    }

    #[tool("Press a key or chord on the page. Returns the page afterwards.")]
    async fn press_key(&self, press: KeyEntry) -> Result<PageDetail> {
        Ok(self.tab.lock().await.press(&press.key).await?)
    }

    #[tool("Go back to the previous page.", read_only)]
    async fn go_back(&self) -> Result<PageDetail> {
        Ok(self.tab.lock().await.back().await?)
    }

    #[tool(
        "Take a screenshot of the visible page, for layouts, images or charts the snapshot can't describe.",
        read_only
    )]
    async fn screenshot(&self) -> Result<ToolImage> {
        Ok(self.tab.lock().await.screenshot().await?)
    }
}
