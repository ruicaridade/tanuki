import itertools
import re
import sys
from pathlib import Path

import resvg_py

from tanuki.lib.avatars import compose_avatar
from tanuki.schema.avatar import (
    AvatarColor,
    AvatarEars,
    AvatarExtra,
    AvatarEyes,
    AvatarGlasses,
    AvatarHat,
    AvatarMouth,
    AvatarShape,
    BotAvatar,
)

CELL = 200
GAP = 16
LABEL = 22
OUTER = re.compile(r'^<svg xmlns="http://www.w3.org/2000/svg" ')


def sheet(path: Path, items: list[tuple[str, BotAvatar]], columns: int) -> None:
    rows = (len(items) + columns - 1) // columns
    width = columns * (CELL + GAP) + GAP
    height = rows * (CELL + GAP + LABEL) + GAP
    cells: list[str] = []

    for index, (caption, avatar) in enumerate(items):
        x = GAP + (index % columns) * (CELL + GAP)
        y = GAP + (index // columns) * (CELL + GAP + LABEL)
        inner = OUTER.sub(f'<svg x="{x}" y="{y}" ', compose_avatar(avatar=avatar))
        inner = inner.replace('width="512" height="512"', f'width="{CELL}" height="{CELL}"', 1)
        cells.append(inner)
        cells.append(
            f'<text x="{x + CELL / 2}" y="{y + CELL + 16}" font-family="sans-serif" font-size="13" '
            f'text-anchor="middle" fill="#666666">{caption}</text>'
        )

    document = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<rect width="{width}" height="{height}" fill="#FFFFFF"/>{"".join(cells)}</svg>'
    )
    path.write_bytes(resvg_py.svg_to_bytes(svg_string=document))


def main() -> None:
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    shapes = list(AvatarShape)
    colors = list(AvatarColor)
    sheet(
        path=output / "faces.png",
        items=[
            (
                f"{eyes.value} + {mouth.value}",
                BotAvatar(shape=AvatarShape.ROUND, color=AvatarColor.SKY, eyes=eyes, mouth=mouth),
            )
            for eyes, mouth in itertools.product(AvatarEyes, AvatarMouth)
        ],
        columns=len(AvatarMouth),
    )
    sheet(
        path=output / "ears.png",
        items=[
            (
                f"{ears.value} / {shape.value}",
                BotAvatar(
                    shape=shape,
                    color=colors[index % len(colors)],
                    eyes=AvatarEyes.OPEN,
                    mouth=AvatarMouth.SMILE,
                    ears=ears,
                ),
            )
            for index, (ears, shape) in enumerate(itertools.product(AvatarEars, shapes))
        ],
        columns=len(shapes),
    )
    sheet(
        path=output / "hats.png",
        items=[
            (
                f"{hat.value} / {shape.value}",
                BotAvatar(
                    shape=shape,
                    color=colors[index % len(colors)],
                    eyes=AvatarEyes.OPEN,
                    mouth=AvatarMouth.SMILE,
                    hat=hat,
                ),
            )
            for index, (hat, shape) in enumerate(itertools.product(AvatarHat, shapes))
        ],
        columns=len(shapes),
    )
    extras = [None, *AvatarExtra]
    glasses = [None, *AvatarGlasses]
    toppers: list[tuple[AvatarEars | None, AvatarHat | None]] = [
        (None, None),
        *((ears, None) for ears in AvatarEars),
        *((None, hat) for hat in AvatarHat),
    ]
    eyes_options = list(AvatarEyes)
    mouth_options = [None, *AvatarMouth]
    gallery: list[tuple[str, BotAvatar]] = []

    for index in range(24):
        ears, hat = toppers[(index * 7) % len(toppers)]
        avatar = BotAvatar(
            shape=shapes[(index * 5) % len(shapes)],
            color=colors[(index * 4) % len(colors)],
            eyes=eyes_options[(index * 3) % len(eyes_options)],
            mouth=mouth_options[(index * 5 + 1) % len(mouth_options)],
            glasses=glasses[(index * 3) % len(glasses)] if index % 3 == 0 else None,
            ears=ears,
            hat=hat,
            extra=extras[(index * 2) % len(extras)],
        )
        gallery.append(
            (" ".join(value for value in avatar.model_dump(mode="json").values() if value)[:34], avatar)
        )

    sheet(path=output / "gallery.png", items=gallery, columns=6)


if __name__ == "__main__":
    main()
