use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use rustix::fs::statvfs;
use tanuki_protocol::DiskUse;
use tokio::task::spawn_blocking;

const SHORTEST_PAUSE: Duration = Duration::from_secs(3);
const PAUSE_PER_WALK: u32 = 20;
const FULL_PERCENT: u64 = 97;

pub struct Disk {
    home: PathBuf,
    size: u64,
    measured: Mutex<Option<Measured>>,
}

#[derive(Clone, Copy)]
struct Measured {
    at: Instant,
    disk: DiskUse,
    cost: Duration,
}

impl Disk {
    pub fn new(home: PathBuf, size: u64) -> Self {
        Self { home, size, measured: Mutex::default() }
    }

    pub async fn measure(&self, fresh: bool) -> DiskUse {
        let (total, free) = volume(&self.home);
        if total <= self.size.saturating_add(self.size / 10) {
            return self.keep(DiskUse { used: total.saturating_sub(free), size: total }, Duration::ZERO);
        }
        if let Some(known) = self.latest()
            && !fresh
            && known.at.elapsed() < SHORTEST_PAUSE.max(known.cost * PAUSE_PER_WALK)
        {
            return known.disk;
        }

        let began = Instant::now();
        let home = self.home.clone();
        let used = spawn_blocking(move || folder_size(&home)).await.unwrap_or_default();
        self.keep(DiskUse { used, size: self.size }, began.elapsed())
    }

    pub fn is_full(&self) -> bool {
        self.latest().is_some_and(|Measured { disk, .. }| {
            disk.size > 0 && disk.used >= disk.size.saturating_div(100).saturating_mul(FULL_PERCENT)
        })
    }

    pub fn measured_since(&self, moment: Instant) -> Option<DiskUse> {
        self.latest().filter(|measured| measured.at > moment).map(|measured| measured.disk)
    }

    pub fn is_over(&self) -> bool {
        self.latest().is_some_and(|Measured { disk, .. }| disk.used > disk.size)
    }

    fn latest(&self) -> Option<Measured> {
        *self.measured.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, disk: DiskUse, cost: Duration) -> DiskUse {
        let measured = Measured { at: Instant::now(), disk, cost };
        *self.measured.lock().unwrap_or_else(PoisonError::into_inner) = Some(measured);
        disk
    }
}

fn volume(home: &Path) -> (u64, u64) {
    statvfs(home).map_or((u64::MAX, 0), |volume| {
        (volume.f_blocks * volume.f_frsize, volume.f_bavail * volume.f_frsize)
    })
}

fn folder_size(home: &Path) -> u64 {
    WalkBuilder::new(home)
        .standard_filters(false)
        .follow_links(false)
        .build()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .map(|details| details.blocks() * 512)
        .sum()
}
