use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use sha2::{Digest, Sha256};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }
}

#[derive(Default)]
pub struct Seen(Mutex<HashMap<PathBuf, Fingerprint>>);

impl Seen {
    pub fn saw(&self, path: &Path, bytes: &[u8]) {
        self.files().insert(path.to_path_buf(), Fingerprint::of(bytes));
    }

    pub fn forget(&self, path: &Path) {
        self.files().remove(path);
    }

    pub fn last(&self, path: &Path) -> Option<Fingerprint> {
        self.files().get(path).copied()
    }

    fn files(&self) -> MutexGuard<'_, HashMap<PathBuf, Fingerprint>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
