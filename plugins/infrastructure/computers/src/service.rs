use chrono::TimeDelta;
use tanuki::clock::utc_now;
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::{AgentLogin, ComputerReadiness, NetworkIsolation};
use tanuki::services::WorkspaceError;

use crate::access::Access;
use crate::errors::ComputerError;
use crate::events::{
    ComputerLost, ComputerSlept, ComputerWoken, DiskFilled, RoomRequested, SleepRequested, WakeDelayed,
    WakeFailed, WakeRefused, WakeRequested,
};
use crate::fleet::{Condition, Fleet};
use crate::host::{Machine, Purpose};
use crate::isolation::{Choice, choose, refusal};
use crate::models::{Computer, ComputerState, LoginAgent};
use crate::queries::{self, Prepared};

const USE_LASTS: TimeDelta = TimeDelta::minutes(10);
const SILENCE_LIMIT: TimeDelta = TimeDelta::minutes(3);
const STUCK_AFTER: TimeDelta = TimeDelta::minutes(10);
const UPDATE_EVERY: TimeDelta = TimeDelta::hours(24);

#[derive(Service)]
pub struct ComputerService {
    events: EventSink,
    fleet: Dep<Fleet>,
}

impl ComputerService {
    fn db(&self) -> &Db {
        self.events.db()
    }

    pub async fn wake(&self, wanted: &ComputerUse) -> Result<ComputerReadiness> {
        if let Some(reason) = self.find_obstacle(wanted).await? {
            return Ok(ComputerReadiness::Refused { reason });
        }

        queries::lock_computers(self.db()).await?;
        queries::save_wanted(self.db(), wanted.bot_id, &wanted.policy).await?;
        let since =
            queries::save_use(self.db(), wanted.turn_id, wanted.bot_id, utc_now() + USE_LASTS).await?;
        let computer = self.get(wanted.bot_id).await?;

        if let (Some(problem), Some(failed_at)) = (&computer.problem, computer.failed_at)
            && failed_at > since
        {
            queries::delete_use(self.db(), wanted.turn_id).await?;
            return self.refuse(wanted, problem).await;
        }

        match computer.state {
            ComputerState::Asleep => self.admit_or_wait(&computer).await,
            ComputerState::Waiting => Ok(ComputerReadiness::Waiting),
            ComputerState::Starting | ComputerState::Stopping => Ok(ComputerReadiness::Starting),
            ComputerState::Awake if computer.meets(&wanted.policy) => Ok(ComputerReadiness::Ready),
            ComputerState::Awake => {
                if queries::count_uses(self.db(), wanted.bot_id, Some(wanted.turn_id)).await? == 0 {
                    self.stop(wanted.bot_id).await?;
                }
                Ok(ComputerReadiness::Starting)
            }
        }
    }

    async fn find_obstacle(&self, wanted: &ComputerUse) -> Result<Option<String>> {
        let Some(login) = wanted.login else { return Ok(None) };
        let (agent, name) = match login {
            AgentLogin::Claude => (LoginAgent::Claude, "Claude Code"),
            AgentLogin::Codex => (LoginAgent::Codex, "Codex"),
        };

        if wanted.policy.network == NetworkIsolation::Offline {
            return Ok(Some(format!(
                "{name} runs in my computer and needs the network, but I may only work offline"
            )));
        }

        let login = queries::find_login(self.db(), wanted.bot_id, agent).await?;
        let signed_in = login.is_some_and(|login| login.credential.is_some() || login.job_id.is_none());
        let reason = || format!("I'm not signed in to {name}. My owner can do that on my Computer tab");
        Ok((!signed_in).then(reason))
    }

    async fn refuse(&self, wanted: &ComputerUse, reason: &str) -> Result<ComputerReadiness> {
        if wanted.login.is_none() {
            let refused = WakeRefused { bot_id: wanted.bot_id, reason: reason.to_owned() };
            self.emit_about(wanted.turn_id, refused).await?;
        }

        Ok(ComputerReadiness::Refused { reason: reason.to_owned() })
    }

    async fn emit_about<E: Event>(&self, turn_id: Uuid, event: E) -> Result {
        let mut draft = event.keyed(format!("{}:{turn_id}", E::NAME));

        if let Some(turn) = self.events.get(turn_id).await? {
            draft = draft.caused_by(&turn.envelope);
        }

        self.events.emit(draft).await?;
        Ok(())
    }

    async fn admit_or_wait(&self, computer: &Computer) -> Result<ComputerReadiness> {
        let waiting = queries::find_next_waiting(self.db()).await?.is_some();

        if !waiting && self.count_free().await? > 0 {
            self.begin(computer.bot_id).await?;
            return Ok(ComputerReadiness::Starting);
        }

        queries::update_state(self.db(), computer.bot_id, ComputerState::Waiting).await?;
        self.events.emit(RoomRequested { bot_id: computer.bot_id }).await?;
        Ok(ComputerReadiness::Waiting)
    }

    async fn count_free(&self) -> Result<i64> {
        Ok(i64::from(self.fleet.settings.awake_limit.get()) - queries::count_up(self.db()).await?)
    }

    async fn begin(&self, bot_id: Uuid) -> Result {
        queries::update_state(self.db(), bot_id, ComputerState::Starting).await?;
        self.events.emit(WakeRequested { bot_id }).await?;
        Ok(())
    }

    async fn stop(&self, bot_id: Uuid) -> Result {
        queries::update_state(self.db(), bot_id, ComputerState::Stopping).await?;
        self.events.emit(SleepRequested { bot_id }).await?;
        Ok(())
    }

    async fn admit_waiting(&self) -> Result {
        if let Some(next) = self.admit().await? {
            self.events.emit(RoomRequested { bot_id: next.bot_id }).await?;
        }

        Ok(())
    }

    async fn admit(&self) -> Result<Option<Computer>> {
        while let Some(next) = queries::find_next_waiting(self.db()).await? {
            if self.count_free().await? <= 0 {
                return Ok(Some(next));
            }
            self.begin(next.bot_id).await?;
        }

        Ok(None)
    }

    pub async fn get(&self, bot_id: Uuid) -> Result<Computer> {
        let found = queries::find_computer(self.db(), bot_id).await?;
        found.ok_or_else(|| ComputerError::NotFound.into())
    }

    pub async fn find_in(&self, bot_id: Uuid, state: ComputerState) -> Result<Option<Computer>> {
        queries::lock_computers(self.db()).await?;
        let found = queries::find_computer(self.db(), bot_id).await?;
        Ok(found.filter(|computer| computer.state == state))
    }

    pub async fn prepare(
        &self,
        computer: &Computer,
        available: &[Choice],
    ) -> Result<std::result::Result<Machine, String>> {
        let policy = computer.policy.0;
        let Some(choice) = choose(available, policy.computer) else {
            return Ok(Err(refusal(available, policy.computer)));
        };
        let access = Access::new()?;

        let prepared = Prepared {
            policy: &policy,
            level: choice.level,
            image: &self.fleet.settings.image,
            token: &self.fleet.seal.seal(&access.token)?,
            certificate: &access.certificate,
        };
        queries::update_prepared(self.db(), computer.bot_id, &prepared).await?;

        Ok(Ok(Machine {
            name: Computer::name(computer.bot_id),
            purpose: Purpose::Bot,
            choice: choice.clone(),
            offline: policy.network == NetworkIsolation::Offline,
            access,
        }))
    }

    pub async fn mark_awake(&self, bot_id: Uuid, address: &str) -> Result {
        let Some(computer) = self.find_in(bot_id, ComputerState::Starting).await? else { return Ok(()) };

        queries::update_awake(self.db(), bot_id, address).await?;
        let level = computer.level.map(|level| level.to_string()).unwrap_or_default();
        self.events.emit(ComputerWoken { bot_id, level }).await?;
        Ok(())
    }

    pub async fn mark_failed(&self, bot_id: Uuid, reason: String) -> Result {
        if self.find_in(bot_id, ComputerState::Starting).await?.is_none() {
            return Ok(());
        }

        queries::update_asleep(self.db(), bot_id, Some(&reason)).await?;
        self.events.emit(WakeFailed { bot_id, reason }).await?;
        self.admit_waiting().await
    }

    pub async fn mark_asleep(&self, bot_id: Uuid, bot_exists: bool) -> Result {
        let Some(computer) = self.find_in(bot_id, ComputerState::Stopping).await? else { return Ok(()) };

        queries::update_asleep(self.db(), bot_id, None).await?;
        self.events.emit(ComputerSlept { bot_id, erased: computer.erasing }).await?;

        if !bot_exists {
            queries::delete_computer(self.db(), bot_id).await?;
        }
        self.admit_waiting().await
    }

    pub async fn touch(&self, wanted: &ComputerUse) -> Result<Computer> {
        let ready =
            |computer: &Computer| computer.state == ComputerState::Awake && computer.meets(&wanted.policy);
        let computer = queries::find_computer(self.db(), wanted.bot_id).await?.filter(ready);
        let computer = computer.ok_or(WorkspaceError::Asleep)?;

        queries::extend_use(self.db(), wanted.turn_id, utc_now() + USE_LASTS).await?;
        Ok(computer)
    }

    pub async fn release(&self, turn_id: Uuid) -> Result<Option<Computer>> {
        let Some(bot_id) = queries::delete_use(self.db(), turn_id).await? else { return Ok(None) };

        if let Some(next) = queries::find_next_waiting(self.db()).await? {
            self.events.emit(RoomRequested { bot_id: next.bot_id }).await?;
        }

        let computer = queries::find_computer(self.db(), bot_id).await?;
        Ok(computer.filter(|computer| computer.state == ComputerState::Awake))
    }

    pub async fn needs_room(&self) -> Result<bool> {
        queries::lock_computers(self.db()).await?;
        if self.admit().await?.is_none() {
            return Ok(false);
        }

        let waiting = queries::count_state(self.db(), ComputerState::Waiting).await?;
        Ok(waiting > queries::count_state(self.db(), ComputerState::Stopping).await?)
    }

    pub async fn list_unused(&self) -> Result<Vec<Computer>> {
        queries::list_unused(self.db()).await
    }

    pub async fn evict(&self, seen: &Computer) -> Result<bool> {
        let current = self.find_in(seen.bot_id, ComputerState::Awake).await?;
        let untouched = current.is_some_and(|current| current.used_at == seen.used_at);

        if !untouched || queries::count_uses(self.db(), seen.bot_id, None).await? > 0 {
            return Ok(false);
        }

        self.stop(seen.bot_id).await?;
        Ok(true)
    }

    pub async fn announce_delays(&self) -> Result {
        for (turn_id, bot_id) in queries::take_untold_uses(self.db()).await? {
            self.emit_about(turn_id, WakeDelayed { bot_id }).await?;
        }

        Ok(())
    }

    pub async fn restart(&self, bot_id: Uuid, erase: bool) -> Result {
        queries::lock_computers(self.db()).await?;
        self.get(bot_id).await?;

        if erase {
            queries::update_erasing(self.db(), bot_id).await?;
            queries::delete_login(self.db(), bot_id, LoginAgent::Codex).await?;
        }

        self.stop(bot_id).await
    }

    pub async fn forget(&self, bot_id: Uuid) -> Result {
        queries::lock_computers(self.db()).await?;
        queries::delete_logins(self.db(), bot_id).await?;

        if queries::find_computer(self.db(), bot_id).await?.is_some() {
            queries::update_erasing(self.db(), bot_id).await?;
            self.stop(bot_id).await?;
        }

        Ok(())
    }

    pub async fn list_to_examine(&self) -> Result<Vec<Computer>> {
        queries::lock_computers(self.db()).await?;
        queries::delete_expired_uses(self.db()).await?;
        let mut awake = Vec::new();

        for computer in queries::list_computers(self.db()).await? {
            let stuck = utc_now() - computer.changed_at > STUCK_AFTER;

            match computer.state {
                ComputerState::Awake => awake.push(computer),
                ComputerState::Starting if stuck => self.begin(computer.bot_id).await?,
                ComputerState::Stopping if stuck => self.stop(computer.bot_id).await?,
                ComputerState::Waiting
                    if queries::count_uses(self.db(), computer.bot_id, None).await? == 0 =>
                {
                    queries::update_asleep(self.db(), computer.bot_id, None).await?;
                }
                ComputerState::Asleep
                | ComputerState::Waiting
                | ComputerState::Starting
                | ComputerState::Stopping => {}
            }
        }

        self.admit_waiting().await?;
        Ok(awake)
    }

    pub async fn settle(&self, seen: &Computer, condition: &Condition) -> Result<bool> {
        let current = self.find_in(seen.bot_id, ComputerState::Awake).await?;
        let Some(current) = current.filter(|current| current.token == seen.token) else { return Ok(false) };
        let bot_id = seen.bot_id;

        let health = match condition {
            Condition::Healthy(health) => health,
            Condition::Silent => {
                if current.seen_at.is_none_or(|seen_at| utc_now() - seen_at > SILENCE_LIMIT) {
                    self.stop(bot_id).await?;
                }
                return Ok(false);
            }
            Condition::Gone { reason } => {
                queries::update_asleep(self.db(), bot_id, None).await?;
                self.events.emit(ComputerLost { bot_id, reason: reason.clone() }).await?;
                self.admit_waiting().await?;
                return Ok(false);
            }
        };

        queries::update_seen(self.db(), bot_id, health.disk, health.background).await?;
        if self.get(bot_id).await?.is_full() && !current.is_full() {
            self.report_full_disk(&current, health.disk.used, health.disk.size).await?;
        }

        let used = queries::count_uses(self.db(), bot_id, None).await? > 0;
        if used || health.attended > 0 || health.upkeep > 0 || current.used_at > seen.used_at {
            return Ok(false);
        }

        let settings = &self.fleet.settings;
        let quiet = current.used_at.map(|used_at| utc_now() - used_at).and_then(|quiet| quiet.to_std().ok());
        let quiet = quiet.unwrap_or_default();
        let outdated = current.image.as_deref() != Some(&settings.image);
        let stays = if health.background > 0 {
            quiet < settings.background()
        } else {
            !outdated && quiet < settings.idle()
        };

        if stays {
            return Ok(false);
        }

        let updated = current.updated_at.is_some_and(|updated_at| utc_now() - updated_at < UPDATE_EVERY);
        if current.has_agents && !updated && !outdated {
            queries::update_updated(self.db(), bot_id).await?;
            return Ok(true);
        }

        self.stop(bot_id).await?;
        Ok(false)
    }

    async fn report_full_disk(&self, computer: &Computer, used: u64, size: u64) -> Result {
        let mut filled = DiskFilled { bot_id: computer.bot_id, used, size }.draft();

        if let Some(turn_id) = computer.last_turn_id
            && let Some(turn) = self.events.get(turn_id).await?
        {
            filled = filled.caused_by(&turn.envelope);
        }

        self.events.emit(filled).await?;
        Ok(())
    }
}
