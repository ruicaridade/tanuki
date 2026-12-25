mod buffer;
mod job;
mod spawn;

pub use buffer::Buffer;
pub use job::Job;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use rustix::process::Signal;
use tanuki_protocol::{JobKind, JobStart, JobState, JobStatus};
use tokio::time::{interval, sleep};
use tracing::info;
use uuid::Uuid;

use crate::disk::Disk;
use crate::error::{ComputerError, Result};
use crate::processes::Processes;

const MOST_RUNNING: usize = 64;
const SWEEP: Duration = Duration::from_secs(2);
const KEPT_LOGS: Duration = Duration::from_secs(6 * 3600);
const KEPT_JOBS: Duration = Duration::from_secs(600);
const LARGEST_LOG: u64 = 256 * 1024 * 1024;
const GRACE: Duration = Duration::from_secs(3);

pub struct Jobs {
    pub home: PathBuf,
    pub run: PathBuf,
    disk: Arc<Disk>,
    all: Mutex<HashMap<Uuid, Arc<Job>>>,
    active: Mutex<Instant>,
    leaving: AtomicBool,
}

pub struct Census {
    pub attended: u32,
    pub background: u32,
    pub upkeep: u32,
}

impl Jobs {
    pub fn new(home: PathBuf, run: PathBuf, disk: Arc<Disk>) -> Self {
        Self {
            home,
            run,
            disk,
            all: Mutex::default(),
            active: Mutex::new(Instant::now()),
            leaving: AtomicBool::new(false),
        }
    }

    pub fn start(&self, id: Uuid, start: JobStart) -> Result<JobStatus> {
        let mut all = self.all();
        let running = all.values().filter(|job| job.is_running()).count();

        let place = match all.entry(id) {
            Entry::Occupied(known) => return Ok(known.get().status()),
            Entry::Vacant(place) => place,
        };
        if self.leaving.load(Ordering::Relaxed) {
            return Err(ComputerError::Leaving);
        }
        if running >= MOST_RUNNING {
            return Err(ComputerError::Busy);
        }
        if start.kind == JobKind::Background && self.disk.is_full() {
            return Err(ComputerError::DiskFull);
        }

        self.touch();
        let job = place.insert(Job::start(id, start, &self.home, &self.run)?);

        if job.start.kind == JobKind::Command && self.disk.is_over() {
            job.keep_files_small().ok();
        }
        Ok(job.status())
    }

    pub fn find(&self, id: Uuid) -> Result<Arc<Job>> {
        self.all().get(&id).cloned().ok_or(ComputerError::UnknownJob)
    }

    pub fn agent_of(&self, process: u32) -> Option<Arc<Job>> {
        let agents: Vec<_> = self
            .all()
            .values()
            .filter(|job| job.start.kind == JobKind::Agent && job.is_running())
            .cloned()
            .collect();

        let processes = Processes::now();
        agents.into_iter().find(|job| processes.is_within(process, job.process))
    }

    pub fn end_turn(&self, turn: Uuid) {
        for job in self.all().values() {
            if job.start.turn == Some(turn) && job.start.kind.is_attended() {
                job.stop(JobState::Stopped);
            }
        }
    }

    pub fn census(&self) -> Census {
        let mut census = Census { attended: 0, background: 0, upkeep: 0 };
        let processes = Processes::now();

        for job in self.all().values() {
            match job.start.kind {
                JobKind::Upkeep if job.is_running() => census.upkeep += 1,
                JobKind::Command | JobKind::Agent if job.is_running() => census.attended += 1,
                JobKind::Background | JobKind::Command | JobKind::Agent if job.is_alive(&processes) => {
                    census.background += 1;
                }
                _ => {}
            }
        }

        census
    }

    pub fn idle(&self) -> Duration {
        self.active.lock().unwrap_or_else(PoisonError::into_inner).elapsed()
    }

    pub fn touch(&self) {
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    pub async fn sweep(&self) {
        let mut ticks = interval(SWEEP);

        loop {
            ticks.tick().await;
            self.sweep_once();

            if self.census().attended > 0 {
                self.touch();
                self.disk.measure(self.needs_measuring()).await;
            }
        }
    }

    fn needs_measuring(&self) -> bool {
        let unmeasured = |job: &Arc<Job>| job.is_running() && self.disk.measured_since(job.began).is_none();
        self.disk.is_over() && self.all().values().any(unmeasured)
    }

    pub async fn stop_all(&self) {
        self.leaving.store(true, Ordering::Relaxed);
        let signal = |kind| {
            let processes = Processes::now();
            self.all().values().for_each(|job| job.signal(&processes, kind));
        };

        signal(Signal::TERM);
        sleep(GRACE).await;
        signal(Signal::KILL);
    }

    fn sweep_once(&self) {
        let full = self.disk.is_full();
        let processes = Processes::now();

        self.all().retain(|id, job| {
            if job.is_running() {
                if job.start.kind.is_attended() && job.unasked() > job::LONGEST_SILENCE {
                    info!(job = %id, "nobody asks about this job any more");
                    job.stop(JobState::Stopped);
                } else if job.is_late() {
                    job.stop(JobState::TimedOut);
                } else if job.log_size() > LARGEST_LOG {
                    job.stop(JobState::Flooded);
                } else if (full && job.start.kind == JobKind::Background) || job.has_outgrown(&self.disk) {
                    job.stop(JobState::DiskFull);
                }
                return true;
            }

            let lingers = job.start.kind != JobKind::Upkeep && job.is_alive(&processes);
            if lingers && job.is_late() {
                job.signal(&processes, Signal::KILL);
            }
            lingers || job.unasked() < KEPT_JOBS
        });

        self.forget_logs();
    }

    fn forget_logs(&self) {
        let Ok(logs) = fs::read_dir(self.run.join("logs")) else {
            return;
        };
        let now = SystemTime::now();

        for log in logs.flatten() {
            let changed = log.metadata().and_then(|details| details.modified()).ok();
            let age = changed.and_then(|changed| now.duration_since(changed).ok());

            if age.is_some_and(|age| age > KEPT_LOGS) {
                fs::remove_file(log.path()).ok();
            }
        }
    }

    fn all(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<Job>>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
