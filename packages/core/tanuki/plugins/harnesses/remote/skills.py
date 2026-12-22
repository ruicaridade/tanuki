from base64 import b64encode

import anyio

from tanuki.errors.harness import HarnessRequestError
from tanuki.lib.turns.harness import HarnessTurn

LIMIT = 16 * 1024 * 1024


async def bundle(turn: HarnessTurn) -> dict[str, str]:
    files: dict[str, str] = {}
    reserved: set[str] = set()
    size = 0

    def include(path: str, data: bytes) -> None:
        nonlocal size
        size += len(data)
        if size > LIMIT:
            raise HarnessRequestError("Skill bundle exceeds the runtime limit")
        files[path] = b64encode(data).decode()

    for source in turn.skills:
        directory = anyio.Path(source)
        async for skill in directory.iterdir():
            if skill.name in reserved or await skill.is_symlink() or not await (skill / "SKILL.md").is_file():
                continue
            reserved.add(skill.name)
            async for path in skill.rglob("*"):
                if await path.is_symlink() or not await path.is_file():
                    continue
                if (await path.stat()).st_size > LIMIT - size:
                    raise HarnessRequestError("Skill bundle exceeds the runtime limit")
                include(path=path.relative_to(directory).as_posix(), data=await path.read_bytes())
    for library in turn.libraries:
        names: set[str] = set()
        for filename, data in library.files.items():
            relative = filename.removeprefix("/skills/")
            name = relative.partition("/")[0]
            if name not in reserved:
                include(path=relative, data=data)
                names.add(name)
        reserved.update(names)
    return files
