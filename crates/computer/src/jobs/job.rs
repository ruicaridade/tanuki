use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use rustix::fs::OFlags;
use rustix::process::{Pid, Resource, Rlimit, Signal, prlimit};
use tanuki_protocol::{
    DiskUse, JobKind, JobRead, JobStart, JobState, JobStatus, JobStream, JobWrite, LARGEST_READ,
    LONGEST_WAIT_SECONDS,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::GRACE;
use super::buffer::Buffer;
use super::spawn::spawn;
use crate::disk::Disk;
use crate::error::{ComputerError, Result};
use crate::processes::{Processes, signal};
use crate::relay::ToolLine;

pub const LONGEST_SILENCE: Duration = Duration::from_secs(60);
const LOG_CHECK: Duration = Duration::from_millis(100);
const ERRORS_KEPT: usize = 4096;
const CHUNK: usize = 64 * 1024;
const LARGEST_FILE_WHEN_FULL: u64 = 16 * 1024 * 1024;

pub struct Job {
    pub id: Uuid,
    pub start: JobStart,
    pub process: u32,
    pub tools: ToolLine,
    pub began: Instant,
    disk_before: OnceLock<u64>,
    output: Output,
    errors: Mutex<Vec<u8>>,
    state: watch::Sender<JobState>,
    ending: OnceLock<JobState>,
    input: AsyncMutex<Input>,
    answers: AsyncMutex<u64>,
    asked: Mutex<Instant>,
}

enum Output {
    Log { path: PathBuf, file: File },
    Buffer(Buffer),
}

struct Input {
    pipe: Option<ChildStdin>,
    written: u64,
}

impl Job {
    pub fn start(id: Uuid, start: JobStart, home: &Path, run: &Path) -> Result<Arc<Self>> {
        let output = match start.kind {
            JobKind::Agent => Output::Buffer(Buffer::default()),
            JobKind::Command | JobKind::Background | JobKind::Upkeep => {
                let logs = run.join("logs");
                fs::create_dir_all(&logs)?;
                let path = logs.join(format!("{id}.log"));
                let file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .read(true)
                    .custom_flags(OFlags::NOFOLLOW.bits().cast_signed())
                    .open(&path)?;
                Output::Log { path, file }
            }
        };
        let log = match &output {
            Output::Log { file, .. } => Some(file),
            Output::Buffer(_) => None,
        };

        let mut child = spawn(id, &start, home, run, log)?;
        let process = child.id().ok_or_else(|| io::Error::other("the job ended at once"))?;
        let job = Arc::new(Self {
            id,
            start,
            process,
            tools: ToolLine::default(),
            began: Instant::now(),
            disk_before: OnceLock::new(),
            output,
            errors: Mutex::default(),
            state: watch::Sender::new(JobState::Running),
            ending: OnceLock::new(),
            input: AsyncMutex::new(Input { pipe: child.stdin.take(), written: 0 }),
            answers: AsyncMutex::default(),
            asked: Mutex::new(Instant::now()),
        });

        tokio::spawn(job.clone().follow(child));
        Ok(job)
    }

    pub fn is_running(&self) -> bool {
        *self.state.borrow() == JobState::Running
    }

    pub fn is_late(&self) -> bool {
        self.start.limit_seconds.is_some_and(|limit| self.began.elapsed().as_secs() >= u64::from(limit))
    }

    pub fn keep_files_small(&self) -> Result<()> {
        let limit = Some(LARGEST_FILE_WHEN_FULL);
        let process = Pid::from_raw(self.process.cast_signed());
        prlimit(process, Resource::Fsize, Rlimit { current: limit, maximum: limit })
            .map_err(io::Error::from)?;
        Ok(())
    }

    pub fn has_outgrown(&self, disk: &Disk) -> bool {
        disk.measured_since(self.began).is_some_and(|DiskUse { used, size }| {
            let before = *self.disk_before.get_or_init(|| used);
            used > size && used > before.saturating_add(size / 100)
        })
    }

    pub fn unasked(&self) -> Duration {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).elapsed()
    }

    pub fn log_size(&self) -> u64 {
        match &self.output {
            Output::Log { file, .. } => file.metadata().map_or(0, |details| details.len()),
            Output::Buffer(_) => 0,
        }
    }

    pub fn status(&self) -> JobStatus {
        let errors = self.errors.lock().unwrap_or_else(PoisonError::into_inner);

        JobStatus {
            state: self.state.borrow().clone(),
            process: self.process,
            size: match &self.output {
                Output::Log { .. } => self.log_size(),
                Output::Buffer(buffer) => buffer.end(),
            },
            log: match &self.output {
                Output::Log { path, .. } => Some(path.to_string_lossy().into_owned()),
                Output::Buffer(_) => None,
            },
            errors: String::from_utf8_lossy(&errors).into_owned(),
        }
    }

    pub fn is_alive(&self, processes: &Processes) -> bool {
        self.is_running() || !processes.of(self.id, self.process).is_empty()
    }

    pub fn signal(&self, processes: &Processes, kind: Signal) {
        signal(&processes.of(self.id, self.process), kind);
    }

    pub fn stop(self: &Arc<Self>, reason: JobState) {
        if !self.is_running() || self.ending.set(reason).is_err() {
            return;
        }

        let job = self.clone();
        job.signal(&Processes::now(), Signal::TERM);
        tokio::spawn(async move {
            let mut state = job.state.subscribe();
            timeout(GRACE, state.wait_for(|state| *state != JobState::Running)).await.ok();
            job.signal(&Processes::now(), Signal::KILL);
        });
    }

    pub async fn read(&self, wanted: &JobRead) -> Result<(JobStatus, Bytes)> {
        self.ask();
        let limit = wanted.limit.unwrap_or(LARGEST_READ).min(LARGEST_READ);
        let wait = Duration::from_secs(wanted.wait.min(LONGEST_WAIT_SECONDS).into());

        if !wait.is_zero() && self.is_running() {
            timeout(wait, self.news(wanted)).await.ok();
        }

        let status = self.status();
        let content = match (wanted.stream, &self.output) {
            (JobStream::Tools, _) => self.tools.calls.read(wanted.from, limit)?,
            (JobStream::Output, Output::Buffer(buffer)) => buffer.read(wanted.from, limit)?,
            (JobStream::Output, Output::Log { file, .. }) => read_log(file, wanted.from, limit)?,
        };

        self.ask();
        Ok((status, content))
    }

    pub async fn write(&self, target: &JobWrite, content: Bytes) -> Result<()> {
        match target.stream {
            JobStream::Output => self.write_input(target, content).await,
            JobStream::Tools => self.write_answers(target, content).await,
        }
    }

    async fn write_input(&self, target: &JobWrite, content: Bytes) -> Result<()> {
        let mut input = self.input.lock().await;
        let fresh = unseen(&content, target.at, input.written)?;

        if !fresh.is_empty() {
            let gone = || ComputerError::Refused("the program no longer reads its input".to_owned());
            let pipe = input.pipe.as_mut().ok_or_else(gone)?;
            pipe.write_all(fresh).await.map_err(|_| gone())?;
            pipe.flush().await.map_err(|_| gone())?;
            input.written += fresh.len() as u64;
        }
        if target.close {
            input.pipe = None;
        }

        Ok(())
    }

    async fn write_answers(&self, target: &JobWrite, content: Bytes) -> Result<()> {
        let mut written = self.answers.lock().await;
        let fresh = unseen(&content, target.at, *written)?;

        for line in fresh.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            let message = serde_json::from_slice(line)
                .map_err(|error| ComputerError::Refused(format!("the answer can't be read: {error}")))?;
            self.tools.answer(message).await;
        }

        *written += fresh.len() as u64;
        Ok(())
    }

    async fn news(&self, wanted: &JobRead) {
        let mut state = self.state.subscribe();
        let ended = state.wait_for(|state| *state != JobState::Running);

        let grown = async {
            match (wanted.stream, &self.output) {
                (JobStream::Tools, _) => self.tools.calls.wait_beyond(wanted.from).await,
                (JobStream::Output, Output::Buffer(buffer)) => buffer.wait_beyond(wanted.from).await,
                (JobStream::Output, Output::Log { .. }) => {
                    while self.log_size() <= wanted.from {
                        sleep(LOG_CHECK).await;
                    }
                }
            }
        };

        tokio::select! { _ = ended => {}, () = grown => {} }
    }

    async fn follow(self: Arc<Self>, mut child: Child) {
        let copying = match (&self.output, child.stdout.take(), child.stderr.take()) {
            (Output::Buffer(buffer), Some(output), Some(errors)) => Some(async {
                tokio::join!(copy(output, buffer), self.keep_errors(errors));
            }),
            _ => None,
        };

        let status = match copying {
            None => child.wait().await,
            Some(copying) => {
                tokio::pin!(copying);
                tokio::select! {
                    () = &mut copying => child.wait().await,
                    status = child.wait() => {
                        timeout(GRACE, &mut copying).await.ok();
                        status
                    }
                }
            }
        };

        if let Output::Buffer(buffer) = &self.output {
            buffer.close();
        }
        self.tools.calls.close();
        self.input.lock().await.pipe = None;

        let ended = self.ending.get().cloned().unwrap_or_else(|| describe(status));
        self.state.send_replace(ended);
    }

    async fn keep_errors(&self, mut errors: impl AsyncRead + Unpin) {
        let mut chunk = vec![0; ERRORS_KEPT];

        while let Ok(read @ 1..) = errors.read(&mut chunk).await {
            let mut kept = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
            kept.extend_from_slice(&chunk[..read]);
            let extra = kept.len().saturating_sub(ERRORS_KEPT);
            kept.drain(..extra);
        }
    }

    fn ask(&self) {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }
}

async fn copy(mut output: impl AsyncRead + Unpin, buffer: &Buffer) {
    let mut chunk = vec![0; CHUNK];

    while let Ok(read @ 1..) = output.read(&mut chunk).await {
        buffer.append(&chunk[..read]).await;
    }
}

fn unseen(content: &Bytes, at: u64, written: u64) -> Result<&[u8]> {
    if at > written {
        return Err(ComputerError::Offset(written));
    }

    let seen = usize::try_from(written - at).unwrap_or(usize::MAX).min(content.len());
    Ok(&content[seen..])
}

fn read_log(log: &File, from: u64, limit: usize) -> Result<Bytes> {
    let left = log.metadata()?.len().saturating_sub(from);

    let mut content = vec![0; usize::try_from(left).unwrap_or(limit).min(limit)];
    let read = log.read_at(&mut content, from)?;
    content.truncate(read);
    Ok(content.into())
}

fn describe(status: io::Result<ExitStatus>) -> JobState {
    match status {
        Ok(status) => match (status.code(), status.signal()) {
            (Some(code), _) => JobState::Exited { code },
            (None, signal) => JobState::Killed { signal: signal.unwrap_or_default() },
        },
        Err(_) => JobState::Stopped,
    }
}
