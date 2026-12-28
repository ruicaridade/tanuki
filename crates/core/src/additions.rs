use std::collections::BTreeSet;

use tanuki::prelude::*;
use tanuki::schema::mcp::McpDeployment;

use crate::hosted::Catalog;
use crate::mcp::McpIntegration;
use crate::queries::settings as queries;

pub struct Fixed {
    pub plugins: BTreeSet<String>,
    pub mcp_servers: Vec<McpDeployment>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Chosen {
    pub plugins: Vec<String>,
    pub mcp_servers: Vec<McpDeployment>,
}

pub struct Additions {
    pub fixed: Fixed,
    pub chosen: Chosen,
    pub problems: Vec<String>,
    pub catalog: Arc<Catalog>,
}

impl Chosen {
    pub async fn read(db: &Db, fixed: &Fixed) -> Result<Self> {
        let mut plugins = queries::list_added_plugins(db).await?;
        plugins.retain(|name| !fixed.plugins.contains(name));

        let mut mcp_servers = queries::list_added_mcp_servers(db).await?;
        mcp_servers.retain(|server| !fixed.plugins.contains(&*server.name));

        Ok(Self { plugins, mcp_servers })
    }

    pub fn load(&self, catalog: &Catalog) -> (Vec<Arc<dyn Plugin>>, Vec<String>) {
        let mut loaded: Vec<Arc<dyn Plugin>> = Vec::new();
        let mut problems = Vec::new();

        for name in &self.plugins {
            match catalog.load(name) {
                Ok(plugin) => loaded.push(plugin),
                Err(error) => problems.push(format!("{name} can't run: {error}")),
            }
        }

        for server in &self.mcp_servers {
            loaded.push(Arc::new(McpIntegration::new(server.clone())));
        }

        (loaded, problems)
    }
}
