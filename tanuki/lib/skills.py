import io
import lzma
import posixpath
import re
import stat
import unicodedata
import zipfile
import zlib
from collections.abc import Collection, Mapping, Sequence
from compression.zstd import ZstdError
from dataclasses import dataclass
from pathlib import Path

import anyio
from pydantic_ai.capabilities import Caching, WebFetch
from pydantic_ai.workspaces import LocalWorkspaceBackend
from pydantic_ai_harness import Planning, Skills, SubAgents

from tanuki.errors.skill import (
    DuplicateSkillError,
    SkillArchiveError,
    SkillLibraryError,
    SkillManifestError,
    SkillPathError,
    SkillTooLargeError,
)
from tanuki.lib.plugin import Plugin, SkillDirectory
from tanuki.lib.skill_workspace import SkillWorkspace
from tanuki.schema.skill import SkillGroup, SkillScope, SkillSummary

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
CAPABILITY_IDS = frozenset(
    capability.id
    for capability in (Caching, Planning, Skills, SubAgents, WebFetch)
    if capability.id is not None
)


@dataclass(frozen=True)
class GlobalSkills:
    directories: tuple[Path, ...]
    names: frozenset[str]
    groups: tuple[SkillGroup, ...]

    def available(self, connected: set[str]) -> list[SkillGroup]:
        return [group for group in self.groups if group.scope == "all" or group.plugin in connected]


async def load_global_skills(directories: Sequence[Path], plugins: Collection[Plugin] = ()) -> GlobalSkills:
    libraries: list[tuple[str | None, SkillDirectory]] = [
        (None, SkillDirectory(path=path, scope="all")) for path in (SKILLS, *directories)
    ]
    libraries.extend((plugin.name, directory) for plugin in plugins for directory in plugin.skill_directories)
    owners: dict[str, Path] = {}
    shared: list[Path] = []
    grouped: dict[tuple[str | None, SkillScope], list[SkillSummary]] = {}
    reserved = set(CAPABILITY_IDS)

    for plugin, directory in libraries:
        folder = await anyio.Path(directory.path).absolute()
        library = Path(folder)

        if not await folder.is_dir():
            raise SkillLibraryError(reason=f"{str(library)!r} doesn't exist or isn't a folder")

        if await (folder / SKILL_FILE).is_file():
            raise SkillLibraryError(
                reason=f"{str(library)!r} is a skill itself; pass the folder that holds skill folders"
            )

        async for child in folder.iterdir():
            if not await (child / SKILL_FILE).is_file():
                continue

            name = unicodedata.normalize("NFKC", child.name)

            if name in CAPABILITY_IDS:
                raise SkillLibraryError(reason=f"{str(Path(child))!r} is named after a built-in capability")

            if name in owners:
                raise DuplicateSkillError(name=name, paths=(owners[name], Path(child)))

            owners[name] = Path(child)

        catalog = await Skills(
            [str(library)],
            workspace=LocalWorkspaceBackend(PACKAGE),
            missing_directories="error",
        ).load()

        if catalog.skipped:
            raise SkillLibraryError(reason=" ".join(skipped.message for skipped in catalog.skipped))

        summaries = tuple(
            SkillSummary(
                name=skill.name,
                description=_description(description=skill.description, when_to_use=skill.when_to_use),
            )
            for skill in sorted(catalog.skills, key=lambda item: item.name)
        )
        if summaries:
            grouped.setdefault((plugin, directory.scope), []).extend(summaries)
        if directory.scope == "all":
            shared.append(library)
            reserved.update(skill.name for skill in summaries)

    groups = tuple(
        SkillGroup(plugin=plugin, scope=scope, skills=tuple(skills))
        for (plugin, scope), skills in grouped.items()
    )
    return GlobalSkills(directories=tuple(shared), names=frozenset(reserved), groups=groups)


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

    skill = catalog.skills[0]
    return _description(description=skill.description, when_to_use=skill.when_to_use)


def _description(description: str, when_to_use: str | None) -> str:
    if when_to_use is not None:
        description = f"{description} {when_to_use}"

    if "\x00" in description:
        raise SkillManifestError(reason="its description contains a NUL character")

    return description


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
    except UnicodeDecodeError as error:
        raise SkillArchiveError(reason="it has a file name that isn't valid UTF-8") from error
    except NotImplementedError as error:
        raise SkillArchiveError(reason=f"it uses a zip feature Tanuki can't read: {error}") from error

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

            if entry.filename in files:
                raise SkillArchiveError(reason=f"{entry.filename!r} appears twice")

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
    except (
        zipfile.BadZipFile,
        zlib.error,
        lzma.LZMAError,
        ZstdError,
        OSError,
        EOFError,
        ValueError,
        NotImplementedError,
        RuntimeError,
    ) as error:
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
