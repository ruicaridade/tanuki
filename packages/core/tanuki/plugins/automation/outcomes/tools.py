from typing import ClassVar

from tanuki.plugins.automation.outcomes.proto import OutcomeProtocol
from tanuki.plugins.automation.outcomes.schema import (
    ObservationCreate,
    ObservationDetail,
    OutcomeCreate,
    OutcomeDetail,
    OutcomeSearch,
)
from tanuki.tools.base import Tool, ToolContext, tool


class OutcomeTool(Tool):
    plugin: ClassVar[str] = "outcomes"
    external_write = False

    def __init__(self, outcomes: OutcomeProtocol) -> None:
        self.outcomes = outcomes

    @tool(
        "Track an expected result for a subject. evaluate_after is metadata. Schedule any check separately."
    )
    async def track_outcome(self, context: ToolContext, draft: OutcomeCreate) -> OutcomeDetail:
        return await self.outcomes.track(context=context, draft=draft)

    @tool(
        "Append an observation in the original visibility scope. Include evidence. Use unknown if unverified."
    )
    async def record_outcome(self, context: ToolContext, draft: ObservationCreate) -> ObservationDetail:
        return await self.outcomes.record(context=context, draft=draft)

    @tool("Find visible expectations with their ten latest observations by subject or ID.")
    async def search_outcomes(self, context: ToolContext, query: OutcomeSearch) -> list[OutcomeDetail]:
        return await self.outcomes.search(context=context, query=query)
