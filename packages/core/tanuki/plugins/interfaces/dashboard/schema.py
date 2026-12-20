from dataclasses import dataclass
from pathlib import Path
from typing import Annotated, Literal
from uuid import UUID

from pydantic import Field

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
    worker_runtime: str | None
    name: str


class SignInDetail(Schema):
    oidc: bool


@dataclass(frozen=True)
class DashboardAssets:
    directory: Path
    admin_only: bool = False


class ExtensionManifest(Schema):
    sdk: Literal[1]
    entry: Annotated[str, Field(pattern=r"^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*\.js$")]
    files: tuple[
        Annotated[str, Field(pattern=r"^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*\.(js|css|woff2|png|webp)$")], ...
    ]


class ExtensionDetail(Schema):
    name: str
    sdk: int
    entry: str
    styles: tuple[str, ...]


class WorkspaceDetail(Schema):
    extensions: tuple[ExtensionDetail, ...] = ()
    logout_path: str | None = None
    user: UserDetail
    bots: list[DashboardBot]
    models: list[ModelOption]
    default_model: str
    tools: list[str]
    plugins: list[str]
