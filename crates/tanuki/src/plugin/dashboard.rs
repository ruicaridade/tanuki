use include_dir::Dir;

use crate::http::OpenApiRouter;

#[derive(Clone, Copy, Debug)]
pub struct DashboardAssets {
    pub directory: &'static Dir<'static>,
    pub admin_only: bool,
}

impl DashboardAssets {
    pub fn new(directory: &'static Dir<'static>) -> Self {
        Self {
            directory,
            admin_only: false,
        }
    }

    pub fn admin_only(self) -> Self {
        Self {
            admin_only: true,
            ..self
        }
    }
}

pub trait DashboardRoutes: Send + Sync {
    fn dashboard_routes(&self) -> OpenApiRouter;
}

pub trait DashboardFrontend: Send + Sync {
    fn dashboard_assets(&self) -> DashboardAssets;
}
