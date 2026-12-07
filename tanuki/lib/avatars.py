import hashlib
import re
from enum import StrEnum
from pathlib import Path

from pydantic import TypeAdapter

from tanuki.schema.avatar import (
    AvatarColor,
    AvatarExtra,
    AvatarFace,
    AvatarGlasses,
    AvatarHat,
    AvatarShape,
    AvatarSwatch,
    BotAvatar,
)

ASSETS = Path(__file__).resolve().parents[1] / "avatars"
REFERENCE_CROWN = 150
CANVAS = 512
UNDER_FACE = frozenset({AvatarExtra.BLUSH, AvatarExtra.FRECKLES})
ON_HAT = frozenset({AvatarExtra.FLOWER})
ROOT_TAG = re.compile(r"^<svg[^>]*>|</svg>\s*$")
CROWN = re.compile(r'data-crown="(\d+)"')
HAT_SCALE = re.compile(r'data-hat-scale="([\d.]+)"')


def _parts[Part: StrEnum](kind: str, choices: type[Part]) -> dict[Part, str]:
    return {choice: (ASSETS / kind / f"{choice.value}.svg").read_text() for choice in choices}


def _inner(document: str) -> str:
    return ROOT_TAG.sub("", document.strip()).strip()


def _fit(document: str) -> str:
    crown = CROWN.search(document)
    scale = HAT_SCALE.search(document)

    if crown is None or scale is None:
        raise ValueError("avatar shapes need data-crown and data-hat-scale")

    return f"translate(256 {crown.group(1)}) scale({scale.group(1)}) translate(-256 -{REFERENCE_CROWN})"


SHAPES = _parts(kind="shapes", choices=AvatarShape)
FACES = _parts(kind="faces", choices=AvatarFace)
GLASSES = _parts(kind="glasses", choices=AvatarGlasses)
HATS = _parts(kind="hats", choices=AvatarHat)
EXTRAS = _parts(kind="extras", choices=AvatarExtra)
PALETTE = TypeAdapter(dict[AvatarColor, AvatarSwatch]).validate_json((ASSETS / "palette.json").read_text())
HAT_PLACEMENTS = {shape: _fit(document=document) for shape, document in SHAPES.items()}
DEFAULT_SHAPES = list(AvatarShape)
DEFAULT_COLORS = list(AvatarColor)


def compose_avatar(avatar: BotAvatar) -> str:
    swatch = PALETTE[avatar.color]
    placement = HAT_PLACEMENTS[avatar.shape]
    layers = [
        f'<rect width="{CANVAS}" height="{CANVAS}" fill="{swatch.background}"/>',
        f'<g color="{swatch.body}">{_inner(document=SHAPES[avatar.shape])}</g>',
    ]

    if avatar.extra in UNDER_FACE:
        layers.append(_inner(document=EXTRAS[avatar.extra]))

    layers.append(_inner(document=FACES[avatar.face]))

    if avatar.glasses is not None:
        layers.append(_inner(document=GLASSES[avatar.glasses]))

    if avatar.extra is not None and avatar.extra not in UNDER_FACE | ON_HAT:
        layers.append(_inner(document=EXTRAS[avatar.extra]))

    if avatar.hat is not None:
        layers.append(f'<g transform="{placement}">{_inner(document=HATS[avatar.hat])}</g>')

    if avatar.extra in ON_HAT:
        layers.append(f'<g transform="{placement}">{_inner(document=EXTRAS[avatar.extra])}</g>')

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {CANVAS} {CANVAS}" '
        f'width="{CANVAS}" height="{CANVAS}">{"".join(layers)}</svg>'
    )


def default_avatar(name: str) -> BotAvatar:
    seed = hashlib.sha256(name.encode()).digest()
    return BotAvatar(
        shape=DEFAULT_SHAPES[seed[0] % len(DEFAULT_SHAPES)],
        color=DEFAULT_COLORS[seed[1] % len(DEFAULT_COLORS)],
        face=AvatarFace.CONTENT,
    )
