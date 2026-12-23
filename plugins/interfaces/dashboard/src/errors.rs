use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum DashboardError {
    #[error("Build the dashboard with make dashboard.")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "DashboardMissingError")]
    Missing,
    #[error("Asset not found.")]
    #[failure(status = NOT_FOUND, name = "AssetNotFoundError")]
    AssetNotFound,
    #[error("invalid dashboard bundle for {plugin:?}: {reason}")]
    #[failure(name = "InvalidBundleError")]
    InvalidBundle { plugin: String, reason: &'static str },
}
