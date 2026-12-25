use tanuki::events::ModelsChanged;
use tanuki::plugin::{ModelCatalog, ModelOffer};
use tanuki::prelude::*;
use tanuki::services::Models;

use crate::queries::model as queries;

#[derive(Service)]
#[service(dyn Models)]
pub struct ModelService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

#[async_trait]
impl Models for ModelService {
    async fn catalog(&self) -> Result<ModelCatalog> {
        let offers = queries::list_offers(&self.db).await?;
        let default = self.context.settings.default_model_id.as_deref();
        Ok(ModelCatalog::new(self.context.registry.plugins(), &offers, default))
    }

    async fn offer(&self, offer: ModelOffer) -> Result {
        if queries::update_offer(&self.db, &offer).await? {
            self.events.emit(ModelsChanged { runtime: offer.runtime }).await?;
        }

        Ok(())
    }
}
