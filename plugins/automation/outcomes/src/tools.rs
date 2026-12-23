use tanuki::prelude::*;

use crate::schema::{ObservationCreate, ObservationDetail, OutcomeCreate, OutcomeDetail, OutcomeSearch};
use crate::service::OutcomeService;

pub struct OutcomeTool {
    outcomes: Dep<OutcomeService>,
}

#[tools("outcomes", external_write = false)]
impl OutcomeTool {
    pub fn new(outcomes: Dep<OutcomeService>) -> Self {
        Self { outcomes }
    }

    #[tool(
        "Track an expected result for a subject. evaluate_after is metadata. Schedule any check separately."
    )]
    async fn track_outcome(&self, context: &ToolContext, draft: OutcomeCreate) -> Result<OutcomeDetail> {
        self.outcomes.track(context, draft).await
    }

    #[tool(
        "Append an observation in the original visibility scope. Include evidence. Use unknown if unverified."
    )]
    async fn record_outcome(
        &self,
        context: &ToolContext,
        draft: ObservationCreate,
    ) -> Result<ObservationDetail> {
        self.outcomes.record(context, draft).await
    }

    #[tool("Find visible expectations with their ten latest observations by subject or ID.", read_only)]
    async fn search_outcomes(
        &self,
        context: &ToolContext,
        search: OutcomeSearch,
    ) -> Result<Vec<OutcomeDetail>> {
        self.outcomes.search(context, search).await
    }
}
