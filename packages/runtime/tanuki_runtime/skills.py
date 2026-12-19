from base64 import b64decode
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path, PurePosixPath

import anyio

from tanuki_protocol.runtime import Assignment


@asynccontextmanager
async def materialize(job: Assignment) -> AsyncGenerator[Path]:
    async with anyio.TemporaryDirectory(prefix="tanuki-") as temporary:
        root = anyio.Path(temporary) / "skills"
        await root.mkdir()
        for name, encoded in job.skills.items():
            path = PurePosixPath(name)
            if path.is_absolute() or ".." in path.parts or not path.parent.parts or "\\" in name:
                raise ValueError("Invalid skill path")
            target = root / path
            await target.parent.mkdir(parents=True, exist_ok=True)
            await target.write_bytes(b64decode(encoded, validate=True))
        yield Path(root)
