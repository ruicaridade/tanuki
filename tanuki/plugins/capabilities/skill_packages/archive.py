import io
import posixpath
import stat
import zipfile
import zlib

import anyio
from pydantic import TypeAdapter, ValidationError

from tanuki.errors.base import HttpError
from tanuki.lib.skills import (
    SKILL_FILE,
    SKILL_FILE_LIMIT,
    check_skill_files,
    describe_skill,
    validate_skill_path,
)
from tanuki.plugins.capabilities.skill_packages.errors import PackageImportError
from tanuki.plugins.capabilities.skill_packages.schema import ImportedPackage, ImportedSkill, PluginManifest
from tanuki.schema.skill import SkillName

MANIFESTS = (".claude-plugin/plugin.json", ".codex-plugin/plugin.json")
NAME = TypeAdapter(SkillName)
MAX_ENTRIES = 10000
MAX_BYTES = 25 * 1024 * 1024
MAX_MANIFEST = 128 * 1024
MAX_SKILLS = 200


def _entries(archive: zipfile.ZipFile) -> dict[str, zipfile.ZipInfo]:
    if len(archive.filelist) > MAX_ENTRIES:
        raise PackageImportError("The repository has too many files.")
    paths: dict[str, zipfile.ZipInfo] = {}
    root = None
    for entry in archive.infolist():
        if entry.is_dir():
            continue
        prefix, _, relative = entry.filename.partition("/")
        if root is None:
            root = prefix
        if (
            not prefix
            or prefix != root
            or not relative
            or relative in paths
            or any(part in {"", ".", ".."} for part in relative.split("/"))
        ):
            raise PackageImportError("The repository has an invalid or duplicate file path.")
        paths[relative] = entry
    return paths


def _manifest(paths: dict[str, zipfile.ZipInfo], directory: str) -> tuple[str, zipfile.ZipInfo]:
    roots = {
        path.removesuffix(suffix).rstrip("/")
        for path in paths
        for suffix in MANIFESTS
        if path == suffix or path.endswith("/" + suffix)
    }
    if not directory and "" not in roots and len(roots) > 1:
        raise PackageImportError("Several plugins found. Specify the plugin folder within this repository.")
    root = directory or (next(iter(roots)) if len(roots) == 1 else "")
    for suffix in MANIFESTS:
        entry = paths.get(posixpath.join(root, suffix))
        if entry is not None and not _link(entry=entry) and entry.file_size <= MAX_MANIFEST:
            return root, entry
    raise PackageImportError("No Claude Code or Codex plugin manifest found. Check the plugin folder.")


def _link(entry: zipfile.ZipInfo) -> bool:
    return stat.S_ISLNK(entry.external_attr >> 16)


def _folders(manifest: PluginManifest, root: str, paths: dict[str, zipfile.ZipInfo]) -> tuple[set[str], int]:
    declared = [manifest.skills] if isinstance(manifest.skills, str) else manifest.skills
    locations = {"skills"}
    for path in declared:
        relative = path.removeprefix("./").rstrip("/")
        if path in {".", "./"}:
            relative = ""
        else:
            validate_skill_path(path=relative)
        locations.add(relative)
    folders: set[str] = set()
    skipped = 0
    for path, entry in paths.items():
        relative = path.removeprefix(root + "/") if root else path
        if root and path == relative:
            continue
        parent, name = posixpath.split(relative)
        if _link(entry=entry):
            if parent in locations:
                skipped += 1
            continue
        if name == SKILL_FILE and (parent in locations or posixpath.dirname(parent) in locations):
            folders.add(posixpath.dirname(path))
    if not folders or len(folders) > MAX_SKILLS:
        raise PackageImportError("A package must contain between 1 and 200 skill folders with SKILL.md.")
    return folders, skipped


async def _load(archive: zipfile.ZipFile, directory: str) -> ImportedPackage:
    paths = _entries(archive=archive)
    root, entry = _manifest(paths=paths, directory=directory)
    manifest = PluginManifest.model_validate_json(archive.read(entry))
    folders, skipped = _folders(manifest=manifest, root=root, paths=paths)
    skills: list[ImportedSkill] = []
    total = 0
    for folder in sorted(folders):
        name = NAME.validate_python(posixpath.basename(folder) or manifest.name)
        if any(skill.name == name for skill in skills):
            raise PackageImportError("Two skills in this plugin have the same name.")
        files: dict[str, bytes] = {}
        prefix = folder + "/" if folder else ""
        for path, entry in paths.items():
            if not path.startswith(prefix) or _link(entry=entry):
                continue
            local = validate_skill_path(path=path.removeprefix(prefix))
            total += entry.file_size
            if (
                total > MAX_BYTES
                or entry.file_size > SKILL_FILE_LIMIT
                or (local == SKILL_FILE and entry.file_size > MAX_MANIFEST)
            ):
                raise PackageImportError("The plugin exceeds the skill file size limit.")
            files[local] = archive.read(entry)
        check_skill_files(files={path: len(data) for path, data in files.items()})
        description = await describe_skill(name=name, manifest=files[SKILL_FILE])
        skills.append(ImportedSkill(name=name, description=description, files=files))
        await anyio.lowlevel.checkpoint()
    return ImportedPackage(name=manifest.name, version=manifest.version, skills=skills, skipped=skipped)


async def read_package(content: bytes, directory: str) -> ImportedPackage:
    try:
        with zipfile.ZipFile(io.BytesIO(content)) as archive:
            return await _load(archive=archive, directory=directory)
    except HttpError, ValidationError:
        raise PackageImportError(
            "Invalid plugin metadata or skill files. Check the manifest, names and SKILL.md descriptions."
        ) from None
    except zipfile.BadZipFile, UnicodeError, RuntimeError, NotImplementedError, EOFError, zlib.error:
        raise PackageImportError("Could not read the GitHub archive.") from None
