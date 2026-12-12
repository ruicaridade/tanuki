from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class WorkflowSaved(Event):
    type: ClassVar[str] = "dashboard.workflow.saved"
    bot_id: UUID
    subscription_id: UUID
    user_id: UUID
