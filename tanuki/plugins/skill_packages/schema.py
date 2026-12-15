from datetime import datetime
from typing import Annotated
from uuid import UUID

from pydantic import BaseModel, Field, SecretStr, StringConstraints, field_validator

from tanuki.schema.base import Schema
from tanuki.schema.skill import SkillGroup, SkillName

Repository = Annotated[
    str,
    StringConstraints(
        strip_whitespace=True,
        to_lower=True,
        max_length=140,
        pattern=r"^[A-Za-z0-9-]{1,39}/[A-Za-z0-9_][A-Za-z0-9._-]{0,99}$",
    ),
]
Directory = Annotated[
    str,
    StringConstraints(
        strip_whitespace=True, max_length=255, pattern=r"^([a-zA-Z0-9_.-]+(/[a-zA-Z0-9_.-]+)*)?$"
    ),
]
AccessToken = Annotated[SecretStr, Field(min_length=1, max_length=512)]


class PackageCreate(Schema):
    repository: Repository
    directory: Directory = ""
    releases_only: bool = False
    token: AccessToken | None = None

    @field_validator("directory")
    @classmethod
    def check_directory(cls, value: str) -> str:
        if any(segment in {".", ".."} for segment in value.split("/")):
            raise ValueError("Choose a folder within the repository.")
        return value


class RefreshCreate(Schema):
    token: AccessToken | None = None


class SkillPatch(Schema):
    enabled: bool
    revision: str


class SkillListItem(Schema):
    name: SkillName
    description: str
    enabled: bool


class PackageDetail(Schema):
    id: UUID
    repository: str
    directory: str
    releases_only: bool
    authenticated: bool
    name: str | None
    version: str | None
    revision: str | None
    refreshing: bool
    checked_at: datetime | None
    error: str | None
    skipped: int
    skills: list[SkillListItem]


class LibraryDetail(Schema):
    shared: list[str]
    groups: tuple[SkillGroup, ...]
    packages: list[PackageDetail]


class PluginManifest(BaseModel):
    name: str = Field(min_length=1, max_length=128, pattern=r"^[a-zA-Z0-9_.-]+$")
    version: str | None = Field(default=None, min_length=1, max_length=128, pattern=r"^[a-zA-Z0-9._+-]+$")
    skills: str | list[str] = Field(default_factory=list)


class GithubRelease(BaseModel):
    tag_name: str = Field(pattern=r"^[A-Za-z0-9_][A-Za-z0-9._+-]{0,127}$")


class RepositoryCommit(BaseModel):
    sha: str = Field(pattern=r"^[a-f0-9]{40}([a-f0-9]{24})?$")


class ImportedSkill(Schema):
    name: SkillName
    description: str
    files: dict[str, bytes]


class ImportedPackage(Schema):
    name: str
    version: str | None
    skills: list[ImportedSkill]
    skipped: int
