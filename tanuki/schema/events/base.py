from typing import Annotated

from pydantic import Field, TypeAdapter

from tanuki.schema.events.slack import SlackMessageEvent

type Event = Annotated[SlackMessageEvent, Field(discriminator="type")]

EVENT: TypeAdapter[Event] = TypeAdapter(Event)
