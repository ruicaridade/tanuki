import logging
import re

from pydantic import ValidationError

from tanuki.plugins.integrations.github.errors import GithubWorkspaceError
from tanuki.plugins.integrations.github.schema import GithubCheckoutCommit, GithubCheckoutCommits
from tanuki.proto import WorkspaceFiles, WorkspacePaths

GIT_DIRECTORY = ".git"
HEAD_FILE = "HEAD"
PACKED_REFS_FILE = "packed-refs"
COMMITS_FILE = "tanuki-commits.json"
SYMBOLIC_REF = "ref: "
OID = re.compile(r"[0-9a-f]{40}(?:[0-9a-f]{24})?")

logger = logging.getLogger(__name__)


class GithubCheckout:
    def __init__(self, workspace: WorkspaceFiles, directory: str, root: str) -> None:
        self.workspace = workspace
        self.directory = directory
        self.root = root
        self.head: str | None = None

    async def read(self, path: str) -> bytes:
        contained = await self._contained(path=path)

        try:
            return await self.workspace.read_bytes(path=contained)
        except (self.workspace.error, OSError) as error:
            raise GithubWorkspaceError(f"couldn't read {path!r} from {self.directory!r}: {error}") from error

    async def revision(self, branch: str) -> str:
        head = await self._checked_out()
        recorded = (await self._commits()).by_branch.get(branch)

        return recorded.oid if recorded is not None and recorded.base == head else head

    async def record(self, branch: str, oid: str) -> None:
        try:
            head = await self._checked_out()
            commits = await self._commits()
            updated = GithubCheckoutCommits(
                by_branch={**commits.by_branch, branch: GithubCheckoutCommit(base=head, oid=oid)}
            )

            await self.workspace.write_text(
                path=await self._git_path(name=COMMITS_FILE), content=updated.model_dump_json()
            )
        except (self.workspace.error, OSError, GithubWorkspaceError) as error:
            logger.warning(
                "github checkout commit not recorded",
                extra={"directory": self.directory, "branch": branch, "reason": str(error)},
            )

    async def _checked_out(self) -> str:
        if self.head is None:
            self.head = await self._head()

        return self.head

    async def _head(self) -> str:
        head = (await self._text(path=await self._git_path(name=HEAD_FILE))).strip()

        if not head.startswith(SYMBOLIC_REF):
            return self._oid(value=head)

        reference = head.removeprefix(SYMBOLIC_REF).strip()
        loose = await self._git_path(name=reference)

        if not await self._exists(path=loose):
            return await self._packed(reference=reference)

        return self._oid(value=await self._text(path=loose))

    async def _packed(self, reference: str) -> str:
        packed = await self._git_path(name=PACKED_REFS_FILE)

        for line in (await self._text(path=packed)).splitlines():
            oid, _, name = line.partition(" ")

            if name.strip() == reference:
                return self._oid(value=oid)

        raise GithubWorkspaceError(
            f"{self.directory!r} doesn't say which commit {reference!r} is at; clone the repository again"
        )

    async def _commits(self) -> GithubCheckoutCommits:
        path = await self._git_path(name=COMMITS_FILE)

        if not await self._exists(path=path):
            return GithubCheckoutCommits()

        try:
            return GithubCheckoutCommits.model_validate_json(await self.workspace.read_text(path=path))
        except (self.workspace.error, OSError, UnicodeDecodeError, ValidationError) as error:
            logger.warning(
                "github checkout commits unreadable",
                extra={"directory": self.directory, "reason": str(error)},
            )
            return GithubCheckoutCommits()

    async def _git_path(self, name: str) -> str:
        return await self._contained(path=self.workspace.paths.join(GIT_DIRECTORY, *name.split("/")))

    async def _contained(self, path: str) -> str:
        real = await _real(workspace=self.workspace, path=await self.workspace.resolve(path, base=self.root))

        if not _within(path=real, root=self.root, paths=self.workspace.paths):
            raise GithubWorkspaceError(f"{path!r} leads outside {self.directory!r}")

        return real

    async def _text(self, path: str) -> str:
        try:
            return await self.workspace.read_text(path=path)
        except (self.workspace.error, OSError, UnicodeDecodeError) as error:
            raise GithubWorkspaceError(
                f"{self.directory!r} isn't a copy of the repository you can commit from "
                f"({error}); call github_prepare_clone and run the command it returns"
            ) from error

    async def _exists(self, path: str) -> bool:
        try:
            return await self.workspace.exists(path=path)
        except self.workspace.error, OSError:
            return False

    def _oid(self, value: str) -> str:
        candidate = value.strip()

        if OID.fullmatch(candidate) is None:
            raise GithubWorkspaceError(
                f"{self.directory!r} doesn't name the commit it's based on; clone the repository again"
            )

        return candidate


async def open_checkout(workspace: WorkspaceFiles, directory: str) -> GithubCheckout:
    paths = workspace.paths
    parts = directory.replace(paths.sep, "/").split("/")

    if paths.isabs(directory) or paths.splitdrive(directory)[0] or ".." in parts:
        raise GithubWorkspaceError(
            f"{directory!r} must be a path inside your workspace, without '..' or a leading '/'"
        )

    base = await _real(workspace=workspace, path=await workspace.working_dir())
    root = await _real(workspace=workspace, path=await workspace.resolve(directory))

    if not _within(path=root, root=base, paths=paths):
        raise GithubWorkspaceError(f"{directory!r} leads outside your workspace")

    return GithubCheckout(workspace=workspace, directory=directory, root=root)


async def _real(workspace: WorkspaceFiles, path: str) -> str:
    try:
        return await workspace.realpath(path=path)
    except (workspace.error, OSError) as error:
        raise GithubWorkspaceError(f"couldn't follow {path!r} in your workspace: {error}") from error


def _within(path: str, root: str, paths: WorkspacePaths) -> bool:
    inside = paths.normcase(path)
    outer = paths.normcase(root)

    return inside == outer or inside.startswith(outer.rstrip(paths.sep) + paths.sep)
