from dataclasses import dataclass
from datetime import datetime, timedelta
from enum import Enum, auto
from typing import Annotated, ClassVar, Literal, override
from uuid import UUID

from pydantic import Field, JsonValue, StringConstraints

from tanuki.schema.base import Schema
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import BotEvent, Conversational, Event

RUN_GRACE = timedelta(minutes=15)

StepId = Annotated[str, StringConstraints(pattern=r"^[a-zA-Z0-9_-]{1,48}$")]


class WorkflowStepRun(Schema):
    workflow_id: UUID
    run_id: UUID
    step_id: StepId

    def key(self, event_type: str) -> str:
        return f"{event_type}:{self.workflow_id}:{self.run_id}:{self.step_id}"


class WorkflowFile(Schema):
    provider: str
    identifier: str
    name: str
    media_type: str


class WorkflowResult(Schema):
    text: str = ""
    data: JsonValue = None
    files: tuple[WorkflowFile, ...] = ()

    def render(self, *, structured: bool) -> str:
        if (not structured and self.text) or (self.data is None and not self.files):
            return self.text
        return self.model_dump_json(exclude_defaults=True)


class WorkflowInput(Schema):
    step_id: StepId
    result: WorkflowResult


class WorkflowInvocation(Schema):
    title: str = ""
    step: WorkflowStepRun
    inputs: tuple[WorkflowInput, ...]

    def text(self, *, structured: bool = False) -> str:
        if len(self.inputs) == 1:
            return self.inputs[0].result.render(structured=structured)
        return "\n\n".join(
            f"Result {index}\n{item.result.render(structured=structured)}"
            for index, item in enumerate(self.inputs, start=1)
        )

    def result(self) -> WorkflowResult:
        if len(self.inputs) == 1:
            return self.inputs[0].result
        return WorkflowResult(
            data=[item.model_dump(mode="json", exclude_defaults=True) for item in self.inputs]
        )


class WorkflowField(Enum):
    DATA = auto()
    TEXT = auto()


@dataclass(frozen=True)
class WorkflowAttachment:
    provider: str
    media_type: str
    url_template: str


class WorkflowFileReference(Schema):
    id: str
    name: str
    url: str | None


class WorkflowReceiptMixin(Schema):
    bot_id: UUID
    workflow_text: ClassVar[str] = ""

    def workflow_result(self) -> WorkflowResult:
        text = self.workflow_text
        data: dict[str, JsonValue] = {}
        files: list[WorkflowFile] = []
        payload = self.model_dump(mode="json")
        for name, field in type(self).model_fields.items():
            for marker in field.metadata:
                if isinstance(marker, WorkflowField):
                    data[name] = payload[name]
                    if marker is WorkflowField.TEXT:
                        text = payload[name]
                elif isinstance(marker, WorkflowAttachment):
                    reference = WorkflowFileReference.model_validate(payload[name])
                    data.update(reference.model_dump(mode="json"))
                    text = reference.url or marker.url_template.format(id=reference.id)
                    files.append(
                        WorkflowFile(
                            provider=marker.provider,
                            identifier=reference.id,
                            name=reference.name,
                            media_type=marker.media_type,
                        )
                    )
        return WorkflowResult(text=text, data=data, files=tuple(files))


class WorkflowCodePolicy(Schema):
    isolation: Literal["isolated", "local"]
    network: bool
    timeout_seconds: Annotated[int, Field(ge=1, le=600)] = 30


class WorkflowDelivery(Schema):
    target: str
    text: str
    title: str
    source_id: UUID | None = None


class WorkflowWriteRequested(Event):
    starts_workflows: ClassVar[bool] = False

    binding: BotConnectionVersion

    @property
    @override
    def acting_bot_id(self) -> UUID:
        return self.binding.bot_id


class TimedTrigger(Conversational):
    background: ClassVar[bool] = True

    subscription_ids: Annotated[frozenset[UUID], Field(min_length=1, max_length=1)]
    cron: str | None
    run_at: str | None = None
    timezone: str
    at: datetime
    manual: bool
    direct: bool = False

    @property
    def subscription_id(self) -> UUID:
        return next(iter(self.subscription_ids))

    @property
    @override
    def starts_turn(self) -> bool:
        return not self.direct


class WorkflowSignal(BotEvent):
    binding: BotConnectionVersion
    message: str
