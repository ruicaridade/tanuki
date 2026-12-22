import logging
import re
from collections.abc import Mapping
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path

import anyio

from tanuki.plugin.base import Plugin
from tanuki.plugins.interfaces.dashboard.errors import InvalidBundleError
from tanuki.plugins.interfaces.dashboard.proto import DashboardFrontend
from tanuki.plugins.interfaces.dashboard.schema import ExtensionDetail, ExtensionManifest

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class Bundle:
    version: str
    detail: ExtensionDetail
    directory: Path
    files: frozenset[str]
    admin_only: bool


async def load_bundle(*, name: str, frontend: DashboardFrontend) -> Bundle:
    assets = frontend.dashboard_assets()
    directory = anyio.Path(assets.directory)
    manifest = ExtensionManifest.model_validate_json(await (directory / "manifest.json").read_bytes())
    if not re.fullmatch(r"[a-zA-Z0-9_-]+", name) or manifest.entry not in manifest.files:
        raise InvalidBundleError(name=name)

    digest = sha256()
    for filename in sorted(manifest.files):
        path = directory / filename
        if await path.is_symlink() or not await path.is_file():
            raise InvalidBundleError(name=name)

        content = sha256()
        async with await path.open(mode="rb") as stream:
            while chunk := await stream.read(65536):
                content.update(chunk)
        digest.update(filename.encode() + b"\0" + content.digest())

    prefix = f"/plugins/dashboard/extensions/{name}/{digest.hexdigest()}"
    return Bundle(
        version=digest.hexdigest(),
        detail=ExtensionDetail(
            name=name,
            sdk=manifest.sdk,
            entry=f"{prefix}/{manifest.entry}",
            styles=tuple(f"{prefix}/{file}" for file in manifest.files if file.endswith(".css")),
        ),
        directory=assets.directory,
        files=frozenset(manifest.files),
        admin_only=assets.admin_only,
    )


async def load_bundles(*, plugins: Mapping[str, Plugin]) -> dict[str, Bundle]:
    bundles: dict[str, Bundle] = {}
    for name, plugin in plugins.items():
        if isinstance(plugin, DashboardFrontend):
            try:
                bundles[name] = await load_bundle(name=name, frontend=plugin)
            except Exception:
                logger.exception("Skipping dashboard extension %s", name)
    return bundles
