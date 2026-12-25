use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use rustix::fs::statvfs;
use tanuki_protocol::DiskUse;
use tokio::task::spawn_blocking;

const WALK_INTERVAL: Duration = Duration::from_secs(120);
const FULL_PERCENT: u64 = 97;

pub struct Disk {
    home: PathBuf,
    size: u64,
    measured: Mutex<Option<(Instant, DiskUse)>>,
}

impl Disk {
    pub fn new(home: PathBuf, size: u64) -> Self {
        Self { home, size, measured: Mutex::default() }
    }

    pub async fn measure(&self, fresh: bool) -> DiskUse {
        if let Some(own) = own_volume(&self.home, self.size) {
            return self.keep(own);
        }
        if let Some((at, known)) = self.latest()
            && !fresh
            && at.elapsed() < WALK_INTERVAL
        {
            return known;
        }

        let home = self.home.clone();
        let used = spawn_blocking(move || folder_size(&home)).await.unwrap_or_default();
        self.keep(DiskUse { used, size: self.size })
    }

    pub fn is_full(&self) -> bool {
        self.latest().is_some_and(|(_, disk)| {
            disk.size > 0 && disk.used >= disk.size.saturating_div(100).saturating_mul(FULL_PERCENT)
        })
    }

    fn latest(&self) -> Option<(Instant, DiskUse)> {
        *self.measured.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, disk: DiskUse) -> DiskUse {
        *self.measured.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), disk));
        disk
    }
}

fn own_volume(home: &Path, size: u64) -> Option<DiskUse> {
    let volume = statvfs(home).ok()?;
    let total = volume.f_blocks * volume.f_frsize;
    let free = volume.f_bavail * volume.f_frsize;

    (total <= size.saturating_add(size / 10))
        .then(|| DiskUse { used: total.saturating_sub(free), size: total })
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
