import asyncio
import hashlib
import math
import re
import sys
from dataclasses import dataclass
from enum import StrEnum
from pathlib import Path

from pydantic import TypeAdapter

from tanuki.errors.avatar import AvatarRenderError
from tanuki.schema.avatar import (
    AvatarColor,
    AvatarEars,
    AvatarExtra,
    AvatarEyes,
    AvatarGlasses,
    AvatarHat,
    AvatarMouth,
    AvatarShape,
    AvatarSwatch,
    BotAvatar,
)

ASSETS = Path(__file__).resolve().parents[1] / "avatars"
REFERENCE_CROWN = 150
RASTERIZER = "tanuki.lib.rasterize"
RENDER_TIMEOUT = 30
CENTER = 256
CANVAS = 512
PADDING = 0.06
UNDER_FACE = frozenset({AvatarExtra.BLUSH, AvatarExtra.FRECKLES})
ON_HAT = frozenset({AvatarExtra.FLOWER})
ROOT_TAG = re.compile(r"^<svg[^>]*>|</svg>\s*$")
EAR_VALUES = 6
NUMBERS = re.compile(r"-?\d+(?:\.\d+)?")


@dataclass(frozen=True)
class Box:
    left: float
    top: float
    right: float
    bottom: float

    def union(self, other: Box) -> Box:
        return Box(
            left=min(self.left, other.left),
            top=min(self.top, other.top),
            right=max(self.right, other.right),
            bottom=max(self.bottom, other.bottom),
        )


@dataclass(frozen=True)
class Part:
    body: str
    bounds: Box | None


@dataclass(frozen=True)
class Ear:
    x: float
    y: float
    angle: float


@dataclass(frozen=True)
class Shape:
    body: str
    bounds: Box
    crown: float
    hat_scale: float
    ears: tuple[Ear, Ear]


def _attribute(document: str, name: str) -> list[float]:
    found = re.search(rf'{name}="([^"]*)"', document)
    return [] if found is None else [float(value) for value in NUMBERS.findall(found.group(1))]


def _box(values: list[float]) -> Box | None:
    return Box(left=values[0], top=values[1], right=values[2], bottom=values[3]) if values else None


def _read[Choice: StrEnum](kind: str, choices: type[Choice]) -> dict[Choice, Part]:
    parts: dict[Choice, Part] = {}

    for choice in choices:
        document = (ASSETS / kind / f"{choice.value}.svg").read_text()
        body = ROOT_TAG.sub("", document.strip()).strip()
        parts[choice] = Part(body=body, bounds=_box(values=_attribute(document=document, name="data-bounds")))

    return parts


def _read_shapes() -> dict[AvatarShape, Shape]:
    shapes: dict[AvatarShape, Shape] = {}

    for choice in AvatarShape:
        document = (ASSETS / "shapes" / f"{choice.value}.svg").read_text()
        bounds = _box(values=_attribute(document=document, name="data-bounds"))
        ears = _attribute(document=document, name="data-ears")

        if bounds is None or len(ears) != EAR_VALUES:
            raise ValueError(f"avatar shape {choice.value!r} needs data-bounds and data-ears")

        shapes[choice] = Shape(
            body=ROOT_TAG.sub("", document.strip()).strip(),
            bounds=bounds,
            crown=_attribute(document=document, name="data-crown")[0],
            hat_scale=_attribute(document=document, name="data-hat-scale")[0],
            ears=(Ear(x=ears[0], y=ears[1], angle=ears[2]), Ear(x=ears[3], y=ears[4], angle=ears[5])),
        )

    return shapes


SHAPES = _read_shapes()
EYES = _read(kind="eyes", choices=AvatarEyes)
MOUTHS = _read(kind="mouths", choices=AvatarMouth)
GLASSES = _read(kind="glasses", choices=AvatarGlasses)
EARS = _read(kind="ears", choices=AvatarEars)
HATS = _read(kind="hats", choices=AvatarHat)
EXTRAS = _read(kind="extras", choices=AvatarExtra)
PALETTE = TypeAdapter(dict[AvatarColor, AvatarSwatch]).validate_json((ASSETS / "palette.json").read_text())
DEFAULT_SHAPES = list(AvatarShape)
DEFAULT_COLORS = list(AvatarColor)


def _hat_transform(shape: Shape) -> str:
    return (
        f"translate({CENTER} {shape.crown}) scale({shape.hat_scale}) translate(-{CENTER} -{REFERENCE_CROWN})"
    )


def _hat_box(shape: Shape, bounds: Box) -> Box:
    return Box(
        left=CENTER + shape.hat_scale * (bounds.left - CENTER),
        top=shape.crown + shape.hat_scale * (bounds.top - REFERENCE_CROWN),
        right=CENTER + shape.hat_scale * (bounds.right - CENTER),
        bottom=shape.crown + shape.hat_scale * (bounds.bottom - REFERENCE_CROWN),
    )


def _ear_box(ear: Ear, bounds: Box, mirrored: bool) -> Box:
    radians = math.radians(ear.angle)
    corners = [
        (-x if mirrored else x, y) for x in (bounds.left, bounds.right) for y in (bounds.top, bounds.bottom)
    ]
    placed = [
        (
            ear.x + x * math.cos(radians) - y * math.sin(radians),
            ear.y + x * math.sin(radians) + y * math.cos(radians),
        )
        for x, y in corners
    ]
    return Box(
        left=min(x for x, _ in placed),
        top=min(y for _, y in placed),
        right=max(x for x, _ in placed),
        bottom=max(y for _, y in placed),
    )


def compose_avatar(avatar: BotAvatar) -> str:
    swatch = PALETTE[avatar.color]
    shape = SHAPES[avatar.shape]
    frame = shape.bounds
    body = [shape.body]
    layers: list[str] = []

    if avatar.ears is not None:
        ear = EARS[avatar.ears]
        left, right = shape.ears
        body = [
            f'<g transform="translate({left.x} {left.y}) rotate({left.angle})">{ear.body}</g>',
            f'<g transform="translate({right.x} {right.y}) rotate({right.angle}) scale(-1 1)">{ear.body}</g>',
            shape.body,
        ]

        if ear.bounds is not None:
            frame = frame.union(_ear_box(ear=left, bounds=ear.bounds, mirrored=False))
            frame = frame.union(_ear_box(ear=right, bounds=ear.bounds, mirrored=True))

    if avatar.extra in UNDER_FACE:
        layers.append(EXTRAS[avatar.extra].body)

    layers.append(EYES[avatar.eyes].body)

    if avatar.mouth is not None:
        layers.append(MOUTHS[avatar.mouth].body)

    if avatar.glasses is not None:
        layers.append(GLASSES[avatar.glasses].body)

    if avatar.extra is not None and avatar.extra not in UNDER_FACE | ON_HAT:
        extra = EXTRAS[avatar.extra]
        layers.append(extra.body)
        frame = frame if extra.bounds is None else frame.union(extra.bounds)

    worn = [
        *([] if avatar.hat is None else [HATS[avatar.hat]]),
        *([EXTRAS[avatar.extra]] if avatar.extra in ON_HAT else []),
    ]

    for item in worn:
        layers.append(f'<g transform="{_hat_transform(shape=shape)}">{item.body}</g>')
        frame = frame if item.bounds is None else frame.union(_hat_box(shape=shape, bounds=item.bounds))

    side = max(frame.right - frame.left, frame.bottom - frame.top) * (1 + 2 * PADDING)
    left = (frame.left + frame.right - side) / 2
    top = (frame.top + frame.bottom - side) / 2
    view = f"{left:.1f} {top:.1f} {side:.1f} {side:.1f}"
    background = (
        f'<rect x="{left:.1f}" y="{top:.1f}" width="{side:.1f}" height="{side:.1f}" '
        f'fill="{swatch.background}"/>'
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}" width="{CANVAS}" height="{CANVAS}">'
        f'{background}<g color="{swatch.body}">{"".join(body)}</g>{"".join(layers)}</svg>'
    )


def avatar_digest(avatar: BotAvatar) -> str:
    return hashlib.sha256(compose_avatar(avatar=avatar).encode()).hexdigest()


def default_avatar(name: str) -> BotAvatar:
    seed = hashlib.sha256(name.encode()).digest()
    return BotAvatar(
        shape=DEFAULT_SHAPES[seed[0] % len(DEFAULT_SHAPES)],
        color=DEFAULT_COLORS[seed[1] % len(DEFAULT_COLORS)],
        eyes=AvatarEyes.OPEN,
        mouth=AvatarMouth.SMILE,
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
