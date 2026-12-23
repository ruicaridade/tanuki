use std::sync::Arc;

use tanuki::Result;
use tanuki::scope::Scope;
use tanuki::tool::Toolset;

pub async fn core(_scope: &Scope) -> Result<Vec<Arc<dyn Toolset>>> {
    Ok(Vec::new())
}
