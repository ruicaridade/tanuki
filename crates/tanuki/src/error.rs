use std::error::Error as StandardError;
use std::fmt;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::http::{ErrorDetail, InvalidDetail, Json};
use crate::schema::Invalid;

pub use tanuki_macros::Failure;

pub type Result<T = (), E = Error> = std::result::Result<T, E>;

pub trait Failure: StandardError + Send + Sync + 'static {
    fn name(&self) -> &'static str;

    fn status(&self) -> Option<StatusCode> {
        None
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        Vec::new()
    }

    fn permanent(&self) -> bool {
        false
    }

    fn unwritten(&self) -> bool {
        false
    }

    fn internal(&self) -> bool {
        false
    }
}

pub struct Error(Box<dyn Failure>);

impl Error {
    pub fn name(&self) -> &'static str {
        self.0.name()
    }

    pub fn status(&self) -> Option<StatusCode> {
        self.0.status()
    }

    pub fn permanent(&self) -> bool {
        self.0.permanent()
    }

    pub fn unwritten(&self) -> bool {
        self.0.unwritten()
    }

    pub fn internal(&self) -> bool {
        self.0.internal()
    }

    pub fn is<F: Failure>(&self) -> bool {
        self.find::<F>().is_some()
    }

    pub fn find<F: Failure>(&self) -> Option<&F> {
        let failure: &(dyn StandardError + 'static) = &*self.0;
        failure.downcast_ref()
    }
}

impl<F: Failure> From<F> for Error {
    fn from(failure: F) -> Self {
        Self(Box::new(failure))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.name(), self.0)?;

        let mut source = self.0.source();
        while let Some(cause) = source {
            write!(formatter, "; caused by {cause}")?;
            source = cause.source();
        }

        Ok(())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let Some(status) = self.status() else {
            tracing::error!(error = ?self, "request failed");
            return ErrorDetail::response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        };

        let mut response = match self.find::<Invalid>() {
            Some(invalid) => {
                (status, Json(InvalidDetail { detail: invalid.problems.clone() })).into_response()
            }
            None => ErrorDetail::response(status, self.to_string()),
        };

        for (name, value) in self.0.headers() {
            if let Ok(value) = value.parse() {
                response.headers_mut().insert(name, value);
            }
        }

        response
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Unexpected(Box<dyn StandardError + Send + Sync>);

impl Unexpected {
    pub fn new(error: impl Into<Box<dyn StandardError + Send + Sync>>) -> Self {
        Self(error.into())
    }
}

impl Failure for Unexpected {
    fn name(&self) -> &'static str {
        "Unexpected"
    }

    fn internal(&self) -> bool {
        true
    }
}

macro_rules! foreign {
    ($($kind:ty => $name:literal),* $(,)?) => {
        $(
            impl Failure for $kind {
                fn name(&self) -> &'static str {
                    $name
                }

                fn internal(&self) -> bool {
                    true
                }
            }
        )*
    };
}

foreign! {
    sqlx::Error => "DatabaseError",
    reqwest::Error => "RequestError",
    serde_json::Error => "JsonError",
    std::io::Error => "IoError",
    minijinja::Error => "TemplateError",
    url::ParseError => "UrlError",
    tokio::task::JoinError => "TaskError",
}
