use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum PackageError {
    #[error("This skill package no longer exists.")]
    #[failure(status = NOT_FOUND, name = "PackageNotFoundError")]
    NotFound,
    #[error("This repository and folder are already installed.")]
    #[failure(status = CONFLICT, name = "PackageConflictError")]
    AlreadyInstalled,
    #[error("The package changed. Refresh to review the latest skills.")]
    #[failure(status = CONFLICT, name = "PackageConflictError")]
    Changed,
    #[error("This name is reserved by a built-in skill or capability.")]
    #[failure(status = CONFLICT, name = "PackageConflictError")]
    Reserved,
    #[error("Another package already provides this skill. Disable it there first.")]
    #[failure(status = CONFLICT, name = "PackageConflictError")]
    Taken,
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum ImportError {
    #[error("{0}")]
    #[failure(name = "PackageUnavailableError")]
    Unavailable(&'static str),
    #[error("{0}")]
    #[failure(name = "PackageImportError")]
    Refused(&'static str),
}
