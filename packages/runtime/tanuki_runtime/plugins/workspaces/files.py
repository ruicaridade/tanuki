from typing import override

from pydantic_ai.workspaces import Workspace, WorkspaceBackend, WorkspaceError

from tanuki_runtime.files import FileError, WorkspaceFiles


class BackendFiles(WorkspaceFiles):
    def __init__(self, backend: WorkspaceBackend) -> None:
        self.workspace = Workspace(backend)

    @override
    async def read(self, path: str, limit: int) -> bytes:
        try:
            target = await self._contained(path=path)
            entry = await self.workspace.stat(target)

            if entry.is_dir:
                raise FileError("it isn't a file")

            if entry.size is not None and entry.size > limit:
                raise FileError(f"it's larger than {limit} bytes")

            return await self.workspace.read_bytes(target)
        except WorkspaceError as error:
            raise FileError(str(error)) from error

    @override
    async def write(self, path: str, data: bytes) -> None:
        try:
            await self.workspace.write_bytes(await self._contained(path=path), data)
        except WorkspaceError as error:
            raise FileError(str(error)) from error

    @override
    async def exists(self, path: str) -> bool:
        try:
            return await self.workspace.exists(await self._contained(path=path))
        except WorkspaceError as error:
            raise FileError(str(error)) from error

    async def _contained(self, path: str) -> str:
        paths = self.workspace.paths
        root = await self.workspace.realpath(await self.workspace.working_dir())
        target = await self.workspace.realpath(await self.workspace.resolve(path))

        if not paths.normcase(target).startswith(paths.normcase(root).rstrip(paths.sep) + paths.sep):
            raise FileError("it must be a path inside the workspace")

        return target
