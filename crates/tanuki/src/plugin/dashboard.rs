use std::borrow::Cow;

use rust_embed::RustEmbed;

use crate::http::OpenApiRouter;

#[derive(Clone, Copy)]
pub struct DashboardAssets {
    pub admin_only: bool,
    find: fn(&str) -> Option<Cow<'static, [u8]>>,
}

impl DashboardAssets {
    pub fn of<T: RustEmbed>() -> Self {
        Self { admin_only: false, find: |path| T::get(path).map(|file| file.data) }
    }

    pub fn admin_only(self) -> Self {
        Self { admin_only: true, ..self }
    }

    pub fn find(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        (self.find)(path)
    }
}

pub trait DashboardRoutes: Send + Sync {
    fn dashboard_routes(&self) -> OpenApiRouter;
}

pub trait DashboardFrontend: Send + Sync {
    fn dashboard_assets(&self) -> DashboardAssets;
}
