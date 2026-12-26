use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_protocol::{
    BrowserAction, BrowserInput, BrowserPage, BrowserState, BrowserTab, History, LONGEST_TITLE,
    MOST_DOWNLOADS, MOST_TABS, PointerAction, is_frame, shortened,
};
use tokio::process::Child;
use tokio::sync::{Mutex as Turn, mpsc, watch};
use tokio::time::{Instant, interval, sleep, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use url::Url;

use crate::browser::BrowserError;
use crate::browser::keyboard::Key;
use crate::browser::launch::{Kept, Launched, launch, prepare_profile};
use crate::browser::pipe::{Notification, Pipe};

type Result<T = (), E = BrowserError> = std::result::Result<T, E>;

const SCRIPT: &str = include_str!("page.js");
const WORLD: &str = "tanuki";
const BLANK: &str = "about:blank";
const DOWNLOADS: &str = "downloads";
const USUAL_SCREEN: (u32, u32) = (1280, 800);
const NARROW_SCREEN: u32 = 700;
const QUALITY: u8 = 60;
const LOOK_QUALITY: u8 = 75;
const PAGE_LENGTH: usize = 20_000;
const LONGEST_KEYED: usize = 200;
const SCRIPT_LIMIT_MILLISECONDS: u32 = 5_000;
const FRAME_PAUSE: Duration = Duration::from_millis(80);
const KEEP_PAUSE: Duration = Duration::from_secs(20);
const START_LIMIT: Duration = Duration::from_secs(20);
const REACTION: Duration = Duration::from_millis(350);
const SETTLE_PAUSE: Duration = Duration::from_millis(150);
const SETTLE_LIMIT: Duration = Duration::from_secs(12);

struct Tab {
    id: u32,
    target: String,
    session: String,
    opener: Option<String>,
    title: String,
    address: String,
    dialog: Option<String>,
    loading: bool,
}

#[derive(Default)]
struct Tabs {
    all: Vec<Tab>,
    active: Option<u32>,
}

#[derive(Clone)]
struct Place {
    target: String,
    session: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    target_id: String,
    #[serde(rename = "type")]
    kind: String,
    title: String,
    url: String,
    opener_id: Option<String>,
}

#[derive(Deserialize)]
struct Reading {
    text: String,
    next: Option<usize>,
    numbered: u32,
}

#[derive(Clone, Copy, Deserialize)]
struct Spot {
    x: f64,
    y: f64,
}

pub struct Session {
    pub ended: CancellationToken,
    closing: CancellationToken,
    pipe: Pipe,
    profile: PathBuf,
    tabs: Mutex<Tabs>,
    last_tab: AtomicU32,
    last_number: AtomicU32,
    downloads: Mutex<Vec<String>>,
    screen: Mutex<(u32, u32)>,
    pressed: Mutex<bool>,
    state: watch::Sender<BrowserState>,
    frames: watch::Sender<Option<Bytes>>,
    casting: Turn<Option<String>>,
    used: Mutex<Instant>,
}

impl Session {
    pub async fn start(program: &Path, home: &Path) -> Result<Arc<Self>> {
        let profile = prepare_profile(home)?;
        let kept = Kept::read(&profile);
        let Launched { process, pipe, notifications } = launch(program, home, &profile, USUAL_SCREEN)?;

        let session = Arc::new(Self {
            ended: CancellationToken::new(),
            closing: CancellationToken::new(),
            pipe,
            profile,
            tabs: Mutex::default(),
            last_tab: AtomicU32::new(0),
            last_number: AtomicU32::new(1),
            downloads: Mutex::default(),
            screen: Mutex::new(USUAL_SCREEN),
            pressed: Mutex::default(),
            state: watch::Sender::default(),
            frames: watch::Sender::default(),
            casting: Turn::default(),
            used: Mutex::new(Instant::now()),
        });
        tokio::spawn(session.clone().follow(notifications, process));

        let opened = session.open_first(kept, &home.join(DOWNLOADS)).await;
        if opened.is_err() {
            session.ended.cancel();
        }
        opened?;

        tokio::spawn(session.clone().keep());
        info!("the browser started");
        Ok(session)
    }

    pub fn touch(&self) {
        *lock(&self.used) = Instant::now();
    }

    pub fn quiet(&self) -> Duration {
        lock(&self.used).elapsed()
    }

    async fn open_first(&self, kept: Kept, downloads: &Path) -> Result {
        self.command("Target.setDiscoverTargets", json!({ "discover": true })).await?;
        let attach = json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true });
        self.command("Target.setAutoAttach", attach).await?;
        let allow = json!({ "behavior": "allow", "downloadPath": downloads, "eventsEnabled": true });
        self.command("Browser.setDownloadBehavior", allow).await?;

        for cookie in kept.cookies {
            self.command("Storage.setCookies", json!({ "cookies": [cookie] })).await.ok();
        }

        self.open_tab(kept.address.filter(|address| is_page(address)).as_deref().unwrap_or(BLANK)).await
    }

    async fn open_tab(&self, address: &str) -> Result {
        let mut state = self.state.subscribe();
        self.command("Target.createTarget", json!({ "url": address })).await?;
        let opened = timeout(START_LIMIT, state.wait_for(|state| !state.tabs.is_empty())).await;
        opened.map_err(|_| BrowserError::Silent)?.map_err(|_| BrowserError::Closed)?;
        Ok(())
    }

    async fn command(&self, method: &str, parameters: Value) -> Result<Value> {
        self.pipe.call(None, method, parameters).await
    }

    async fn on(&self, place: &Place, method: &str, parameters: Value) -> Result<Value> {
        self.pipe.call(Some(&place.session), method, parameters).await
    }

    async fn follow(
        self: Arc<Self>,
        mut notifications: mpsc::UnboundedReceiver<Notification>,
        mut process: Child,
    ) {
        loop {
            tokio::select! {
                notification = notifications.recv() => match notification {
                    Some(notification) => self.notice(notification),
                    None => break,
                },
                () = self.ended.cancelled() => break,
            }
        }

        self.ended.cancel();
        process.kill().await.ok();
        info!("the browser stopped");
    }

    fn notice(self: &Arc<Self>, notification: Notification) {
        let Notification { method, mut parameters, session } = notification;
        let session = session.unwrap_or_default();

        match method.as_str() {
            "Target.attachedToTarget" => {
                let attached = parameters["sessionId"].as_str().unwrap_or_default().to_owned();
                if let Ok(target) = serde_json::from_value::<Target>(parameters["targetInfo"].take()) {
                    self.add_tab(target, attached);
                }
            }
            "Target.detachedFromTarget" => {
                if let Some(detached) = parameters["sessionId"].as_str() {
                    self.remove_tab(detached);
                }
            }
            "Target.targetInfoChanged" => {
                if let Ok(target) = serde_json::from_value::<Target>(parameters["targetInfo"].take()) {
                    self.change(|tabs| {
                        for tab in tabs.all.iter_mut().filter(|tab| tab.target == target.target_id) {
                            tab.title.clone_from(&target.title);
                            tab.address.clone_from(&target.url);
                        }
                    });
                }
            }
            "Page.frameStartedLoading" | "Page.frameStoppedLoading" => {
                let loading = method == "Page.frameStartedLoading";
                self.change_tab(&session, |tab| {
                    if parameters["frameId"] == tab.target.as_str() {
                        tab.loading = loading;
                    }
                });
                if !loading {
                    let browser = self.clone();
                    tokio::spawn(async move { browser.refresh_title(&session).await });
                }
            }
            "Page.javascriptDialogOpening" => {
                let text = shortened(parameters["message"].as_str().unwrap_or_default(), LONGEST_TITLE);
                self.change_tab(&session, |tab| tab.dialog = Some(text));
            }
            "Page.javascriptDialogClosed" => self.change_tab(&session, |tab| tab.dialog = None),
            "Page.screencastFrame" => self.show_frame(session, &parameters),
            "Browser.downloadProgress" if parameters["state"] == "completed" => {
                let path = parameters["filePath"].as_str().map(Path::new);
                if let Some(name) = path.and_then(Path::file_name) {
                    let mut downloads = lock(&self.downloads);
                    downloads.push(format!("{DOWNLOADS}/{}", name.to_string_lossy()));
                    let extra = downloads.len().saturating_sub(MOST_DOWNLOADS);
                    downloads.drain(..extra);
                }
            }
            "Browser.downloadProgress" if parameters["state"] == "inProgress" => self.touch(),
            _ => {}
        }
    }

    async fn refresh_title(&self, session: &str) {
        let Ok(mut found) = self.pipe.call(Some(session), "Target.getTargetInfo", json!({})).await else {
            return;
        };

        if let Ok(target) = serde_json::from_value::<Target>(found["targetInfo"].take()) {
            self.change_tab(session, |tab| {
                tab.title = target.title;
                tab.address = target.url;
            });
        }
    }

    fn show_frame(self: &Arc<Self>, session: String, frame: &Value) {
        if let Some(image) = frame["data"].as_str().and_then(|data| BASE64_STANDARD.decode(data).ok())
            && is_frame(&image)
        {
            self.frames.send_replace(Some(image.into()));
        }

        let (browser, acknowledged) = (self.clone(), json!({ "sessionId": frame["sessionId"] }));
        tokio::spawn(async move {
            sleep(FRAME_PAUSE).await;
            browser.pipe.tell(Some(&session), "Page.screencastFrameAck", acknowledged).await.ok();
        });
    }

    fn add_tab(self: &Arc<Self>, target: Target, session: String) {
        if target.kind != "page" {
            return;
        }

        let id = self.last_tab.fetch_add(1, Ordering::Relaxed) + 1;
        let place = Place { target: target.target_id.clone(), session: session.clone() };
        let browser = self.clone();
        tokio::spawn(async move {
            if let Err(error) = browser.prepare(&place).await {
                warn!(%error, "a tab couldn't be prepared");
            }
        });

        let excess = self.change(|tabs| {
            tabs.all.push(Tab {
                id,
                target: target.target_id,
                session,
                opener: target.opener_id,
                title: target.title,
                address: target.url,
                dialog: None,
                loading: false,
            });
            tabs.active = Some(id);
            (tabs.all.len() > MOST_TABS).then(|| tabs.all[0].target.clone())
        });

        if let Some(oldest) = excess {
            let browser = self.clone();
            tokio::spawn(async move {
                browser.command("Target.closeTarget", json!({ "targetId": oldest })).await.ok();
            });
        }
    }

    async fn prepare(&self, place: &Place) -> Result {
        self.on(place, "Page.enable", json!({})).await?;
        self.fit(place).await?;
        self.cast().await
    }

    async fn fit(&self, place: &Place) -> Result {
        let (width, height) = *lock(&self.screen);
        let scale = if width < NARROW_SCREEN { 2 } else { 1 };
        let metrics =
            json!({ "width": width, "height": height, "deviceScaleFactor": scale, "mobile": false });
        self.on(place, "Emulation.setDeviceMetricsOverride", metrics).await?;
        Ok(())
    }

    fn remove_tab(self: &Arc<Self>, session: &str) {
        let empty = self.change(|tabs| {
            let Some(index) = tabs.all.iter().position(|tab| tab.session == session) else { return false };
            let closed = tabs.all.remove(index);

            if tabs.active == Some(closed.id) {
                let opener = tabs.all.iter().find(|tab| Some(&tab.target) == closed.opener.as_ref());
                tabs.active = opener.or(tabs.all.last()).map(|tab| tab.id);
            }
            tabs.all.is_empty()
        });

        if self.closing.is_cancelled() {
            return;
        }

        let browser = self.clone();
        tokio::spawn(async move {
            let shown = if empty { browser.open_tab(BLANK).await } else { browser.cast().await };
            if let Err(error) = shown {
                warn!(%error, "no other tab could be shown");
            }
        });
    }

    fn change_tab(&self, session: &str, change: impl FnOnce(&mut Tab)) {
        self.change(|tabs| {
            if let Some(tab) = tabs.all.iter_mut().find(|tab| tab.session == session) {
                change(tab);
            }
        });
    }

    fn change<T>(&self, change: impl FnOnce(&mut Tabs) -> T) -> T {
        let mut tabs = lock(&self.tabs);
        let changed = change(&mut tabs);
        let active = tabs.all.iter().find(|tab| Some(tab.id) == tabs.active);
        let (width, height) = *lock(&self.screen);
        let state = BrowserState {
            dialog: active.and_then(|tab| tab.dialog.clone()),
            loading: active.is_some_and(|tab| tab.loading),
            tabs: tabs.all.iter().map(|tab| tab.shown(tabs.active)).collect(),
            width,
            height,
        };
        self.state.send_replace(state.bounded());
        changed
    }

    fn active(&self) -> Result<Place> {
        let tabs = lock(&self.tabs);
        let active = tabs.all.iter().find(|tab| Some(tab.id) == tabs.active).ok_or(BrowserError::Closed)?;
        Ok(Place { target: active.target.clone(), session: active.session.clone() })
    }

    fn has_dialog(&self) -> bool {
        self.state.borrow().dialog.is_some()
    }

    pub fn watch(&self) -> (watch::Receiver<BrowserState>, watch::Receiver<Option<Bytes>>) {
        let (mut state, mut frames) = (self.state.subscribe(), self.frames.subscribe());
        state.mark_changed();
        frames.mark_changed();
        (state, frames)
    }

    pub async fn cast(&self) -> Result {
        let mut casting = self.casting.lock().await;
        let wanted = if self.frames.receiver_count() > 0 { Some(self.active()?) } else { None };

        if *casting == wanted.as_ref().map(|place| place.session.clone()) {
            return Ok(());
        }

        if let Some(previous) = casting.take() {
            self.pipe.call(Some(&previous), "Page.stopScreencast", json!({})).await.ok();
            self.frames.send_replace(None);
        }

        if let Some(place) = wanted {
            self.on(&place, "Page.bringToFront", json!({})).await?;
            self.on(&place, "Page.startScreencast", json!({ "format": "jpeg", "quality": QUALITY })).await?;
            *casting = Some(place.session);
        }

        Ok(())
    }

    pub async fn resize(&self, screen: Option<(u32, u32)>) -> Result {
        let screen = screen.unwrap_or(USUAL_SCREEN);
        if std::mem::replace(&mut *lock(&self.screen), screen) == screen {
            return Ok(());
        }

        self.change(|_| ());
        let places: Vec<_> = {
            let tabs = lock(&self.tabs);
            tabs.all
                .iter()
                .map(|tab| Place { target: tab.target.clone(), session: tab.session.clone() })
                .collect()
        };
        for place in places {
            self.fit(&place).await?;
        }

        Ok(())
    }

    pub async fn act(&self, action: BrowserAction) -> Result<BrowserPage> {
        let mut from = 0;
        let answers_dialog = matches!(&action, BrowserAction::Press { .. } | BrowserAction::Tab { .. });

        if self.has_dialog() && !answers_dialog {
            return self.report(0).await;
        }

        match action {
            BrowserAction::Open { address } => self.open(&address).await?,
            BrowserAction::Read { from: wanted } => from = wanted,
            BrowserAction::Look {} => return self.look().await,
            BrowserAction::Click { element } => {
                let spot = self.locate(element).await?;
                self.click(spot).await?;
            }
            BrowserAction::ClickAt { x, y } => self.click(Spot { x, y }).await?,
            BrowserAction::Type { element, text, submit } => self.fill(element, &text, submit).await?,
            BrowserAction::Press { key } => self.press(&key).await?,
            BrowserAction::Scroll { pages } => self.scroll(pages).await?,
            BrowserAction::Tab { tab, close } => self.switch(tab, close).await?,
        }

        self.settle().await;
        self.report(from).await
    }

    async fn open(&self, address: &str) -> Result {
        if !is_page(address) {
            return Err(BrowserError::Page("The address must start with http:// or https://".to_owned()));
        }

        let answer = self.on(&self.active()?, "Page.navigate", json!({ "url": address })).await?;
        match answer["errorText"].as_str() {
            Some(reason) if answer["isDownload"] != true => {
                Err(BrowserError::Page(format!("The page couldn't be opened: {reason}")))
            }
            _ => Ok(()),
        }
    }

    async fn look(&self) -> Result<BrowserPage> {
        let format = json!({ "format": "jpeg", "quality": LOOK_QUALITY });
        let shot = self.on(&self.active()?, "Page.captureScreenshot", format).await?;
        let picture = shot["data"].as_str().map(str::to_owned);
        Ok(BrowserPage { picture, ..self.summary() })
    }

    async fn locate(&self, element: u32) -> Result<Spot> {
        let spot: Option<Spot> = self.run(&format!("locate({element})")).await?;
        spot.ok_or_else(|| BrowserError::Page(gone(element)))
    }

    async fn click(&self, spot: Spot) -> Result {
        let place = self.active()?;
        let event = |kind: &str, buttons: u8| {
            json!({
                "type": kind, "x": spot.x, "y": spot.y, "button": "left", "buttons": buttons, "clickCount": 1,
            })
        };
        self.pipe.tell(Some(&place.session), "Input.dispatchMouseEvent", event("mouseMoved", 0)).await?;
        self.pipe.tell(Some(&place.session), "Input.dispatchMouseEvent", event("mousePressed", 1)).await?;
        self.pipe.tell(Some(&place.session), "Input.dispatchMouseEvent", event("mouseReleased", 0)).await
    }

    async fn fill(&self, element: u32, text: &str, submit: bool) -> Result {
        self.locate(element).await?;
        let outcome: String = self.run(&format!("choose({element}, {})", json!(text))).await?;

        match outcome.as_str() {
            "ready" if text.is_empty() => self.press("Delete").await?,
            "ready" => self.enter(text).await?,
            "chosen" => {}
            "missing" => {
                return Err(BrowserError::Page(
                    "The list has no such option. Read the page again".to_owned(),
                ));
            }
            "fixed" => return Err(BrowserError::Page(format!("Nothing can be typed in [{element}]"))),
            _ => return Err(BrowserError::Page(gone(element))),
        }

        if submit { self.press("Enter").await } else { Ok(()) }
    }

    async fn enter(&self, text: &str) -> Result {
        let place = self.active()?;

        if text.chars().count() > LONGEST_KEYED {
            return self.pipe.tell(Some(&place.session), "Input.insertText", json!({ "text": text })).await;
        }

        for letter in text.chars() {
            self.strike(&place, &Key::letter(letter)).await?;
        }
        Ok(())
    }

    async fn strike(&self, place: &Place, key: &Key) -> Result {
        for event in key.events() {
            self.pipe.tell(Some(&place.session), "Input.dispatchKeyEvent", event).await?;
        }

        Ok(())
    }

    async fn press(&self, name: &str) -> Result {
        let key = Key::parse(name).ok_or_else(|| {
            BrowserError::Page(format!("{name:?} isn't a key. Use names such as Enter, Tab or Control+A"))
        })?;

        if self.has_dialog() { self.answer(name).await } else { self.strike(&self.active()?, &key).await }
    }

    async fn answer(&self, key: &str) -> Result {
        let accept = match key {
            "Enter" => true,
            "Escape" => false,
            _ => return Ok(()),
        };
        let place = self.active()?;
        self.pipe.tell(Some(&place.session), "Page.handleJavaScriptDialog", json!({ "accept": accept })).await
    }

    async fn scroll(&self, pages: f64) -> Result {
        let (width, height) = *lock(&self.screen);
        let wheel = json!({
            "type": "mouseWheel",
            "x": width / 2,
            "y": height / 2,
            "deltaX": 0,
            "deltaY": pages.clamp(-20.0, 20.0) * f64::from(height) * 0.9,
        });
        self.on(&self.active()?, "Input.dispatchMouseEvent", wheel).await?;
        Ok(())
    }

    async fn switch(&self, tab: u32, close: bool) -> Result {
        let target = {
            let tabs = lock(&self.tabs);
            tabs.all.iter().find(|known| known.id == tab).map(|known| known.target.clone())
        };
        let target = target.ok_or_else(|| BrowserError::Page(format!("There is no tab {tab}")))?;

        if close {
            self.command("Target.closeTarget", json!({ "targetId": target })).await?;
            return Ok(());
        }

        self.change(|tabs| tabs.active = Some(tab));
        self.cast().await
    }

    async fn settle(&self) {
        let deadline = Instant::now() + SETTLE_LIMIT;
        sleep(REACTION).await;

        while Instant::now() < deadline && !self.has_dialog() {
            if !self.state.borrow().loading
                && self.evaluate("document.readyState").await.is_ok_and(|state| state == "complete")
            {
                return;
            }
            sleep(SETTLE_PAUSE).await;
        }
    }

    async fn report(&self, from: usize) -> Result<BrowserPage> {
        let mut page = self.summary();
        if page.dialog.is_some() {
            return Ok(page);
        }

        let first = self.last_number.load(Ordering::Relaxed);
        let reading: Reading = self.run(&format!("read({first}, {from}, {PAGE_LENGTH})")).await?;
        self.last_number.fetch_max(reading.numbered, Ordering::Relaxed);
        page.text = reading.text;
        page.next = reading.next;
        page.downloads = std::mem::take(&mut *lock(&self.downloads));
        Ok(page)
    }

    fn summary(&self) -> BrowserPage {
        let state = self.state.borrow();
        BrowserPage { tabs: state.tabs.clone(), dialog: state.dialog.clone(), ..BrowserPage::default() }
    }

    async fn run<T: for<'de> Deserialize<'de>>(&self, call: &str) -> Result<T> {
        let value = self.evaluate(&format!("{}.{call}", SCRIPT.trim_end())).await?;
        serde_json::from_value(value).map_err(|_| BrowserError::Page("The page couldn't be read".to_owned()))
    }

    async fn evaluate(&self, expression: &str) -> Result<Value> {
        let place = self.active()?;
        let world = json!({ "frameId": place.target, "worldName": WORLD });
        let world = self.on(&place, "Page.createIsolatedWorld", world).await?;
        let script = json!({
            "expression": expression,
            "contextId": world["executionContextId"],
            "returnByValue": true,
            "timeout": SCRIPT_LIMIT_MILLISECONDS,
        });
        let mut answer = self.on(&place, "Runtime.evaluate", script).await?;

        if answer.get("exceptionDetails").is_some() {
            return Err(BrowserError::Page("The page couldn't be read".to_owned()));
        }
        Ok(answer["result"]["value"].take())
    }

    pub async fn input(&self, input: BrowserInput) -> Result {
        let place = self.active()?;

        match &input {
            BrowserInput::Pointer { .. } => self.point(&place, &input).await,
            BrowserInput::Key { key, .. } if self.has_dialog() => self.answer(key).await,
            BrowserInput::Key { .. } => match Key::pressed(&input) {
                Some(key) => self.strike(&place, &key).await,
                None => Ok(()),
            },
            BrowserInput::Text { text } => self.enter(text).await,
            BrowserInput::Open { address } if is_page(address) => {
                self.pipe.tell(Some(&place.session), "Page.navigate", json!({ "url": address })).await
            }
            BrowserInput::Go { to: History::Reload } => {
                self.pipe.tell(Some(&place.session), "Page.reload", json!({})).await
            }
            BrowserInput::Go { to } => self.travel(&place, *to).await,
            BrowserInput::Tab { tab, close } => match self.switch(*tab, *close).await {
                Err(BrowserError::Page(_)) => Ok(()),
                switched => switched,
            },
            BrowserInput::Open { .. } | BrowserInput::Take { .. } | BrowserInput::Return {} => Ok(()),
        }
    }

    async fn travel(&self, place: &Place, to: History) -> Result {
        let history = self.on(place, "Page.getNavigationHistory", json!({})).await?;
        let current = history["currentIndex"].as_u64().unwrap_or_default();
        let wanted = if to == History::Back { current.checked_sub(1) } else { Some(current + 1) };
        let entry = wanted
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| history["entries"].get(index))
            .map(|entry| json!({ "entryId": entry["id"] }));

        match entry {
            Some(entry) => self.pipe.tell(Some(&place.session), "Page.navigateToHistoryEntry", entry).await,
            None => Ok(()),
        }
    }

    async fn point(&self, place: &Place, input: &BrowserInput) -> Result {
        let BrowserInput::Pointer { action, x, y, clicks, right, across, down } = input else {
            return Ok(());
        };
        let (width, height) = *lock(&self.screen);
        let held = {
            let mut pressed = lock(&self.pressed);
            match action {
                PointerAction::Down => *pressed = true,
                PointerAction::Up => *pressed = false,
                PointerAction::Move | PointerAction::Scroll => {}
            }
            *pressed
        };

        let kind = match action {
            PointerAction::Move => "mouseMoved",
            PointerAction::Down => "mousePressed",
            PointerAction::Up => "mouseReleased",
            PointerAction::Scroll => "mouseWheel",
        };
        let button = match action {
            PointerAction::Scroll => "none",
            PointerAction::Move if !held => "none",
            _ if *right => "right",
            _ => "left",
        };
        let event = json!({
            "type": kind,
            "x": x * f64::from(width),
            "y": y * f64::from(height),
            "button": button,
            "buttons": if !held { 0 } else if *right { 2 } else { 1 },
            "clickCount": clicks,
            "deltaX": across,
            "deltaY": down,
        });
        self.pipe.tell(Some(&place.session), "Input.dispatchMouseEvent", event).await
    }

    async fn keep(self: Arc<Self>) {
        let mut ticks = interval(KEEP_PAUSE);

        loop {
            tokio::select! {
                _ = ticks.tick() => {}
                () = self.ended.cancelled() => return,
            }
            if let Err(error) = self.save().await {
                warn!(%error, "the browser's session cookies couldn't be saved");
            }
        }
    }

    async fn save(&self) -> Result {
        let address = {
            let tabs = lock(&self.tabs);
            let active = tabs.all.iter().find(|tab| Some(tab.id) == tabs.active);
            active.map(|tab| tab.address.clone()).filter(|address| is_page(address))
        };
        let answer = self.command("Storage.getCookies", json!({})).await?;
        Kept::with_cookies(address, &answer["cookies"]).write(&self.profile)?;
        Ok(())
    }

    pub async fn close(&self) {
        if let Err(error) = self.save().await {
            warn!(%error, "the browser's session cookies couldn't be saved");
        }

        self.closing.cancel();
        self.pipe.tell(None, "Browser.close", json!({})).await.ok();
        self.ended.cancelled().await;
    }
}

impl Tab {
    fn shown(&self, active: Option<u32>) -> BrowserTab {
        BrowserTab {
            id: self.id,
            title: self.title.clone(),
            address: self.address.clone(),
            active: Some(self.id) == active,
        }
    }
}

fn gone(element: u32) -> String {
    format!("[{element}] is no longer on the page or can't be seen. Read the page again")
}

fn is_page(address: &str) -> bool {
    Url::parse(address).is_ok_and(|address| matches!(address.scheme(), "http" | "https"))
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
