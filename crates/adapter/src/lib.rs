mod error;
mod passage;
mod routes;
mod server;
mod settings;

pub use async_trait::async_trait;
pub use error::{AdapterError, Result};
pub use routes::router;
pub use server::{log_to_stderr, serve};
pub use settings::{ServingSettings, SettingsError};
pub use tanuki_protocol as protocol;

use tanuki_protocol::{IsolationOffer, MachineName, MachineStart, MachineState};
use tokio::io::{AsyncRead, AsyncWrite};

pub trait Connection: AsyncRead + AsyncWrite + Send + Unpin {}

impl<Stream: AsyncRead + AsyncWrite + Send + Unpin> Connection for Stream {}

#[async_trait]
pub trait Adapter: Send + Sync + 'static {
    async fn isolation(&self) -> Result<Vec<IsolationOffer>>;

    fn revision(&self, browser: bool) -> String;

    async fn start(&self, name: &MachineName, machine: MachineStart) -> Result;

    async fn state(&self, name: &MachineName) -> Result<MachineState>;

    async fn connect(&self, name: &MachineName) -> Result<Box<dyn Connection>>;

    async fn stop(&self, name: &MachineName) -> Result;

    async fn erase(&self, name: &MachineName) -> Result;

    async fn clean(&self) -> Result;
}
