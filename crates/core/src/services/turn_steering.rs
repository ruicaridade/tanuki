use std::collections::HashSet;
use std::sync::Arc;

use tanuki::Result;
use tanuki::event::{Event, EventSink, Occurrence, On};
use tanuki::events::{BotTurnRequested, BotTurnSkipped, TurnSkipReason};
use tanuki::models::Bot;
use tanuki::schema::turn::TurnInput;
use tanuki::scope::{Dep, Service};
use tanuki::tool::Participants;
use tanuki::turn::{Steer, Steering};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::services::message::MessageService;
use crate::services::{TurnHistoryService, TurnInputService};
use crate::turns::Addressed;

#[derive(Clone, Service)]
pub struct TurnSteeringService {
    events: EventSink,
    history: Dep<TurnHistoryService>,
    inputs: Dep<TurnInputService>,
    messages: Dep<MessageService>,
}

pub struct RunningTurn {
    pub request: On<BotTurnRequested>,
    pub origin: Occurrence,
    pub bot: Arc<Bot>,
    pub participants: Participants,
    pub addressed: Addressed,
}

impl TurnSteeringService {
    pub fn follow(&self, running: RunningTurn) -> Steer {
        let service = self.clone();
        let running = Arc::new(running);
        let declined = Arc::new(Mutex::new(HashSet::new()));

        Arc::new(move || {
            let (service, running, declined) = (service.clone(), running.clone(), declined.clone());
            Box::pin(async move { service.steer(&running, &mut *declined.lock().await).await })
        })
    }

    async fn steer(&self, running: &RunningTurn, declined: &mut HashSet<Uuid>) -> Result<Steering> {
        let sent = self.messages.list_sent(running.request.id()).await?;

        if sent.iter().any(|message| message.ends_turn) {
            return Ok(Steering { texts: Vec::new(), ended: true });
        }

        let mut texts = Vec::new();

        for request in self.history.list_pending_turns(&running.request).await? {
            if declined.contains(&request.id()) {
                break;
            }

            let Some(follow_up) = self.events.get(request.turn.origin_event_id).await? else {
                continue;
            };

            let Some(input) = self.read(running, &request, &follow_up).await? else {
                declined.insert(request.id());
                break;
            };

            texts.push(input.text);
            running.addressed.join(input.addressed);
            running.participants.join([request.turn.initiator_user_id]);

            let answered = BotTurnSkipped {
                answered_by: Some(running.request.turn.origin_event_id),
                ..request.skipped(TurnSkipReason::Answered)
            };
            self.events.emit(answered.caused_by(request.envelope())).await?;
        }

        Ok(Steering { texts, ended: false })
    }

    async fn read(
        &self,
        running: &RunningTurn,
        request: &BotTurnRequested,
        follow_up: &Occurrence,
    ) -> Result<Option<TurnInput>> {
        let hops = running.origin.envelope.hops;

        if follow_up.envelope.hops > hops || !request.continues(&running.request) {
            return Ok(None);
        }

        let turn = self.inputs.compose(request, follow_up, &running.bot).await?;
        Ok(turn.filter(|turn| turn.steerable))
    }
}
