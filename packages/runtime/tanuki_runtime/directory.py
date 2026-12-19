from hashlib import sha256
from pathlib import Path

import anyio


async def directory(root: Path, session: str) -> Path:
    folder = anyio.Path(root) / sha256(session.encode()).hexdigest()
    await folder.mkdir(parents=True, exist_ok=True, mode=0o700)
    if await folder.is_symlink():
        raise ValueError("Invalid workspace")
    return Path(folder)
