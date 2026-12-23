use std::sync::Arc;

use futures::future::BoxFuture;
use tanuki::Result;
use tanuki::checkpoints::Journal;
use tanuki::schema::schema;
use tanuki::tool::Participants;
use tanuki::turn::Steer;
use uuid::Uuid;

const STEERING: &str = "steering";

#[schema]
struct SteeringDecision {
    texts: Vec<String>,
    participants: Vec<Option<Uuid>>,
}

pub fn checkpointed(steer: Steer, journal: Arc<Journal>, participants: Participants) -> Steer {
    Arc::new(move || -> BoxFuture<'static, Result<Vec<String>>> {
        let (steer, journal, participants) = (steer.clone(), journal.clone(), participants.clone());

        Box::pin(async move {
            let replayed = replay(&journal, &participants)?;

            if !replayed.is_empty() {
                return Ok(replayed);
            }

            let step = journal.next_step(STEERING)?;
            let texts = steer().await?;
            let decision = SteeringDecision { texts, participants: participants.all() };
            journal.save(&step, &serde_json::to_string(&decision)?).await?;
            Ok(decision.texts)
        })
    })
}

fn replay(journal: &Journal, participants: &Participants) -> Result<Vec<String>> {
    let mut texts = Vec::new();

    while let Some(saved) = journal.replay(STEERING).and_then(|step| journal.recorded(&step)) {
        let decision: SteeringDecision = serde_json::from_str(&saved)?;
        participants.join(decision.participants);
        texts.extend(decision.texts);
    }

    Ok(texts)
}
