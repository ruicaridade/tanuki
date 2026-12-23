use std::fmt::Debug;
use std::hash::Hash;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use moka::future::Cache;
use moka::policy::EvictionPolicy;
use tracing::warn;
use uuid::Uuid;

use crate::error::Failure;
use crate::settings::Settings;

const REMEMBERED_CALLERS: u64 = 100_000;
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

#[derive(Debug, thiserror::Error)]
#[error("too many requests; try again in {seconds} seconds")]
pub struct TooManyRequests {
    seconds: u64,
}

impl Failure for TooManyRequests {
    fn name(&self) -> &'static str {
        "TooManyRequestsError"
    }

    fn status(&self) -> Option<StatusCode> {
        Some(StatusCode::TOO_MANY_REQUESTS)
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        vec![("retry-after", self.seconds.to_string())]
    }
}

pub struct Quota<K> {
    name: &'static str,
    limit: u32,
    window: Duration,
    windows: Cache<K, Arc<Window>>,
}

struct Window {
    opened: Instant,
    spent: AtomicU32,
    reported: AtomicBool,
}

impl<K: Clone + Debug + Eq + Hash + Send + Sync + 'static> Quota<K> {
    pub fn new(name: &'static str, limit: NonZeroU32, window: Duration) -> Self {
        let windows = Cache::builder()
            .max_capacity(REMEMBERED_CALLERS)
            .eviction_policy(EvictionPolicy::lru())
            .time_to_live(window)
            .build();
        Self { name, limit: limit.get(), window, windows }
    }

    pub async fn spend(&self, caller: &K) -> Result<(), TooManyRequests> {
        let window = self.windows.get_with_by_ref(caller, async { Arc::new(Window::open()) }).await;

        if window.spent.fetch_add(1, Ordering::Relaxed) < self.limit {
            return Ok(());
        }

        Err(self.refuse(caller, &window))
    }

    pub async fn check(&self, caller: &K) -> Result<(), TooManyRequests> {
        match self.windows.get(caller).await {
            Some(window) if window.spent.load(Ordering::Relaxed) >= self.limit => {
                Err(self.refuse(caller, &window))
            }
            _ => Ok(()),
        }
    }

    fn refuse(&self, caller: &K, window: &Window) -> TooManyRequests {
        if !window.reported.swap(true, Ordering::Relaxed) {
            warn!(quota = self.name, ?caller, limit = self.limit, "a caller used up a quota");
        }

        TooManyRequests { seconds: self.window.saturating_sub(window.opened.elapsed()).as_secs() + 1 }
    }
}

impl Window {
    fn open() -> Self {
        Self { opened: Instant::now(), spent: AtomicU32::new(0), reported: AtomicBool::new(false) }
    }
}

pub struct PersonQuota {
    minute: Quota<Uuid>,
    hour: Quota<Uuid>,
}

impl PersonQuota {
    pub fn new(settings: &Settings) -> Self {
        Self {
            minute: Quota::new("requests per person and minute", settings.requests_per_minute, MINUTE),
            hour: Quota::new("requests per person and hour", settings.requests_per_hour, HOUR),
        }
    }

    pub async fn spend(&self, user_id: Uuid) -> Result<(), TooManyRequests> {
        self.minute.spend(&user_id).await?;
        self.hour.spend(&user_id).await
    }
}
