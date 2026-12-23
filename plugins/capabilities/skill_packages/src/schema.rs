use chrono::{DateTime, Utc};
use garde::Validate;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::skill::SkillGroup;
use tanuki::schema::text::text;
use utoipa::ToSchema;

const TOKEN_LENGTH: usize = 512;

text!(pub Repository(1..=140, trim, lowercase) matching r"^[A-Za-z0-9-]{1,39}/[A-Za-z0-9_][A-Za-z0-9._-]{0,99}$");
text!(#[derive(Default)] pub Directory(0..=255, trim) matching r"^([a-zA-Z0-9_.-]+(/[a-zA-Z0-9_.-]+)*)?$");

#[derive(Deserialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct PackageCreate {
    pub repository: Repository,
    #[serde(default)]
    #[garde(custom(inside_repository))]
    pub directory: Directory,
    #[serde(default)]
    pub releases_only: bool,
    #[garde(inner(custom(token_length)))]
    #[schema(value_type = Option<String>, format = Password, write_only, min_length = 1, max_length = 512)]
    pub token: Option<SecretString>,
}

#[derive(Deserialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct RefreshCreate {
    #[garde(inner(custom(token_length)))]
    #[schema(value_type = Option<String>, format = Password, write_only, min_length = 1, max_length = 512)]
    pub token: Option<SecretString>,
}

#[schema]
pub struct SkillPatch {
    pub enabled: bool,
    pub revision: String,
}

#[schema]
pub struct SkillListItem {
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

#[schema]
pub struct PackageDetail {
    pub id: Uuid,
    pub repository: String,
    pub directory: String,
    pub releases_only: bool,
    pub authenticated: bool,
    pub name: Option<String>,
    pub version: Option<String>,
    pub revision: Option<String>,
    pub available_revision: Option<String>,
    pub available_version: Option<String>,
    pub refreshing: bool,
    pub checked_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub skipped: i32,
    pub skills: Vec<SkillListItem>,
}

#[schema]
pub struct LibraryDetail {
    pub shared: Vec<String>,
    pub groups: Vec<SkillGroup>,
    pub packages: Vec<PackageDetail>,
}

fn inside_repository(directory: &Directory, (): &()) -> garde::Result {
    if directory.split('/').any(|segment| matches!(segment, "." | "..")) {
        return Err(garde::Error::new("Choose a folder within the repository."));
    }

    Ok(())
}

fn token_length(token: &SecretString, (): &()) -> garde::Result {
    let length = token.expose_secret().chars().count();

    if !(1..=TOKEN_LENGTH).contains(&length) {
        return Err(garde::Error::new(format!("expected 1 to {TOKEN_LENGTH} characters")));
    }

    Ok(())
}
