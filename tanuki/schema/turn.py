from tanuki.schema.base import Schema


class TurnInput(Schema):
    context: str
    text: str


class TurnReply(Schema):
    text: str
    silent: bool


class TurnSilence(Schema):
    silent: bool
