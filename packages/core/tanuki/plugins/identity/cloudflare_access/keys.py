from asyncio import Lock
from time import monotonic

from aiohttp import ClientError, ClientSession
from jwt import PyJWK, PyJWKSet
from jwt.exceptions import PyJWTError

from tanuki.errors.identity import InvalidCredentialsError
from tanuki.plugins.identity.cloudflare_access.errors import SigningKeysUnavailableError

KEY_LIFETIME = 3600
REFRESH_INTERVAL = 10


class AccessKeys:
    def __init__(self, session: ClientSession, issuer: str) -> None:
        self.session = session
        self.issuer = issuer
        self.lock = Lock()
        self.keys: dict[str, PyJWK] = {}
        self.expires_at = 0.0
        self.refresh_after = 0.0

    async def find(self, key_id: str) -> PyJWK:
        async with self.lock:
            now = monotonic()
            if now >= self.refresh_after and (now >= self.expires_at or key_id not in self.keys):
                self.refresh_after = now + REFRESH_INTERVAL
                self.keys = await self._fetch_keys()
                self.expires_at = now + KEY_LIFETIME

            if now >= self.expires_at:
                raise SigningKeysUnavailableError()

            key = self.keys.get(key_id)
            if key is None:
                raise InvalidCredentialsError(reason="unknown Access signing key")
            return key

    async def _fetch_keys(self) -> dict[str, PyJWK]:
        try:
            async with self.session.get(
                f"{self.issuer}/cdn-cgi/access/certs", allow_redirects=False
            ) as response:
                keys = PyJWKSet.from_json(await response.text())
        except (ClientError, TimeoutError, ValueError, PyJWTError) as error:
            raise SigningKeysUnavailableError() from error

        return {key.key_id: key for key in keys.keys if isinstance(key.key_id, str)}
