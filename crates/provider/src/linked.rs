use std::error::Error;
use std::sync::Arc;

use futures::future::BoxFuture;

use crate::Provider;

#[derive(Debug, thiserror::Error)]
#[error("the model provider couldn't be set up: {0}")]
pub struct SetupError(Box<dyn Error + Send + Sync>);

impl SetupError {
    pub fn new(reason: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self(reason.into())
    }
}

pub type Connecting = BoxFuture<'static, Result<Arc<dyn Provider>, SetupError>>;

pub struct LinkedProvider {
    pub name: &'static str,
    connect: fn() -> Connecting,
}

inventory::collect!(LinkedProvider);

impl LinkedProvider {
    pub const fn new(name: &'static str, connect: fn() -> Connecting) -> Self {
        Self { name, connect }
    }

    pub fn all() -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>()
    }

    pub async fn connect(&self) -> Result<Arc<dyn Provider>, SetupError> {
        (self.connect)().await
    }

    pub fn connecting<Built, Failure>(
        building: impl Future<Output = Result<Built, Failure>> + Send + 'static,
    ) -> Connecting
    where
        Built: Provider + 'static,
        Failure: Into<Box<dyn Error + Send + Sync>>,
    {
        Box::pin(async {
            let built = building.await.map_err(|failure| SetupError::new(failure))?;
            Ok(Arc::new(built) as Arc<dyn Provider>)
        })
    }
}

#[macro_export]
macro_rules! provider {
    ($name:literal, $connect:path) => {
        $crate::inventory::submit! {
            $crate::LinkedProvider::new($name, || $crate::LinkedProvider::connecting($connect()))
        }
    };
}
