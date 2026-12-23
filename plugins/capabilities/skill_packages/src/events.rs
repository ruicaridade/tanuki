use tanuki::prelude::*;

#[event("skill_packages.refresh.requested")]
pub struct PackageRefreshRequested {
    pub package_id: Uuid,
    pub user_id: Option<Uuid>,
}

#[event("skill_packages.package.refreshed")]
pub struct PackageRefreshed {
    pub package_id: Uuid,
    pub revision: String,
    pub version: Option<String>,
}

#[event("skill_packages.update.found")]
pub struct PackageUpdateFound {
    pub package_id: Uuid,
    pub revision: String,
    pub version: Option<String>,
}

#[event("skill_packages.refresh.failed")]
pub struct PackageRefreshFailed {
    pub package_id: Uuid,
}

#[event("skill_packages.skill.updated")]
pub struct PackageSkillUpdated {
    pub package_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub enabled: bool,
}

#[event("skill_packages.package.removed")]
pub struct PackageRemoved {
    pub package_id: Uuid,
    pub user_id: Uuid,
}
