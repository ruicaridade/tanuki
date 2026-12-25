use std::sync::Mutex;

use serde_json::json;
use tanuki::axum::body::Body;
use tanuki::axum::extract::Request;
use tanuki::axum::http::StatusCode;
use tanuki::axum::response::IntoResponse;
use tanuki::http::read_body;
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::identity::{UserEmail, VerifiedIdentity};
use tanuki::schema::parse;
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::schema::turn::TurnInput;
use tanuki_testing::rehearsal::{ADMIN, Rehearsal, echo};

const NAME: &str = "pager";
const SECRET: &str = "secret";
const MESSAGE_BYTES: usize = 65_536;

#[schema]
struct PagerMessage {
    message_id: String,
    room: String,
    email: UserEmail,
    text: String,
}

#[event("pager.message.received", is(Conversational))]
struct PagerMessageReceived {
    room: String,
    email: UserEmail,
    text: String,
}

impl Conversational for PagerMessageReceived {
    fn conversation_key(&self) -> String {
        format!("{NAME}:{}", self.room)
    }

    fn actor_id(&self) -> String {
        format!("{NAME}-{}", self.email)
    }

    fn memory_actor_id(&self) -> String {
        private_memory_actor(&[NAME, &self.room])
    }
}

#[derive(Default)]
struct Rooms {
    sent: Mutex<Vec<(String, String)>>,
}

impl Rooms {
    fn send(&self, room: &str, text: impl Into<String>) {
        self.sent.lock().unwrap().push((room.to_owned(), text.into()));
    }
}

#[async_trait]
impl Replies<PagerMessageReceived> for Rooms {
    async fn post_message(
        &self,
        message: &On<BotMessageRequested>,
        origin: &On<PagerMessageReceived>,
    ) -> Result {
        self.send(&origin.room, &message.text);
        Ok(())
    }

    async fn post_notice(
        &self,
        notice: &On<BotNoticeRequested>,
        origin: &On<PagerMessageReceived>,
    ) -> Result {
        self.send(&origin.room, &notice.text);
        Ok(())
    }

    async fn mark_hop_limit(&self, _: &On<BotTurnSkipped>, origin: &On<PagerMessageReceived>) -> Result {
        self.send(&origin.room, "I stopped, because bots kept answering each other.");
        Ok(())
    }

    async fn refuse_access(
        &self,
        turn: &On<BotTurnSkipped>,
        origin: &On<PagerMessageReceived>,
    ) -> Result<bool> {
        self.send(&origin.room, format!("Ask {} for access.", turn.owner_emails.join(" or ")));
        Ok(true)
    }
}

#[plugin("pager", roles(EventSource, TurnSource, Observer, ReplyChannel))]
#[derive(Clone, Default)]
struct Pager {
    rooms: Arc<Rooms>,
}

impl Plugin for Pager {}

#[async_trait]
impl EventSource for Pager {
    async fn receive(&self, _: &Scope, request: Request) -> Result<Ingress> {
        if request.headers().get("x-pager-secret").is_none_or(|secret| secret != SECRET) {
            return Ok(Ingress { response: StatusCode::UNAUTHORIZED.into_response(), events: Vec::new() });
        }

        let body = read_body(request.into_body(), MESSAGE_BYTES).await?;
        let message: PagerMessage = parse(serde_json::from_slice(&body)?)?;
        let received = PagerMessageReceived { room: message.room, email: message.email, text: message.text }
            .keyed(format!("{}:{}", PagerMessageReceived::NAME, message.message_id));

        Ok(Ingress { response: StatusCode::OK.into_response(), events: vec![received.into_occurrence()] })
    }
}

#[async_trait]
impl TurnSource for Pager {
    async fn compose_turn(&self, _: &Scope, event: &Occurrence, _: &Bot) -> Result<Option<TurnInput>> {
        let message = event.on::<PagerMessageReceived>();
        Ok(message.map(|message| TurnInput {
            addressed: true,
            ..TurnInput::new(format!("Pager room {}", message.room), &message.text)
        }))
    }

    async fn initiator(&self, _: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>> {
        let Some(message) = event.on::<PagerMessageReceived>() else {
            return Ok(None);
        };

        let identity: VerifiedIdentity =
            parse(json!({ "plugin": NAME, "external_id": message.email, "email": message.email }))?;
        Ok(Some(TurnInitiator { user_id: None, identity: Some(identity) }))
    }
}

#[async_trait]
impl Observer for Pager {
    async fn refuses(&self, _: &Scope, _: &Bot, _: &SubscriptionCreate) -> Result<Option<String>> {
        Ok(None)
    }
}

#[async_trait]
impl ReplyChannel for Pager {
    type Origin = PagerMessageReceived;

    async fn replies(&self, _: &Scope) -> Result<Dep<dyn Replies<PagerMessageReceived>>> {
        Ok(Dep::new(self.rooms.clone()))
    }
}

fn answer(text: &str) -> Option<String> {
    if text == "Fail" { None } else { echo(text) }
}

#[tokio::main]
async fn main() -> Result {
    let pager = Pager::default();
    let rehearsal = Rehearsal::start(answer, |tanuki| tanuki.plugin(pager.clone())).await;
    let bot = rehearsal.add_bot("pager_bot").await;
    rehearsal.subscribe(&bot, PagerMessageReceived::kind()).await;

    for (room, email, text) in [
        ("answered", ADMIN, "Hello"),
        ("failed", ADMIN, "Fail"),
        ("refused", "stranger@example.org", "Hello"),
    ] {
        let message = json!({ "message_id": Uuid::now_v7(), "room": room, "email": email, "text": text });
        let request = Request::post(format!("/events/{NAME}")).header("x-pager-secret", SECRET);
        let status = rehearsal.deliver(request.body(Body::from(message.to_string())).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
    }

    for event in rehearsal.settle().await {
        println!("{}", event.name());
    }

    for (room, text) in pager.rooms.sent.lock().unwrap().iter() {
        println!("{room}: {text}");
    }

    rehearsal.stop().await;
    Ok(())
}
