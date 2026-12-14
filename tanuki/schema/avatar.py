from enum import StrEnum
from typing import Annotated

from pydantic import Field, model_validator

from tanuki.schema.base import Schema


class AvatarAnimal(StrEnum):
    TANUKI = "tanuki"
    FOX = "fox"
    CAT = "cat"
    SHIBA = "shiba"
    BUNNY = "bunny"
    PANDA = "panda"
    BEAR = "bear"
    KOALA = "koala"
    OTTER = "otter"
    TIGER = "tiger"
    RED_PANDA = "red_panda"
    MOUSE = "mouse"
    FROG = "frog"
    AXOLOTL = "axolotl"
    PENGUIN = "penguin"
    SEAL = "seal"


class AvatarColor(StrEnum):
    TANGERINE = "tangerine"
    LEMON = "lemon"
    LIME = "lime"
    MINT = "mint"
    SKY = "sky"
    GRAPE = "grape"
    ROSE = "rose"
    COCOA = "cocoa"
    SLATE = "slate"


class AvatarEyes(StrEnum):
    OPEN = "open"
    WIDE = "wide"
    SPARKLE = "sparkle"
    HAPPY = "happy"
    CLOSED = "closed"
    WINK = "wink"
    LIDDED = "lidded"
    DOTS = "dots"


class AvatarMouth(StrEnum):
    SMILE = "smile"
    GRIN = "grin"
    OH = "oh"
    SMIRK = "smirk"
    FLAT = "flat"
    CAT = "cat"
    BLEP = "blep"
    FANG = "fang"


class AvatarGlasses(StrEnum):
    ROUND = "round"
    SQUARE = "square"
    SHADES = "shades"
    HEARTS = "hearts"


class AvatarHat(StrEnum):
    LEAF = "leaf"
    SPROUT = "sprout"
    DUCK = "duck"
    YUZU = "yuzu"
    BERET = "beret"
    BEANIE = "beanie"
    WIZARD = "wizard"
    CROWN = "crown"
    CAP = "cap"
    PARTY = "party"
    TOPHAT = "tophat"
    CHEF = "chef"
    ANTENNA = "antenna"


class AvatarExtra(StrEnum):
    BOWTIE = "bowtie"
    SCARF = "scarf"
    BELL = "bell"
    BANDANA = "bandana"
    FLOWER = "flower"
    STAR = "star"
    BLUSH = "blush"
    FRECKLES = "freckles"


class AvatarStyle(Schema):
    color: Annotated[AvatarColor, Field(description="Pastel backdrop behind the animal.")] = AvatarColor.MINT
    eyes: AvatarEyes = AvatarEyes.OPEN
    mouth: AvatarMouth | None = AvatarMouth.SMILE
    glasses: AvatarGlasses | None = None
    hat: AvatarHat | None = None
    extra: AvatarExtra | None = None


class LegacyAvatar(AvatarStyle):
    shape: str
    ears: str | None = None


SHAPE_ANIMALS = {
    "round": AvatarAnimal.TANUKI,
    "squircle": AvatarAnimal.TIGER,
    "pill": AvatarAnimal.BUNNY,
    "bean": AvatarAnimal.OTTER,
    "drop": AvatarAnimal.FOX,
    "ghost": AvatarAnimal.SEAL,
    "onigiri": AvatarAnimal.PENGUIN,
    "cloud": AvatarAnimal.KOALA,
    "star": AvatarAnimal.RED_PANDA,
}


class BotAvatar(AvatarStyle):
    animal: AvatarAnimal

    @model_validator(mode="before")
    @classmethod
    def upgrade_shape(cls, value: object) -> object:
        if not isinstance(value, dict) or "shape" not in value:
            return value

        previous = LegacyAvatar.model_validate(value)
        animal = SHAPE_ANIMALS.get(previous.shape)

        if animal is None:
            raise ValueError("Unknown avatar shape")

        if previous.ears is not None:
            animal = AvatarAnimal(previous.ears)

        return previous.model_dump(exclude={"shape", "ears"}) | {"animal": animal}
