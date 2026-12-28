use reqwest::StatusCode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Uncertain,
    Unavailable,
    Refused,
}

impl WriteOutcome {
    pub fn unanswered(error: &reqwest::Error) -> Self {
        if error.is_connect() || error.is_builder() { Self::Unavailable } else { Self::Uncertain }
    }

    pub fn answered(status: StatusCode) -> Self {
        match status.as_u16() {
            403 | 429 => Self::Unavailable,
            400 | 401 | 404 | 410 | 413 | 422 => Self::Refused,
            _ => Self::Uncertain,
        }
    }
}
