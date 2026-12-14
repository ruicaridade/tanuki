import itertools
import re
import sys
from pathlib import Path

import resvg_py

from tanuki.lib.avatars import compose_avatar
from tanuki.schema.avatar import AvatarAnimal as Animal
from tanuki.schema.avatar import AvatarColor as Color
from tanuki.schema.avatar import AvatarExtra as Extra
from tanuki.schema.avatar import AvatarEyes as Eyes
from tanuki.schema.avatar import AvatarGlasses as Glasses
from tanuki.schema.avatar import AvatarHat as Hat
from tanuki.schema.avatar import AvatarMouth as Mouth
from tanuki.schema.avatar import BotAvatar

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


def gallery() -> list[tuple[str, BotAvatar]]:
    looks = (
        (Animal.TANUKI, Color.MINT, Eyes.OPEN, Mouth.CAT, Hat.LEAF, None, None),
        (Animal.FOX, Color.SKY, Eyes.HAPPY, Mouth.GRIN, Hat.SPROUT, Extra.SCARF, None),
        (Animal.CAT, Color.GRAPE, Eyes.SPARKLE, Mouth.BLEP, None, Extra.FLOWER, None),
        (Animal.SHIBA, Color.ROSE, Eyes.WINK, Mouth.SMILE, Hat.CAP, Extra.BANDANA, None),
        (Animal.BUNNY, Color.LEMON, Eyes.CLOSED, Mouth.CAT, Hat.YUZU, None, None),
        (Animal.PANDA, Color.LIME, Eyes.OPEN, Mouth.SMILE, Hat.BERET, Extra.BOWTIE, Glasses.ROUND),
        (Animal.BEAR, Color.SKY, Eyes.LIDDED, Mouth.SMIRK, Hat.WIZARD, None, None),
        (Animal.KOALA, Color.TANGERINE, Eyes.DOTS, Mouth.OH, Hat.CROWN, Extra.STAR, None),
        (Animal.OTTER, Color.GRAPE, Eyes.WIDE, Mouth.GRIN, Hat.CHEF, Extra.FRECKLES, None),
        (Animal.TIGER, Color.MINT, Eyes.HAPPY, Mouth.FANG, None, Extra.BELL, Glasses.SHADES),
        (Animal.RED_PANDA, Color.LEMON, Eyes.WINK, Mouth.BLEP, Hat.DUCK, Extra.SCARF, None),
        (Animal.MOUSE, Color.ROSE, Eyes.OPEN, Mouth.CAT, Hat.TOPHAT, Extra.BOWTIE, Glasses.SQUARE),
        (Animal.FROG, Color.SKY, Eyes.HAPPY, Mouth.GRIN, Hat.PARTY, Extra.BLUSH, None),
        (Animal.AXOLOTL, Color.GRAPE, Eyes.SPARKLE, Mouth.SMILE, Hat.ANTENNA, None, None),
        (Animal.PENGUIN, Color.TANGERINE, Eyes.OPEN, None, Hat.BEANIE, Extra.SCARF, None),
        (Animal.SEAL, Color.MINT, Eyes.DOTS, Mouth.CAT, None, Extra.FLOWER, Glasses.HEARTS),
    )
    return [
        (
            animal.value.replace("_", " ").title(),
            BotAvatar(
                animal=animal, color=color, eyes=eyes, mouth=mouth, hat=hat, extra=extra, glasses=glasses
            ),
        )
        for animal, color, eyes, mouth, hat, extra, glasses in looks
    ]


def main() -> None:
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    sheet(path=output / "gallery.png", items=gallery(), columns=4)
    sheet(
        path=output / "faces.png",
        items=[
            (
                f"{eyes.value} + {mouth.value}",
                BotAvatar(animal=Animal.TANUKI, eyes=eyes, mouth=mouth),
            )
            for eyes, mouth in itertools.product(Eyes, Mouth)
        ],
        columns=len(Mouth),
    )
    sheet(
        path=output / "hats.png",
        items=[
            (
                f"{hat.value} / {animal.value}",
                BotAvatar(animal=animal, hat=hat),
            )
            for hat, animal in itertools.product(Hat, Animal)
        ],
        columns=len(Animal),
    )


if __name__ == "__main__":
    main()
