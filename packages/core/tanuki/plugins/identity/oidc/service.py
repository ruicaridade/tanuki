import asyncio
from dataclasses import dataclass
from http import HTTPStatus
from time import monotonic

import jwt
from aiohttp import ClientError, ClientSession
from jwt import PyJWK, PyJWKSet
from jwt.exceptions import PyJWTError
from pydantic import ValidationError

from tanuki.errors.identity import InvalidCredentialsError
from tanuki.plugins.identity.oidc.errors import OidcProviderError
from tanuki.plugins.identity.oidc.schema import OidcClaims, OidcDiscovery
from tanuki.plugins.identity.oidc.settings import OidcSettings
from tanuki.schema.identity import VerifiedIdentity

PLUGIN_NAME = "oidc"
DISCOVERY_PATH = "/.well-known/openid-configuration"
ALGORITHMS = ("RS256", "RS384", "RS512", "PS256", "PS384", "PS512", "ES256", "ES384", "ES512", "EdDSA")
REQUIRED_CLAIMS = ("exp", "iss", "aud", "sub")
BEARER_PREFIX = "bearer "


@dataclass(frozen=True)
class Cached[Value]:
    value: Value
    fetched_at: float
    expires_at: float


@dataclass(frozen=True)
class TokenHeader:
    algorithm: str
    key_id: str


def read_bearer(authorization: str | None) -> str | None:
    if authorization is None or not authorization.lower().startswith(BEARER_PREFIX):
        return None

    token = authorization[len(BEARER_PREFIX) :].strip()
    return token or None


class OidcVerifier:
    def __init__(self, session: ClientSession, settings: OidcSettings) -> None:
        self.session = session
        self.settings = settings
        self.issuer = settings.issuer.rstrip("/")
        self.lock = asyncio.Lock()
        self.discovery: Cached[OidcDiscovery] | None = None
        self.keys: Cached[dict[str, PyJWK]] | None = None
        self.emails: dict[str, Cached[str]] = {}
        self.failing: Cached[str] | None = None

    async def identify(self, token: str) -> VerifiedIdentity:
        header = _read_header(token=token)
        discovery = await self._discovered()
        claims = await self._claims(token=token, header=header, discovery=discovery)
        email = await self._email(token=token, claims=claims, discovery=discovery)

        return VerifiedIdentity(plugin=PLUGIN_NAME, external_id=claims.sub, email=email)

    async def _claims(self, token: str, header: TokenHeader, discovery: OidcDiscovery) -> OidcClaims:
        key = await self._key(key_id=header.key_id, discovery=discovery)

        try:
            payload = jwt.decode(
                jwt=token,
                key=key,
                algorithms=[header.algorithm],
                audience=self.settings.audience,
                issuer=discovery.issuer,
                leeway=self.settings.leeway,
                options={"require": list(REQUIRED_CLAIMS)},
            )
        except PyJWTError as error:
            raise InvalidCredentialsError(reason=str(error)) from error

        try:
            return OidcClaims.model_validate(payload)
        except ValidationError as error:
            raise InvalidCredentialsError(reason="the token carries no usable subject") from error

    async def _email(self, token: str, claims: OidcClaims, discovery: OidcDiscovery) -> str:
        claimed = claims.text(claim=self.settings.email_claim)

        if claimed is not None:
            return self._verified(claims=claims, email=claimed)

        now = monotonic()
        cached = self.emails.get(claims.sub)

        if cached is not None and cached.expires_at > now:
            return cached.value

        if discovery.userinfo_endpoint is None:
            raise InvalidCredentialsError(reason=f"the token carries no {self.settings.email_claim!r} claim")

        document = await self._read(url=discovery.userinfo_endpoint, token=token)

        try:
            info = OidcClaims.model_validate_json(document)
        except ValidationError as error:
            raise OidcProviderError(reason="the userinfo response couldn't be read") from error

        if info.sub != claims.sub:
            raise InvalidCredentialsError(reason="the userinfo response is about another subject")

        found = info.text(claim=self.settings.email_claim)

        if found is None:
            raise InvalidCredentialsError(
                reason=f"the identity provider knows no {self.settings.email_claim!r} for this token"
            )

        email = self._verified(claims=info, email=found)
        self._remember(subject=claims.sub, email=email, now=now)
        return email

    def _verified(self, claims: OidcClaims, email: str) -> str:
        if claims.email_verified is False:
            raise InvalidCredentialsError(reason="the email address on this token isn't verified")

        return email

    def _remember(self, subject: str, email: str, now: float) -> None:
        if len(self.emails) >= self.settings.email_cache_size:
            self.emails = {known: cached for known, cached in self.emails.items() if cached.expires_at > now}

        if len(self.emails) >= self.settings.email_cache_size:
            self.emails.clear()

        self.emails[subject] = Cached(
            value=email, fetched_at=now, expires_at=now + self.settings.email_cache_ttl
        )

    async def _key(self, key_id: str, discovery: OidcDiscovery) -> PyJWK:
        keys = await self._keys(discovery=discovery, refresh=False)
        found = keys.get(key_id)

        if found is None:
            found = (await self._keys(discovery=discovery, refresh=True)).get(key_id)

        if found is None:
            raise InvalidCredentialsError(reason=f"no signing key matches {key_id!r}")

        return found

    async def _keys(self, discovery: OidcDiscovery, refresh: bool) -> dict[str, PyJWK]:
        cached = self._cached_keys(refresh=refresh)

        if cached is not None:
            return cached

        async with self.lock:
            cached = self._cached_keys(refresh=refresh)

            if cached is not None:
                return cached

            self._refuse_while_failing()

            try:
                keys = _read_keys(document=await self._read(url=discovery.jwks_uri, token=None))
            except OidcProviderError as error:
                self._remember_failure(error=error)
                raise

            now = monotonic()
            self.keys = Cached(value=keys, fetched_at=now, expires_at=now + self.settings.jwks_cache_ttl)
            return keys

    def _cached_keys(self, refresh: bool) -> dict[str, PyJWK] | None:
        now = monotonic()
        cached = self.keys

        if cached is None:
            return None

        fresh = (
            now - cached.fetched_at < self.settings.jwks_refresh_interval
            if refresh
            else cached.expires_at > now
        )
        return cached.value if fresh else None

    async def _discovered(self) -> OidcDiscovery:
        cached = self._cached_discovery()

        if cached is not None:
            return cached

        async with self.lock:
            cached = self._cached_discovery()

            if cached is not None:
                return cached

            self._refuse_while_failing()

            try:
                found = self._read_discovery(
                    document=await self._read(url=f"{self.issuer}{DISCOVERY_PATH}", token=None)
                )
            except OidcProviderError as error:
                self._remember_failure(error=error)
                raise

            now = monotonic()
            self.discovery = Cached(
                value=found, fetched_at=now, expires_at=now + self.settings.discovery_cache_ttl
            )
            return found

    def _cached_discovery(self) -> OidcDiscovery | None:
        cached = self.discovery
        return cached.value if cached is not None and cached.expires_at > monotonic() else None

    def _read_discovery(self, document: bytes) -> OidcDiscovery:
        try:
            found = OidcDiscovery.model_validate_json(document)
        except ValidationError as error:
            raise OidcProviderError(reason="the discovery document couldn't be read") from error

        if found.issuer.rstrip("/") != self.issuer:
            raise OidcProviderError(reason=f"the discovery document names issuer {found.issuer!r}")

        return found

    def _refuse_while_failing(self) -> None:
        failing = self.failing

        if failing is not None and failing.expires_at > monotonic():
            raise OidcProviderError(reason=failing.value)

    def _remember_failure(self, error: OidcProviderError) -> None:
        now = monotonic()
        self.failing = Cached(
            value=error.reason, fetched_at=now, expires_at=now + self.settings.provider_retry_interval
        )

    async def _read(self, url: str, token: str | None) -> bytes:
        headers = {} if token is None else {"Authorization": f"Bearer {token}"}

        try:
            async with self.session.get(url, headers=headers) as response:
                if response.status in (HTTPStatus.UNAUTHORIZED, HTTPStatus.FORBIDDEN):
                    raise InvalidCredentialsError(reason="the identity provider rejected the token")

                if response.status != HTTPStatus.OK:
                    raise OidcProviderError(reason=f"{url} answered {response.status}")

                return await response.read()
        except (ClientError, TimeoutError) as error:
            raise OidcProviderError(reason=f"{url} couldn't be read") from error


def _read_header(token: str) -> TokenHeader:
    try:
        header = jwt.get_unverified_header(token)
    except PyJWTError as error:
        raise InvalidCredentialsError(reason="the token isn't a readable JWT") from error

    algorithm = header.get("alg")
    key_id = header.get("kid")

    if not isinstance(algorithm, str) or algorithm not in ALGORITHMS:
        raise InvalidCredentialsError(reason=f"{algorithm!r} isn't an accepted signing algorithm")

    if not isinstance(key_id, str):
        raise InvalidCredentialsError(reason="the token names no signing key")

    return TokenHeader(algorithm=algorithm, key_id=key_id)


def _read_keys(document: bytes) -> dict[str, PyJWK]:
    try:
        found = PyJWKSet.from_json(document.decode())
    except (PyJWTError, ValueError) as error:
        raise OidcProviderError(reason="the provider's signing keys couldn't be read") from error

    return {key.key_id: key for key in found.keys if isinstance(key.key_id, str)}
