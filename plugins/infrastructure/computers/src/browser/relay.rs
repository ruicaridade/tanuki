use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use bytes::Bytes;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::{BrowserInput, BrowserState, ComputerReadiness, IsolationPolicy, is_frame};
use tanuki::services::Models;
use tanuki::tracing::warn;
use tokio::sync::{Mutex, watch};
use tokio::time::{Instant, interval, sleep, timeout};
use tokio_tungstenite::tungstenite::Message as Sent;

use crate::browser::control::ControlService;
use crate::browser::models::{HelpState, Viewer};
use crate::browser::schema::{Ending, Holder, ViewerUpdate};
use crate::errors::ComputerError;
use crate::fleet::Fleet;
use crate::line::{Line, View};
use crate::models::ComputerState;
use crate::service::ComputerService;

const WAKE_LIMIT: Duration = Duration::from_secs(300);
const WAKE_PAUSE: Duration = Duration::from_secs(1);
const SEND_LIMIT: Duration = Duration::from_secs(10);
const CHECK_PAUSE: Duration = Duration::from_secs(5);
const FRAME_PAUSE: Duration = Duration::from_millis(40);
const IDLE_LIMIT: Duration = Duration::from_secs(300);
const PULSE: Duration = Duration::from_secs(30);
const SILENCE_LIMIT: Duration = Duration::from_secs(90);
const VIEW_LIMIT: Duration = Duration::from_secs(3600);

type Client = SplitSink<WebSocket, Message>;
type Inputs = SplitStream<WebSocket>;
type Hand = Mutex<SplitSink<View, Sent>>;

pub struct Relay {
    context: Arc<Context>,
    viewer: Viewer,
    holder: watch::Sender<Holder>,
    used: watch::Sender<Instant>,
}

impl Relay {
    pub fn new(context: Arc<Context>, viewer: Viewer) -> Self {
        Self { context, viewer, holder: watch::Sender::default(), used: watch::Sender::new(Instant::now()) }
    }

    fn scope(&self) -> Scope {
        Scope::open(self.context.container.clone(), None)
    }

    pub async fn run(self, socket: WebSocket) {
        let (mut client, mut inputs) = socket.split();
        let shown = timeout(VIEW_LIMIT, self.show(&mut client, &mut inputs)).await;

        let reason = shown.unwrap_or(Ok(Ending::TimeUp)).unwrap_or_else(|error| {
            warn!(%error, bot_id = %self.viewer.bot_id, "the browser couldn't be shown");
            Ending::Lost
        });
        if let Err(error) = self.leave(reason).await {
            warn!(%error, bot_id = %self.viewer.bot_id, "a viewer couldn't be forgotten");
        }

        send(&mut client, &ViewerUpdate::Ended { reason }).await;
        timeout(SEND_LIMIT, client.close()).await.ok();
    }

    async fn leave(&self, reason: Ending) -> Result {
        let scope = self.scope();
        let control = scope.get::<ControlService>().await?;

        if matches!(reason, Ending::Refused | Ending::TimeUp) {
            control.give_back(self.viewer, HelpState::Left).await?;
        }
        control.forget_viewer(self.viewer).await?;
        scope.get::<ComputerService>().await?.release(self.viewer.id).await?;
        scope.db().commit().await
    }

    async fn show(&self, client: &mut Client, inputs: &mut Inputs) -> Result<Ending> {
        let opened = tokio::select! {
            opened = self.open(client) => opened?,
            () = leaves(inputs) => return Ok(Ending::Closed),
        };
        let line = match opened {
            Ok(line) => line,
            Err(ending) => return Ok(ending),
        };

        let (hand, screen) = line.view().await?.split();
        let hand = Mutex::new(hand);
        let (states, frames) = (watch::Sender::new(None), watch::Sender::new(None));
        let (shown_states, shown_frames) = (states.subscribe(), frames.subscribe());

        tokio::select! {
            () = receive(screen, states, frames) => Ok(Ending::Lost),
            () = self.forward(client, shown_states, shown_frames) => Ok(Ending::Closed),
            () = beat(&hand) => Ok(Ending::Lost),
            obeyed = self.obey(inputs, &hand) => obeyed.map(|()| Ending::Closed),
            checked = self.check(&hand) => checked.map(|()| Ending::Refused),
        }
    }

    async fn open(&self, client: &mut Client) -> Result<std::result::Result<Line, Ending>> {
        let deadline = Instant::now() + WAKE_LIMIT;
        let mut shown = None;

        while Instant::now() < deadline {
            let scope = self.scope();
            let control = scope.get::<ControlService>().await?;
            let computers = scope.get::<ComputerService>().await?;
            let renewed = control.renew(self.viewer).await?;
            let bot = control.find_owned(self.viewer).await?;

            let (Some(bot), Some(_)) = (bot, renewed) else { return Ok(Err(Ending::Refused)) };

            let policy = self.policy(&scope, &bot).await?;
            let wanted = ComputerUse { bot_id: bot.id, turn_id: self.viewer.id, policy };
            let readiness = computers.wake(&wanted).await?;
            let computer = computers.get(bot.id).await?;
            scope.db().commit().await?;

            match readiness {
                ComputerReadiness::Ready => {
                    return Ok(Ok(scope.get::<Fleet>().await?.line(&computer).await?));
                }
                ComputerReadiness::Refused { .. } => return Ok(Err(Ending::Unavailable)),
                ComputerReadiness::Starting | ComputerReadiness::Waiting => {}
            }

            if shown != Some(computer.state) {
                shown = Some(computer.state);
                send(client, &ViewerUpdate::Waking { state: computer.state }).await;
            }
            sleep(WAKE_PAUSE).await;
        }

        Ok(Err(Ending::Unavailable))
    }

    async fn policy(&self, scope: &Scope, bot: &Bot) -> Result<IsolationPolicy> {
        let computers = scope.get::<ComputerService>().await?;
        if let Some(awake) = computers.find_in(bot.id, ComputerState::Awake).await? {
            return Ok(awake.policy.0);
        }

        let catalog = scope.get::<dyn Models>().await?.catalog().await?;
        let minimum = catalog.find(&bot.model_id).map(|model| model.runtime().minimum());
        Ok(minimum.unwrap_or_default().and(bot.config.isolation))
    }

    async fn forward(
        &self,
        client: &mut Client,
        mut states: watch::Receiver<Option<BrowserState>>,
        mut frames: watch::Receiver<Option<Bytes>>,
    ) {
        let mut holder = self.holder.subscribe();
        holder.mark_changed();

        loop {
            let sent = tokio::select! {
                biased;
                Ok(()) = holder.changed() => {
                    let holder = *holder.borrow_and_update();
                    send(client, &ViewerUpdate::Control { holder }).await
                }
                Ok(()) = states.changed() => {
                    let state = states.borrow_and_update().clone();
                    send(client, &ViewerUpdate::Screen(state.unwrap_or_default())).await
                }
                Ok(()) = frames.changed() => {
                    let frame = frames.borrow_and_update().clone().unwrap_or_default();
                    deliver(client, Message::Binary(frame)).await
                }
                else => return,
            };

            if !sent {
                return;
            }
        }
    }

    async fn obey(&self, inputs: &mut Inputs, hand: &Hand) -> Result {
        while let Some(Ok(message)) = inputs.next().await {
            let Message::Text(text) = message else { continue };
            let Ok(input) = serde_json::from_str::<BrowserInput>(&text) else { continue };
            if !input.is_sound() {
                continue;
            }
            self.used.send_replace(Instant::now());

            let allowed = match input {
                BrowserInput::Take { .. } => self.take().await?,
                BrowserInput::Return {} => {
                    self.give_back(hand, HelpState::HandedBack).await?;
                    false
                }
                _ => *self.holder.borrow() == Holder::You,
            };
            if allowed {
                pass(hand, &input).await?;
            }
        }

        Ok(())
    }

    async fn take(&self) -> Result<bool> {
        let scope = self.scope();
        let taken = scope.get::<ControlService>().await?.take(self.viewer).await?;
        scope.db().commit().await?;

        self.holder.send_replace(if taken { Holder::You } else { Holder::SomeoneElse });
        Ok(taken)
    }

    async fn give_back(&self, hand: &Hand, outcome: HelpState) -> Result {
        pass(hand, &BrowserInput::Return {}).await?;

        let scope = self.scope();
        scope.get::<ControlService>().await?.give_back(self.viewer, outcome).await?;
        scope.db().commit().await?;

        self.holder.send_replace(Holder::Nobody);
        Ok(())
    }

    async fn check(&self, hand: &Hand) -> Result {
        let mut pause = interval(CHECK_PAUSE);

        loop {
            pause.tick().await;
            let idle = self.used.borrow().elapsed() > IDLE_LIMIT;
            if idle && *self.holder.borrow() == Holder::You {
                self.give_back(hand, HelpState::Left).await?;
            }

            let scope = self.scope();
            let holder = scope.get::<ControlService>().await?.renew(self.viewer).await?;
            scope.get::<ComputerService>().await?.keep(self.viewer.id).await?;
            scope.db().commit().await?;

            let Some(holder) = holder else { return Ok(()) };
            self.holder.send_if_modified(|known| std::mem::replace(known, holder) != holder);
        }
    }
}

async fn receive(
    mut screen: SplitStream<View>,
    states: watch::Sender<Option<BrowserState>>,
    frames: watch::Sender<Option<Bytes>>,
) {
    while let Ok(Some(Ok(message))) = timeout(SILENCE_LIMIT, screen.next()).await {
        match message {
            Sent::Binary(frame) if is_frame(&frame) => {
                frames.send_replace(Some(frame));
                sleep(FRAME_PAUSE).await;
            }
            Sent::Text(state) => {
                if let Ok(state) = serde_json::from_str::<BrowserState>(&state) {
                    states.send_replace(Some(state.bounded()));
                }
            }
            _ => {}
        }
    }
}

async fn beat(hand: &Hand) {
    let mut pulse = interval(PULSE);

    loop {
        pulse.tick().await;
        let ping = async { hand.lock().await.send(Sent::Ping(Bytes::new())).await };
        if !matches!(timeout(SEND_LIMIT, ping).await, Ok(Ok(()))) {
            return;
        }
    }
}

async fn leaves(inputs: &mut Inputs) {
    while let Some(Ok(_)) = inputs.next().await {}
}

async fn pass(hand: &Hand, input: &BrowserInput) -> Result {
    let message = Sent::text(serde_json::to_string(input)?);
    let sent = timeout(SEND_LIMIT, async { hand.lock().await.send(message).await }).await;

    match sent {
        Ok(Ok(())) => Ok(()),
        _ => Err(ComputerError::Silent.into()),
    }
}

async fn send(client: &mut Client, update: &ViewerUpdate) -> bool {
    match serde_json::to_string(update) {
        Ok(update) => deliver(client, Message::Text(update.into())).await,
        Err(_) => false,
    }
}

async fn deliver(client: &mut Client, message: Message) -> bool {
    matches!(timeout(SEND_LIMIT, client.send(message)).await, Ok(Ok(())))
}
