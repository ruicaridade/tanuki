import posixpath
from collections.abc import Mapping, Sequence
from typing import Never, override

from pydantic_ai.workspaces import (
    FileEntry,
    SupportsFilesystem,
    SupportsRealpath,
    WorkspaceBackend,
    WorkspaceReadOnlyError,
    WorkspaceRef,
)

ROOT = "/"
PROVIDER = "tanuki-skills"
READ_ONLY = "Skill files are read-only here; change them with the skill tools."


class SkillWorkspace(WorkspaceBackend, SupportsFilesystem, SupportsRealpath):
    def __init__(self, files: Mapping[str, bytes], identity: str) -> None:
        self.files = {posixpath.normpath(path): content for path, content in files.items()}
        self.identity = identity
        self.directories = {parent for path in self.files for parent in _parents(path=path)} | {ROOT}

    @property
    @override
    def ref(self) -> WorkspaceRef:
        return WorkspaceRef(provider=PROVIDER, id=self.identity)

    @override
    async def working_dir(self) -> str:
        return ROOT

    @override
    async def read_bytes(self, path: str) -> bytes:
        normalized = posixpath.normpath(path)

        if normalized in self.directories:
            raise IsADirectoryError(path)

        if normalized not in self.files:
            raise FileNotFoundError(path)

        return self.files[normalized]

    @override
    async def write_bytes(self, path: str, data: bytes) -> Never:
        raise WorkspaceReadOnlyError(READ_ONLY)

    @override
    async def stat(self, path: str) -> FileEntry:
        normalized = posixpath.normpath(path)
        name = posixpath.basename(normalized)

        if normalized in self.directories:
            return FileEntry(name=name, path=normalized, is_dir=True, size=None)

        if normalized in self.files:
            return FileEntry(name=name, path=normalized, is_dir=False, size=len(self.files[normalized]))

        raise FileNotFoundError(path)

    @override
    async def list_dir(self, path: str) -> Sequence[FileEntry]:
        normalized = posixpath.normpath(path)

        if normalized in self.files:
            raise NotADirectoryError(path)

        if normalized not in self.directories:
            raise FileNotFoundError(path)

        children = {
            child
            for child in (*self.files, *self.directories)
            if child != normalized and posixpath.dirname(child) == normalized
        }
        return [await self.stat(path=child) for child in sorted(children)]

    @override
    async def make_dir(self, path: str) -> Never:
        raise WorkspaceReadOnlyError(READ_ONLY)

    @override
    async def remove(self, path: str) -> Never:
        raise WorkspaceReadOnlyError(READ_ONLY)

    @override
    async def exists(self, path: str) -> bool:
        normalized = posixpath.normpath(path)
        return normalized in self.files or normalized in self.directories

    @override
    async def realpath(self, path: str) -> str:
        return posixpath.normpath(posixpath.join(ROOT, path))


def _parents(path: str) -> list[str]:
    parents: list[str] = []
    parent = posixpath.dirname(path)

    while parent != ROOT:
        parents.append(parent)
        parent = posixpath.dirname(parent)

    return parents
