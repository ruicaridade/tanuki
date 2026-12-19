from typing import Annotated

from pydantic import PositiveFloat, PositiveInt, StringConstraints
from pydantic_settings import BaseSettings, SettingsConfigDict


class OidcSettings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="TANUKI_OIDC_", env_file=".env", extra="ignore")

    issuer: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=500)]
    audience: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=200)]
    email_claim: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=100)] = (
        "email"
    )
    discovery_cache_ttl: PositiveFloat = 3600
    jwks_cache_ttl: PositiveFloat = 3600
    jwks_refresh_interval: PositiveFloat = 10
    provider_retry_interval: PositiveFloat = 10
    email_cache_ttl: PositiveFloat = 900
    email_cache_size: PositiveInt = 10_000
    leeway: PositiveFloat = 30
    request_timeout: PositiveFloat = 5
    browser_client_id: (
        Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=200)] | None
    ) = None
