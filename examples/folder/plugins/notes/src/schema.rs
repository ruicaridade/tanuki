use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::text::text;

text!(pub NoteText(1..=1000, trim));

#[schema]
pub struct NoteCreate {
    pub text: NoteText,
}

#[schema]
pub struct NoteDetail {
    pub id: Uuid,
    pub text: String,
    pub created_at: DateTime<Utc>,
}
