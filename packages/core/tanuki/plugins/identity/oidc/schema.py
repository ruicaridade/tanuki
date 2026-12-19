from typing import Annotated

from pydantic import ConfigDict, StringConstraints

from tanuki.schema.base import Schema


class OidcDiscovery(Schema):
    model_config = ConfigDict(frozen=True, extra="ignore")

    issuer: Annotated[str, StringConstraints(min_length=1, max_length=500)]
    jwks_uri: Annotated[str, StringConstraints(min_length=1, max_length=500)]
    userinfo_endpoint: Annotated[str, StringConstraints(min_length=1, max_length=500)] | None = None


class OidcClaims(Schema):
    model_config = ConfigDict(frozen=True, extra="allow")

    sub: Annotated[str, StringConstraints(min_length=1, max_length=200)]
    email_verified: bool | None = None

    def text(self, claim: str) -> str | None:
        extra = self.model_extra or {}
        value = extra.get(claim)
        return value if isinstance(value, str) and value.strip() else None


class BrowserSignIn(Schema):
    issuer: str
    client_id: str
    audience: str
