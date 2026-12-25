use std::collections::HashMap;
use std::fs;
use std::path::Path;

use rustix::process::{DumpableBehavior, Pid, Signal, kill_process, set_dumpable_behavior};
use tracing::warn;
use uuid::Uuid;

pub const JOB_VARIABLE: &str = "TANUKI_JOB";
const ZOMBIE: &str = "Z";

pub fn hide() {
    if let Err(error) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        warn!(%error, "other programs on this computer can read this program's memory");
    }
}

pub struct Processes(HashMap<u32, Process>);

struct Process {
    parent: u32,
    group: u32,
    job: Option<Uuid>,
}

impl Processes {
    pub fn now() -> Self {
        let Ok(entries) = fs::read_dir("/proc") else {
            return Self(HashMap::new());
        };

        let found = entries.flatten().filter_map(|entry| {
            let number = entry.file_name().to_str()?.parse().ok()?;
            Some((number, Process::read(&entry.path())?))
        });
        Self(found.collect())
    }

    pub fn of(&self, job: Uuid, leader: u32) -> Vec<u32> {
        let belongs = |number: u32, process: &Process| {
            process.job == Some(job) || process.group == leader || self.is_within(number, leader)
        };

        self.0
            .iter()
            .filter(|(number, process)| belongs(**number, process))
            .map(|(number, _)| *number)
            .collect()
    }

    pub fn is_within(&self, number: u32, ancestor: u32) -> bool {
        let mut current = number;

        for _ in 0..=self.0.len() {
            match self.0.get(&current) {
                Some(_) if current == ancestor => return true,
                Some(process) => current = process.parent,
                None => return false,
            }
        }

        false
    }
}

impl Process {
    fn read(folder: &Path) -> Option<Self> {
        let details = fs::read_to_string(folder.join("stat")).ok()?;
        let mut fields = details.rsplit_once(')')?.1.split_whitespace();
        let state = fields.next()?;
        let parent = fields.next()?.parse().ok()?;
        let group = fields.next()?.parse().ok()?;

        (state != ZOMBIE).then(|| Self { parent, group, job: marked(folder) })
    }
}

pub fn signal(processes: &[u32], signal: Signal) {
    let numbers = processes.iter().filter_map(|number| i32::try_from(*number).ok().and_then(Pid::from_raw));
    numbers.for_each(|process| {
        kill_process(process, signal).ok();
    });
}

fn marked(folder: &Path) -> Option<Uuid> {
    let environment = fs::read(folder.join("environ")).ok()?;
    let prefix = format!("{JOB_VARIABLE}=");
    let marker =
        environment.split(|byte| *byte == 0).find_map(|line| line.strip_prefix(prefix.as_bytes()))?;

    Uuid::try_parse_ascii(marker).ok()
}
