import asyncio
import hashlib
import sys
from enum import StrEnum
from pathlib import Path

from tanuki.errors.avatar import AvatarRenderError
from tanuki.schema.avatar import (
    AvatarAnimal,
    AvatarColor,
    AvatarExtra,
    AvatarEyes,
    AvatarGlasses,
    AvatarHat,
    AvatarMouth,
    BotAvatar,
)

ASSETS = Path(__file__).resolve().parents[1] / "avatars"
RASTERIZER = "tanuki.lib.rasterize"
RENDER_TIMEOUT = 30


def _parts(folder: str, choices: type[StrEnum]) -> dict[str, str]:
    return {choice.value: (ASSETS / folder / f"{choice.value}.svg").read_text().strip() for choice in choices}


LAYERS = {
    "color": _parts(folder="backgrounds", choices=AvatarColor),
    "animal": _parts(folder="animals", choices=AvatarAnimal),
    "eyes": _parts(folder="eyes", choices=AvatarEyes),
    "mouth": _parts(folder="mouths", choices=AvatarMouth),
    "glasses": _parts(folder="glasses", choices=AvatarGlasses),
    "hat": _parts(folder="hats", choices=AvatarHat),
    "extra": _parts(folder="extras", choices=AvatarExtra),
}


def compose_avatar(avatar: BotAvatar) -> str:
    choices = avatar.model_dump(exclude_none=True)
    parts = "".join(options[choices[field]] for field, options in LAYERS.items() if field in choices)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="512" height="512">'
        f"{parts}</svg>"
    )


def avatar_digest(avatar: BotAvatar) -> str:
    return hashlib.sha256(compose_avatar(avatar=avatar).encode()).hexdigest()


def default_avatar(name: str) -> BotAvatar:
    seed = hashlib.sha256(name.encode()).digest()
    animals = tuple(AvatarAnimal)
    colors = tuple(AvatarColor)
    eyes = (AvatarEyes.OPEN, AvatarEyes.SPARKLE, AvatarEyes.HAPPY, AvatarEyes.WINK)
    mouths = (AvatarMouth.CAT, AvatarMouth.GRIN, AvatarMouth.SMILE)
    hats = (AvatarHat.LEAF, AvatarHat.SPROUT, AvatarHat.BEANIE, AvatarHat.YUZU, None, None)
    return BotAvatar(
        animal=animals[int.from_bytes(seed[:4]) % len(animals)],
        color=colors[seed[4] % len(colors)],
        eyes=eyes[seed[5] % len(eyes)],
        mouth=mouths[seed[6] % len(mouths)],
        hat=hats[seed[7] % len(hats)],
    )


async def render_avatar(avatar: BotAvatar, size: int) -> bytes:
    svg = compose_avatar(avatar=avatar)
    process = await asyncio.create_subprocess_exec(
        sys.executable,
        "-m",
        RASTERIZER,
        str(size),
        stdin=asyncio.subprocess.PIPE,
        stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.PIPE,
    )

    try:
        output, errors = await asyncio.wait_for(
            process.communicate(input=svg.encode()), timeout=RENDER_TIMEOUT
        )
    except TimeoutError as error:
        process.kill()
        await process.wait()
        raise AvatarRenderError(reason="the renderer timed out") from error

    if process.returncode != 0:
        raise AvatarRenderError(
            reason=errors.decode(errors="replace").strip() or f"exit {process.returncode}"
        )

    return output
