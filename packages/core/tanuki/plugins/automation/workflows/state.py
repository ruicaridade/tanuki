from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.events import WorkflowStateUpdated
from tanuki.plugins.automation.workflows.schema import StateDetail, StateUpdate


class WorkflowStates:
    def __init__(self, *, db: AsyncSession, sink: EventSink) -> None:
        self.db = db
        self.sink = sink

    async def read(self, workflow_id: UUID, bot_id: UUID, name: str) -> StateDetail:
        current = await queries.find_state(db=self.db, workflow_id=workflow_id, bot_id=bot_id, name=name)
        if current is None:
            return StateDetail(name=name)

        return StateDetail(name=name, value=current.value, revision=current.revision)

    async def write(self, workflow_id: UUID, bot_id: UUID, change: StateUpdate) -> StateDetail:
        if not await queries.find_subscription_for_update(db=self.db, subscription_id=workflow_id):
            raise InvalidWorkflowError(detail="This workflow is no longer active.")

        revision = await queries.update_state(
            db=self.db, workflow_id=workflow_id, bot_id=bot_id, change=change
        )
        if revision is None:
            current = await self.read(workflow_id=workflow_id, bot_id=bot_id, name=change.name)
            return current.model_copy(update={"conflict": True})

        await self.sink.emit(
            event=WorkflowStateUpdated(
                workflow_id=workflow_id, bot_id=bot_id, name=change.name, revision=revision
            )
        )
        return StateDetail(name=change.name, value=change.value, revision=revision)
