use std::borrow::Cow;
use std::collections::BTreeMap;

use rust_embed::RustEmbed;

use crate::http::Router;

#[derive(Clone, Copy)]
pub struct DashboardAssets {
    pub admin_only: bool,
    source: Source,
}

#[derive(Clone, Copy)]
enum Source {
    Embedded(fn(&str) -> Option<Cow<'static, [u8]>>),
    Held(&'static BTreeMap<String, Vec<u8>>),
}

impl Default for DashboardAssets {
    fn default() -> Self {
        static NONE: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        Self::held(&NONE)
    }
}

impl DashboardAssets {
    pub fn of<T: RustEmbed>() -> Self {
        Self { admin_only: false, source: Source::Embedded(|path| T::get(path).map(|file| file.data)) }
    }

    pub fn held(files: &'static BTreeMap<String, Vec<u8>>) -> Self {
        Self { admin_only: false, source: Source::Held(files) }
    }

    pub fn admin_only(self) -> Self {
        Self { admin_only: true, ..self }
    }

    pub fn find(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        match self.source {
            Source::Embedded(find) => find(path),
            Source::Held(files) => files.get(path).map(|content| Cow::Borrowed(content.as_slice())),
        }
    }
}

pub trait DashboardRoutes: Send + Sync {
    fn dashboard_routes(&self) -> Router;
}

pub trait DashboardFrontend: Send + Sync {
    fn dashboard_assets(&self) -> DashboardAssets;
}
