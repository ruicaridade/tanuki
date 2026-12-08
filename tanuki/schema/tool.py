from tanuki.schema.base import Schema


class ToolNoInput(Schema):
    pass


class ToolImage(Schema):
    data: bytes
    media_type: str
