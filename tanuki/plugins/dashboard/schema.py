from uuid import UUID

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotListItem
from tanuki.schema.identity import UserDetail


class AvatarLayerDetail(Schema):
    name: str
    options: dict[str, str]


class DashboardBot(BotListItem):
    id: UUID
    level: BotAccessLevel
    builtin: bool
    portrait: str
    connections: list[str]


class ModelOption(Schema):
    id: str
    name: str


class SignInDetail(Schema):
    oidc: bool


class WorkspaceDetail(Schema):
    logout_path: str | None = None
    user: UserDetail
    bots: list[DashboardBot]
    models: list[ModelOption]
    default_model: str
    tools: list[str]
    plugins: list[str]
