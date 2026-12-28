use std::collections::HashMap;
use std::sync::Arc;

use sqlx::PgPool;
use tanuki_plugin::Listener;
use tanuki_plugin::protocol::ConnectionVersion;
use tokio::sync::{Notify, watch};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::sleep;
use tracing::warn;
use uuid::Uuid;

use crate::api::TelegramApi;
use crate::errors::Result;
use crate::poller::{Pace, Poller};
use crate::queries;

struct Running {
    binding: ConnectionVersion,
    task: AbortHandle,
}

pub struct Listening {
    listener: Listener,
    db: PgPool,
    api: Arc<TelegramApi>,
    pace: Pace,
    try_again: watch::Sender<()>,
    running: HashMap<Uuid, Running>,
    tasks: JoinSet<()>,
}

impl Listening {
    pub fn new(listener: Listener, db: PgPool, api: Arc<TelegramApi>, pace: Pace) -> Self {
        let try_again = watch::Sender::new(());
        Self { listener, db, api, pace, try_again, running: HashMap::new(), tasks: JoinSet::new() }
    }

    pub async fn run(mut self, connections_changed: &Notify) -> Result {
        loop {
            let wait = match self.follow_connections().await {
                Ok(()) => self.pace.list_again,
                Err(error) if self.running.is_empty() => return Err(error),
                Err(error) => {
                    warn!(%error, "the telegram connections can't be listed, so Tanuki tries again");
                    self.pace.shortest_wait
                }
            };

            tokio::select! {
                () = connections_changed.notified() => {}
                () = sleep(wait) => {}
                Some(_) = self.tasks.join_next() => sleep(self.pace.shortest_wait).await,
            }
        }
    }

    async fn follow_connections(&mut self) -> Result {
        let assigned = self.listener.core().list_assignments().await?;
        let assigned: HashMap<_, _> =
            assigned.into_iter().map(|assigned| (assigned.binding.bot_id, assigned.binding)).collect();

        self.stop_changed(&assigned).await;
        let bot_ids: Vec<_> = assigned.keys().copied().collect();
        queries::delete_other_bots(&self.db, &bot_ids).await?;
        self.try_again.send_replace(());

        for (bot_id, binding) in assigned {
            if !self.running.contains_key(&bot_id) {
                self.start(bot_id, binding);
            }
        }

        Ok(())
    }

    async fn stop_changed(&mut self, assigned: &HashMap<Uuid, ConnectionVersion>) {
        let stopped: Vec<_> = self
            .running
            .extract_if(|bot_id, running| {
                assigned.get(bot_id) != Some(&running.binding) || running.task.is_finished()
            })
            .map(|(_, running)| running.task)
            .collect();
        stopped.iter().for_each(AbortHandle::abort);

        while stopped.iter().any(|task| !task.is_finished()) {
            self.tasks.join_next().await;
        }
    }

    fn start(&mut self, bot_id: Uuid, binding: ConnectionVersion) {
        let poller = Poller::new(
            self.listener.clone(),
            self.db.clone(),
            self.api.clone(),
            binding.clone(),
            self.pace,
            self.try_again.subscribe(),
        );
        let task = self.tasks.spawn(poller.run());
        self.running.insert(bot_id, Running { binding, task });
    }
}
