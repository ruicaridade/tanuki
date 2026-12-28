use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use tanuki_protocol::MOST_TEXT_BYTES;
use tempfile::TempPath;
use uuid::Uuid;

use super::paths::real_path;
use super::seen::Fingerprint;

const MEGABYTE: u64 = 1024 * 1024;

pub struct Contents {
    pub bytes: Vec<u8>,
    pub size: u64,
}

impl Contents {
    pub fn text(self) -> io::Result<String> {
        if self.size > MOST_TEXT_BYTES {
            let (size, most) = (self.size / MEGABYTE, MOST_TEXT_BYTES / MEGABYTE);
            let reason = format!("{size} MB; the tools open files up to {most} MB");
            return Err(io::Error::new(ErrorKind::FileTooLarge, reason));
        }

        String::from_utf8(self.bytes)
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
    }

    fn is(&self, held: Fingerprint) -> bool {
        self.size <= MOST_TEXT_BYTES && Fingerprint::of(&self.bytes) == held
    }
}

pub fn read(path: &Path, limit: u64) -> io::Result<Contents> {
    if !fs::metadata(path)?.is_file() {
        return Err(not_a_file());
    }

    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(Contents { bytes, size })
}

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    publish(path, bytes, |temporary, target| temporary.persist(target).map_err(|error| error.error))
}

pub fn create(path: &Path, bytes: &[u8]) -> io::Result<Option<Contents>> {
    let created = publish(path, bytes, |temporary, target| {
        temporary.persist_noclobber(target).map_err(|error| error.error)
    });

    match created {
        Ok(()) => Ok(None),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => read(path, MOST_TEXT_BYTES).map(Some),
        Err(error) => Err(error),
    }
}

pub fn replace_seen(path: &Path, bytes: &[u8], held: Fingerprint) -> io::Result<Option<Contents>> {
    publish(path, bytes, |temporary, target| {
        let now = read(path, MOST_TEXT_BYTES)?;
        if !now.is(held) {
            return Ok(Some(now));
        }

        temporary.persist(target).map_err(|error| error.error)?;
        Ok(None)
    })
}

fn publish<T>(
    path: &Path,
    bytes: &[u8],
    place: impl FnOnce(TempPath, &Path) -> io::Result<T>,
) -> io::Result<T> {
    let target = real_path(path);
    let permissions = match fs::symlink_metadata(&target) {
        Ok(known) if !known.is_file() => return Err(not_a_file()),
        Ok(known) if known.permissions().readonly() => {
            let reason = "the file is read-only; leave it unchanged or ask the user";
            return Err(io::Error::new(ErrorKind::PermissionDenied, reason));
        }
        Ok(known) => Some(known.permissions()),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let name = target
        .file_name()
        .map(OsStr::to_string_lossy)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "names no file"))?;

    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }

    let mode = if permissions.is_some() { 0o600 } else { 0o666 };
    let temporary = target.with_file_name(format!(".{name}.{}.tmp", Uuid::new_v4()));
    let temporary = TempPath::try_from_path(temporary)?;
    let mut file = OpenOptions::new().write(true).create_new(true).mode(mode).open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }

    place(temporary, &target)
}

fn not_a_file() -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, "not a regular file")
}
