use playwright_rs::protocol::{AriaSnapshotMode, AriaSnapshotOptions, GotoOptions, Locator, WaitUntil};
use playwright_rs::{Browser, ConnectOverCdpOptions, Page, Playwright};
use tanuki::protocol::is_public_page;
use tanuki::scope::Dep;
use tanuki::tool::ToolImage;
use tokio::time::timeout;
use url::Url;

use crate::errors::BrowserError;
use crate::remote::RemoteBrowser;
use crate::schema::PageDetail;

const BLANK: &str = "about:blank";
const INLINE_SCHEMES: [&str; 4] = ["about", "blob", "chrome-error", "data"];

type Outcome<T> = Result<T, BrowserError>;

pub struct BrowserTab {
    browser: Dep<RemoteBrowser>,
    browser_id: Option<String>,
    connection: Option<Connection>,
    visited: Vec<String>,
}

struct Connection {
    playwright: Playwright,
    browser: Browser,
    page: Page,
}

impl BrowserTab {
    pub fn new(browser: Dep<RemoteBrowser>, browser_id: Option<String>) -> Self {
        Self { browser, browser_id, connection: None, visited: Vec::new() }
    }

    pub fn browser_id(&self) -> Option<&str> {
        self.browser_id.as_deref()
    }

    pub async fn open(&mut self, url: &str) -> Outcome<PageDetail> {
        let page = self.page().await?;
        self.navigate(&page, url).await?;
        self.describe(&page).await
    }

    pub async fn read(&mut self) -> Outcome<PageDetail> {
        let page = self.page().await?;
        self.describe(&page).await
    }

    pub async fn click(&mut self, reference: &str) -> Outcome<PageDetail> {
        let page = self.page().await?;
        find(&page, reference).await?.click(None).await?;
        self.settle(&page).await
    }

    pub async fn fill(&mut self, reference: &str, text: &str, submit: bool) -> Outcome<PageDetail> {
        let page = self.page().await?;
        let input = find(&page, reference).await?;
        input.fill(text, None).await?;

        if submit {
            input.press("Enter", None).await?;
        }

        self.settle(&page).await
    }

    pub async fn press(&mut self, key: &str) -> Outcome<PageDetail> {
        let page = self.page().await?;
        page.keyboard().press(key, None).await?;
        self.settle(&page).await
    }

    pub async fn back(&mut self) -> Outcome<PageDetail> {
        let page = self.page().await?;
        self.visited.pop_if(|visited| *visited == page.url());
        let previous = self.visited.pop().ok_or(BrowserError::NoEarlierPage)?;

        self.navigate(&page, &previous).await?;
        self.describe(&page).await
    }

    pub async fn screenshot(&mut self) -> Outcome<ToolImage> {
        let page = self.page().await?;
        leave_private_page(&page).await?;
        let data = page.screenshot(None).await?;
        leave_private_page(&page).await?;

        Ok(ToolImage { data, media_type: "image/png".to_owned() })
    }

    pub async fn close(&mut self) {
        if let Some(Connection { playwright, browser, .. }) = self.connection.take() {
            browser.close().await.ok();
            playwright.shutdown().await.ok();
        }
    }

    async fn page(&mut self) -> Outcome<Page> {
        if let Some(connection) = &self.connection
            && !connection.page.is_closed()
        {
            return Ok(connection.page.clone());
        }

        self.close().await;
        let session = self.browser.session(self.browser_id()).await?;
        let headers = self.browser.sign(&session.endpoint).await?;
        self.browser_id = Some(session.id);

        let playwright = Playwright::launch().await?;
        let options = ConnectOverCdpOptions::new().headers(headers);
        let browser = playwright.chromium().connect_over_cdp(&session.endpoint, options).await?;
        let context = match browser.contexts().into_iter().next() {
            Some(context) => context,
            None => browser.new_context().await?,
        };
        let earlier = context.pages();
        let page = context.new_page().await?;
        let resumed = earlier.iter().rev().map(Page::url).find(|url| check(url).is_ok());

        page.set_default_timeout(self.browser.settings.action_timeout().as_secs_f64() * 1000.0).await;
        self.connection = Some(Connection { playwright, browser, page: page.clone() });

        for page in earlier {
            page.close().await?;
        }

        if let Some(url) = resumed {
            self.navigate(&page, &url).await?;
        }

        Ok(page)
    }

    async fn navigate(&self, page: &Page, url: &str) -> Outcome<()> {
        check(url)?;

        let limit = self.browser.settings.navigation_timeout();
        let options = GotoOptions::new().wait_until(WaitUntil::DomContentLoaded).timeout(limit);
        page.goto(url, options).await?;
        Ok(())
    }

    async fn settle(&mut self, page: &Page) -> Outcome<PageDetail> {
        let loaded = page.wait_for_load_state(Some(WaitUntil::DomContentLoaded));
        timeout(self.browser.settings.action_timeout(), loaded).await.ok();
        self.describe(page).await
    }

    async fn describe(&mut self, page: &Page) -> Outcome<PageDetail> {
        leave_private_page(page).await?;
        let url = page.url();

        if url != BLANK && self.visited.last() != Some(&url) {
            self.visited.push(url);
        }

        let limit = self.browser.settings.snapshot_limit;
        let snapshot = page.aria_snapshot(AriaSnapshotOptions::default().mode(AriaSnapshotMode::Ai)).await?;
        let title = page.title().await?;
        leave_private_page(page).await?;
        let end = snapshot.char_indices().nth(limit).map(|(index, _)| index);

        Ok(PageDetail {
            url: page.url(),
            title,
            snapshot: snapshot[..end.unwrap_or(snapshot.len())].to_owned(),
            truncated: end.is_some(),
        })
    }
}

fn check(address: &str) -> Outcome<()> {
    match Url::parse(address) {
        Ok(url) if is_public_page(&url) => Ok(()),
        _ => Err(BrowserError::NotPublic { address: address.to_owned() }),
    }
}

fn check_embedded(address: &str) -> Outcome<()> {
    match Url::parse(address) {
        Ok(url) if !INLINE_SCHEMES.contains(&url.scheme()) => check(address),
        _ => Ok(()),
    }
}

async fn leave_private_page(page: &Page) -> Outcome<()> {
    let address = page.url();
    let shown = if address == BLANK { Ok(()) } else { check(&address) };
    let mut frames = page.main_frame().await?.child_frames();
    let mut embedded = Vec::new();

    while let Some(frame) = frames.pop() {
        if !frame.is_detached() {
            frames.extend(frame.child_frames());
            embedded.push(frame.url());
        }
    }

    if let Err(refused) = shown.and_then(|()| embedded.iter().try_for_each(|address| check_embedded(address)))
    {
        page.goto(BLANK, None).await?;
        return Err(refused);
    }

    Ok(())
}

async fn find(page: &Page, reference: &str) -> Outcome<Locator> {
    let element = page.get_by_ref(reference);

    match element.count().await? {
        0 => Err(BrowserError::NoElement { reference: reference.to_owned() }),
        _ => Ok(element),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_opens_only_public_pages() {
        for address in ["file:///etc/passwd", "http://169.254.169.254/", "http://localhost/", "nonsense"] {
            assert!(matches!(check(address), Err(BrowserError::NotPublic { .. })), "{address}");
        }

        assert!(check("https://example.com/").is_ok());
        assert!(check_embedded("http://169.254.169.254/").is_err());
        assert!(check_embedded("file:///etc/passwd").is_err());

        for address in ["about:srcdoc", "chrome-error://chromewebdata/", "https://example.com/", ""] {
            assert!(check_embedded(address).is_ok(), "{address}");
        }
    }
}
