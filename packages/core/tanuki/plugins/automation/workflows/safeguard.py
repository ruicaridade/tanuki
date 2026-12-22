from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugin.registry import PluginRegistry
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.events import WorkflowReviewRequested
from tanuki.plugins.automation.workflows.models import WorkflowRevision
from tanuki.plugins.automation.workflows.schema import Maintenance, WorkflowDetail, WorkflowGraph
from tanuki.schema.events.bot import BotTurnRequested


def _review_key(revision: WorkflowRevision) -> str:
    return f"{WorkflowReviewRequested.type}:{revision.id}"


class WorkflowSafeguard:
    def __init__(self, *, db: AsyncSession, plugins: PluginRegistry, sink: EventSink) -> None:
        self.db = db
        self.plugins = plugins
        self.sink = sink

    @property
    def available(self) -> bool:
        return WorkflowReviewRequested in self.plugins.handled

    def requires_review(self, graph: WorkflowGraph) -> bool:
        return self.available and (bool(graph.decisions) or isinstance(self.sink.cause, BotTurnRequested))

    def maintenance(self, revision: WorkflowRevision) -> Maintenance:
        return "automatic" if revision.delegated and self.available else "manual"

    async def refuse_repeat(self, workflow_id: UUID) -> None:
        revision = await queries.find_revision(db=self.db, workflow_id=workflow_id)
        if revision and await self.sink.store.find_event(db=self.db, key=_review_key(revision=revision)):
            raise InvalidWorkflowError(detail="Verification already requested for this revision.")

    async def request_review(self, detail: WorkflowDetail) -> WorkflowDetail:
        revision = await queries.find_revision(db=self.db, workflow_id=detail.subscription.id)
        if revision is None:
            raise InvalidWorkflowError(detail="Review and save this legacy draft before activating it.")

        cause = self.sink.cause
        await self.sink.emit(
            event=WorkflowReviewRequested(
                key=_review_key(revision=revision),
                workflow_id=revision.workflow_id,
                revision_id=revision.id,
                bot_id=revision.bot_id,
                authoring_conversation=cause.conversation_key
                if isinstance(cause, BotTurnRequested)
                else None,
            )
        )

        return detail.model_copy(
            update={
                "verification_pending": True,
                "revision_id": revision.id,
                "maintenance": self.maintenance(revision=revision),
            }
        )
