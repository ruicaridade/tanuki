from datetime import datetime
from typing import Annotated, Literal

from pydantic import AwareDatetime, ConfigDict, Field, StringConstraints, field_validator

from tanuki.schema.base import Schema

SkillFileVersion = AwareDatetime | Literal["new"]

SkillName = Annotated[
    str,
    StringConstraints(pattern=r"^[a-z0-9]+(-[a-z0-9]+)*$", max_length=64),
    Field(description="The skill's name: lowercase letters and numbers, separated by single hyphens"),
]
SkillPath = Annotated[
    str,
    StringConstraints(min_length=1, max_length=255),
    Field(description="Path of the file inside the skill's folder, such as SKILL.md or references/guide.md"),
]


type SkillScope = Literal["all", "connected"]


class SkillSummary(Schema):
    name: str
    description: str


class SkillGroup(Schema):
    plugin: str | None = None
    title: str | None = None
    scope: SkillScope = "all"
    skills: tuple[SkillSummary, ...]


class BotSkillFileListItem(Schema):
    model_config = ConfigDict(from_attributes=True)

    path: str
    size: int


class BotSkillDetail(Schema):
    model_config = ConfigDict(from_attributes=True)

    name: str
    description: str
    files: list[BotSkillFileListItem]
    updated_at: datetime


class BotSkillListItem(BotSkillDetail):
    pass


class BotSkillFileDetail(Schema):
    skill: str
    path: str
    size: int
    text: str


class BotSkillFileRead(Schema):
    skill: SkillName
    path: SkillPath


class BotSkillFileWrite(Schema):
    skill: SkillName
    path: SkillPath
    text: Annotated[
        str,
        Field(
            description=(
                "The whole file. SKILL.md starts with YAML frontmatter between --- lines holding name "
                "(the skill's name) and description (what the skill does and when to use it)"
            )
        ),
    ]


class BotSkillFileImport(Schema):
    skill: SkillName
    path: SkillPath
    source: Annotated[str, Field(description="Path of the file in your workspace, such as template.docx")]


class BotSkillFileExport(Schema):
    skill: SkillName
    path: SkillPath
    destination: Annotated[
        str | None,
        Field(description="Where to put the copy in your workspace; omit to use the file's name"),
    ] = None


class BotSkillFileDelete(Schema):
    skill: SkillName
    path: SkillPath


class BotSkillDelete(Schema):
    skill: SkillName


class BotSkillFileExportDetail(Schema):
    skill: str
    path: str
    destination: str
    size: int


class SkillFileDetail(Schema):
    text: str
    version: datetime


class SkillFileUpdate(Schema):
    text: str
    version: SkillFileVersion


class SkillMetadata(Schema):
    model_config = ConfigDict(extra="ignore", str_strip_whitespace=True)
    name: str | None = None
    description: Annotated[str, Field(min_length=1)]
    when_to_use: str | None = None
    disable_model_invocation: Literal["true", "false"] = Field(
        default="false", alias="disable-model-invocation"
    )
    user_invocable: Literal["true", "false"] = Field(default="true", alias="user-invocable")

    @field_validator("disable_model_invocation", "user_invocable", mode="before")
    @classmethod
    def normalize_boolean(cls, value: object) -> object:
        return value.lower() if isinstance(value, str) else value
