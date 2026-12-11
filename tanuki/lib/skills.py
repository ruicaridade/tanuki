import io
import posixpath
import re
import stat
import zipfile
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

import anyio
from pydantic_ai.workspaces import LocalWorkspaceBackend
from pydantic_ai_harness import Skills

from tanuki.errors.skill import (
    DuplicateSkillError,
    SkillArchiveError,
    SkillLibraryError,
    SkillManifestError,
    SkillPathError,
    SkillTooLargeError,
)
from tanuki.lib.skill_workspace import SkillWorkspace

PACKAGE = Path(__file__).resolve().parents[1]
SKILLS = PACKAGE / "skills"
SKILL_NAMES = tuple(sorted(path.parent.name for path in SKILLS.glob("*/SKILL.md")))
SKILL_FILE = "SKILL.md"
BOT_SKILLS = "/skills"
SKILL_FILE_LIMIT = 5 * 1024 * 1024
SKILL_LIMIT = 10 * 1024 * 1024
SKILL_FILE_COUNT = 100
SKILL_PATH_LENGTH = 255
ARCHIVE_LIMIT = SKILL_LIMIT + 1024 * 1024
ENCRYPTED = 0x1
IGNORED_FOLDERS = frozenset({"__MACOSX"})
IGNORED_FILES = frozenset({".DS_Store"})
SKILL_PATH = re.compile(r"[^\x00-\x1f\x7f\\:*?\"<>|]+")


@dataclass(frozen=True)
class GlobalSkills:
    directories: tuple[Path, ...]
    names: frozenset[str]


async def load_global_skills(directories: Sequence[Path]) -> GlobalSkills:
    libraries = [SKILLS, *[Path(await anyio.Path(directory).absolute()) for directory in directories]]
    owners: dict[str, Path] = {}

    for library in libraries:
        folder = anyio.Path(library)

        if not await folder.is_dir():
            raise SkillLibraryError(reason=f"{str(library)!r} doesn't exist or isn't a folder")

        if await (folder / SKILL_FILE).is_file():
            raise SkillLibraryError(
                reason=f"{str(library)!r} is a skill itself; pass the folder that holds skill folders"
            )

        async for child in folder.iterdir():
            if not await (child / SKILL_FILE).is_file():
                continue

            if child.name in owners:
                raise DuplicateSkillError(name=child.name, paths=(owners[child.name], Path(child)))

            owners[child.name] = Path(child)

    catalog = await Skills(
        [str(library) for library in libraries],
        workspace=LocalWorkspaceBackend(PACKAGE),
        missing_directories="error",
    ).load()

    if catalog.skipped:
        raise SkillLibraryError(reason=" ".join(skipped.message for skipped in catalog.skipped))

    return GlobalSkills(directories=tuple(libraries), names=frozenset(owners))


def validate_skill_path(path: str) -> str:
    segments = path.split("/")

    if (
        len(path) > SKILL_PATH_LENGTH
        or not SKILL_PATH.fullmatch(path)
        or any(segment in {"", ".", ".."} or segment != segment.strip() for segment in segments)
    ):
        raise SkillPathError(path=path)

    return path


async def describe_skill(name: str, manifest: bytes) -> str:
    location = skill_location(name=name, path=SKILL_FILE)
    workspace = SkillWorkspace(files={location: manifest}, identity=name)
    catalog = await Skills([BOT_SKILLS], workspace=workspace).load()

    if catalog.skipped:
        raise SkillManifestError(
            reason=" ".join(
                skipped.message.removeprefix(f"Skipping {location}: ") for skipped in catalog.skipped
            )
        )

    if not catalog.skills:
        raise SkillManifestError(reason="it has no description")

    return catalog.skills[0].description


def skill_location(name: str, path: str) -> str:
    return posixpath.join(BOT_SKILLS, name, path)


def check_skill_files(files: Mapping[str, int]) -> None:
    for path in files:
        parent = posixpath.dirname(path)

        while parent:
            if parent in files:
                raise SkillPathError(path=path)

            parent = posixpath.dirname(parent)

    if len(files) > SKILL_FILE_COUNT:
        raise SkillTooLargeError(reason=f"a skill holds at most {SKILL_FILE_COUNT} files")

    for path, size in files.items():
        if size > SKILL_FILE_LIMIT:
            raise SkillTooLargeError(reason=f"{path!r} is larger than {SKILL_FILE_LIMIT} bytes")

    if sum(files.values()) > SKILL_LIMIT:
        raise SkillTooLargeError(reason=f"a skill holds at most {SKILL_LIMIT} bytes")


def read_skill_archive(archive: bytes) -> dict[str, bytes]:
    try:
        opened = zipfile.ZipFile(io.BytesIO(archive))
    except zipfile.BadZipFile as error:
        raise SkillArchiveError(reason="it isn't a zip file") from error

    with opened:
        entries = [entry for entry in opened.infolist() if not _ignored(entry=entry)]

        if len(entries) > SKILL_FILE_COUNT * 2:
            raise SkillTooLargeError(reason=f"a skill holds at most {SKILL_FILE_COUNT} files")

        files: dict[str, bytes] = {}
        total = 0

        for entry in entries:
            if stat.S_ISLNK(entry.external_attr >> 16):
                raise SkillArchiveError(reason=f"{entry.filename!r} is a symbolic link")

            if entry.flag_bits & ENCRYPTED:
                raise SkillArchiveError(reason=f"{entry.filename!r} is encrypted")

            if entry.is_dir():
                continue

            validate_skill_path(path=entry.filename)
            content = _read_entry(
                archive=opened, entry=entry, limit=min(SKILL_FILE_LIMIT, SKILL_LIMIT - total)
            )
            total += len(content)
            files[entry.filename] = content

    unwrapped = _unwrap(files=files)
    check_skill_files(files={path: len(content) for path, content in unwrapped.items()})
    return unwrapped


def _ignored(entry: zipfile.ZipInfo) -> bool:
    segments = entry.filename.rstrip("/").split("/")
    return segments[-1] in IGNORED_FILES or any(segment in IGNORED_FOLDERS for segment in segments)


def _read_entry(archive: zipfile.ZipFile, entry: zipfile.ZipInfo, limit: int) -> bytes:
    if entry.file_size > limit:
        raise SkillTooLargeError(reason=f"{entry.filename!r} makes the skill too large")

    try:
        with archive.open(entry) as stream:
            content = stream.read(limit + 1)
    except (zipfile.BadZipFile, NotImplementedError, RuntimeError) as error:
        raise SkillArchiveError(reason=f"{entry.filename!r} can't be read: {error}") from error

    if len(content) > limit:
        raise SkillTooLargeError(reason=f"{entry.filename!r} makes the skill too large")

    return content


def _unwrap(files: dict[str, bytes]) -> dict[str, bytes]:
    tops = {path.split("/", 1)[0] for path in files}

    if SKILL_FILE in files or len(tops) != 1 or any("/" not in path for path in files):
        return files

    top = tops.pop()
    return {path.removeprefix(f"{top}/"): content for path, content in files.items()}
