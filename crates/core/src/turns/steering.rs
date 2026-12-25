use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::future::BoxFuture;
use tanuki::Result;
use tanuki::checkpoints::Journal;
use tanuki::schema::schema;
use tanuki::tool::Participants;
use tanuki::turn::{Steer, Steering};
use uuid::Uuid;

const STEERING: &str = "steering";

#[derive(Clone)]
pub struct Addressed(Arc<AtomicBool>);

impl Addressed {
    pub fn new(addressed: bool) -> Self {
        Self(Arc::new(AtomicBool::new(addressed)))
    }

    pub fn join(&self, addressed: bool) {
        self.0.fetch_or(addressed, Ordering::Relaxed);
    }

    pub fn holds(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[schema]
struct SteeringDecision {
    texts: Vec<String>,
    participants: Vec<Option<Uuid>>,
    #[serde(default)]
    ended: bool,
}

pub fn checkpointed(steer: Steer, journal: Arc<Journal>, participants: Participants) -> Steer {
    Arc::new(move || -> BoxFuture<'static, Result<Steering>> {
        let (steer, journal, participants) = (steer.clone(), journal.clone(), participants.clone());

        Box::pin(async move {
            let replayed = replay(&journal, &participants)?;

            if replayed != Steering::default() {
                return Ok(replayed);
            }

            let step = journal.next_step(STEERING)?;
            let Steering { texts, ended } = steer().await?;
            let decision = SteeringDecision { texts, participants: participants.all(), ended };
            journal.save(&step, &serde_json::to_string(&decision)?).await?;
            Ok(Steering { texts: decision.texts, ended })
        })
    })
}

fn replay(journal: &Journal, participants: &Participants) -> Result<Steering> {
    let mut steering = Steering::default();

    while let Some(saved) = journal.replay(STEERING).and_then(|step| journal.recorded(&step)) {
        let decision: SteeringDecision = serde_json::from_str(&saved)?;
        participants.join(decision.participants);
        steering.texts.extend(decision.texts);
        steering.ended |= decision.ended;
    }

    Ok(steering)
}
