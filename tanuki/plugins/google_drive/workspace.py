from pydantic_ai.workspaces import Workspace, WorkspaceBackend, WorkspaceError

from tanuki.plugins.google_drive.errors import GoogleDriveWorkspaceError


class DriveWorkspace:
    def __init__(self, backend: WorkspaceBackend | None) -> None:
        if backend is None:
            raise GoogleDriveWorkspaceError("you have no workspace to move files through")

        self.workspace = Workspace(backend)

    async def read(self, path: str, limit: int) -> tuple[str, bytes]:
        target = await self._contained(path=path)

        try:
            entry = await self.workspace.stat(path=target)

            if entry.is_dir:
                raise GoogleDriveWorkspaceError(f"{path!r} is a folder, not a file")

            if entry.size is not None and entry.size > limit:
                raise GoogleDriveWorkspaceError(
                    f"{path!r} is {entry.size} bytes, over the {limit}-byte limit"
                )

            data = await self.workspace.read_bytes(path=target)
        except (WorkspaceError, OSError) as error:
            raise GoogleDriveWorkspaceError(f"couldn't read {path!r} from your workspace: {error}") from error

        if len(data) > limit:
            raise GoogleDriveWorkspaceError(f"{path!r} is {len(data)} bytes, over the {limit}-byte limit")

        return entry.name, data

    async def write(self, path: str, data: bytes) -> str:
        target = await self._contained(path=path)

        try:
            await self.workspace.write_bytes(path=target, data=data)
        except (WorkspaceError, OSError) as error:
            raise GoogleDriveWorkspaceError(f"couldn't write {path!r} to your workspace: {error}") from error

        return path

    async def _contained(self, path: str) -> str:
        paths = self.workspace.paths
        parts = path.replace(paths.sep, "/").split("/")

        if paths.isabs(path) or paths.splitdrive(path)[0] or ".." in parts:
            raise GoogleDriveWorkspaceError(
                f"{path!r} must be a path inside your workspace, without '..' or a leading '/'"
            )

        try:
            root = await self.workspace.realpath(path=await self.workspace.working_dir())
            target = await self.workspace.realpath(path=await self.workspace.resolve(path))
        except (WorkspaceError, OSError) as error:
            raise GoogleDriveWorkspaceError(f"couldn't follow {path!r} in your workspace: {error}") from error

        inside = paths.normcase(target)
        outer = paths.normcase(root)

        if inside != outer and not inside.startswith(outer.rstrip(paths.sep) + paths.sep):
            raise GoogleDriveWorkspaceError(f"{path!r} leads outside your workspace")

        return target
