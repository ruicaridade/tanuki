from http import HTTPStatus
from typing import override
from urllib.parse import urlsplit

from aiohttp import ClientError, ClientResponse, ClientSession
from pydantic import ValidationError

from tanuki.plugins.capabilities.skill_packages.errors import PackageImportError, PackageUnavailableError
from tanuki.plugins.capabilities.skill_packages.proto import PackageSourceProtocol
from tanuki.plugins.capabilities.skill_packages.schema import GithubRelease, RepositoryCommit

API = "https://api.github.com/repos"
ARCHIVE_LIMIT = 25 * 1024 * 1024


async def _read(response: ClientResponse, limit: int) -> bytes:
    if (
        response.status == HTTPStatus.TOO_MANY_REQUESTS
        or response.status >= HTTPStatus.INTERNAL_SERVER_ERROR
        or (response.headers.get("X-RateLimit-Remaining") == "0" and response.status == HTTPStatus.FORBIDDEN)
    ):
        raise PackageUnavailableError("GitHub is temporarily unavailable or rate limited. Try again later.")
    if response.status != HTTPStatus.OK:
        raise PackageImportError(
            "GitHub could not read this repository. Check the name and Contents read access."
        )

    content = bytearray()
    async for chunk in response.content.iter_chunked(65536):
        if len(content) + len(chunk) > limit:
            raise PackageImportError(
                "The repository exceeds the download limit. Use a smaller skills repository."
            )
        content.extend(chunk)
    return bytes(content)


class GithubSource(PackageSourceProtocol):
    def __init__(self, client: ClientSession) -> None:
        self.client = client

    async def _fetch(self, url: str, token: str | None, limit: int) -> bytes:
        headers = {"Authorization": f"Bearer {token}"} if token is not None else {}
        try:
            async with self.client.get(url, headers=headers, allow_redirects=False) as response:
                if response.status != HTTPStatus.FOUND:
                    return await _read(response=response, limit=limit)
                location = response.headers.get("Location", "")
                target = urlsplit(location)
                if target.scheme != "https" or target.netloc != "codeload.github.com":
                    raise PackageImportError("GitHub returned an unexpected download location.")

            async with self.client.get(location, allow_redirects=False) as archive:
                return await _read(response=archive, limit=limit)
        except ClientError, TimeoutError, ValueError:
            raise PackageUnavailableError(
                "Could not reach GitHub. The next automatic check will retry."
            ) from None

    @override
    async def head(self, repository: str, token: str | None, releases_only: bool) -> tuple[str, str | None]:
        tag = None
        try:
            if releases_only:
                release = await self._fetch(
                    url=f"{API}/{repository}/releases/latest", token=token, limit=1024 * 1024
                )
                tag = GithubRelease.model_validate_json(release).tag_name
            payload = await self._fetch(
                url=f"{API}/{repository}/commits/{tag or 'HEAD'}", token=token, limit=8 * 1024 * 1024
            )
            return RepositoryCommit.model_validate_json(payload).sha, tag
        except ValidationError:
            raise PackageImportError("GitHub did not return a valid release or commit.") from None

    @override
    async def archive(self, repository: str, revision: str, token: str | None) -> bytes:
        return await self._fetch(
            url=f"{API}/{repository}/zipball/{revision}", token=token, limit=ARCHIVE_LIMIT
        )
