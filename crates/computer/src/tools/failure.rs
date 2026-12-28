use std::io::{self, ErrorKind};

use serde::de::DeserializeOwned;
use tanuki_protocol::{FileToolCall, FileToolError, FileToolErrorKind, read_arguments};

use super::excerpt::shell_path;

pub type Outcome<T> = Result<T, FileToolError>;

pub fn arguments<Arguments: DeserializeOwned>(call: &FileToolCall) -> Outcome<Arguments> {
    read_arguments(&call.arguments)
        .map_err(|error| invalid(format!("failed to parse tool arguments: {error}")))
}

pub fn invalid(message: impl Into<String>) -> FileToolError {
    FileToolError::new(FileToolErrorKind::InvalidArgs, message)
}

pub fn crashed() -> FileToolError {
    FileToolError::new(FileToolErrorKind::Other, "the tool crashed before it answered")
}

pub fn failed(path: &str, error: &io::Error) -> FileToolError {
    let kind = match error.kind() {
        ErrorKind::NotFound => FileToolErrorKind::NotFound,
        ErrorKind::PermissionDenied => FileToolErrorKind::PermissionDenied,
        _ => FileToolErrorKind::Other,
    };

    FileToolError::new(kind, format!("{path}: {error}"))
}

pub fn unreadable(path: &str, error: &io::Error) -> FileToolError {
    match error.kind() {
        ErrorKind::NotFound => {
            FileToolError::new(FileToolErrorKind::NotFound, format!("{path}: no such file"))
        }
        ErrorKind::InvalidInput | ErrorKind::IsADirectory => invalid(format!("{path} is not a regular file")),
        ErrorKind::FileTooLarge => invalid(format!("{path} is {error}")),
        ErrorKind::InvalidData => invalid(match shell_path(path) {
            Some(quoted) => {
                format!("{path} is not a text file (not UTF-8); `file {quoted}` in `shell` shows what it is")
            }
            None => format!("{path} is not a text file (not UTF-8)"),
        }),
        _ => failed(path, error),
    }
}
