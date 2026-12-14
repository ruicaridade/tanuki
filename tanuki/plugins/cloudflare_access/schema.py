from typing import Annotated, Literal

from pydantic import ConfigDict, StringConstraints
from pydantic_settings import BaseSettings, SettingsConfigDict

from tanuki.schema.base import Schema
from tanuki.schema.identity import IdentitySubject, UserEmail


class AccessApplication(Schema):
    team: Annotated[str, StringConstraints(pattern=r"^[a-z0-9][a-z0-9-]{0,62}$")]
    hostname: Annotated[str, StringConstraints(pattern=r"^[a-z0-9.-]+$", max_length=253)]
    audience: Annotated[str, StringConstraints(pattern=r"^[a-f0-9]{64}$")]

    @property
    def issuer(self) -> str:
        return f"https://{self.team}.cloudflareaccess.com"


class AccessSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_", env_file=".env", extra="ignore")

    cloudflare_access: AccessApplication | None = None


class AccessHeader(Schema):
    model_config = ConfigDict(extra="ignore")

    alg: Literal["RS256"]
    kid: Annotated[str, StringConstraints(min_length=1, max_length=256)]


class AccessClaims(Schema):
    model_config = ConfigDict(extra="ignore")

    type: Literal["app"]
    sub: IdentitySubject
    email: UserEmail
