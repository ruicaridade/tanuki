from enum import StrEnum

from tanuki.schema.base import Schema


class AvatarShape(StrEnum):
    ROUND = "round"
    SQUIRCLE = "squircle"
    PILL = "pill"
    BEAN = "bean"
    DROP = "drop"
    GHOST = "ghost"
    ONIGIRI = "onigiri"
    CLOUD = "cloud"
    STAR = "star"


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


class AvatarFace(StrEnum):
    CONTENT = "content"
    JOYFUL = "joyful"
    SLEEPY = "sleepy"
    WINK = "wink"
    SURPRISED = "surprised"
    SMUG = "smug"


class AvatarGlasses(StrEnum):
    ROUND = "round"
    SQUARE = "square"
    SHADES = "shades"
    HEARTS = "hearts"


class AvatarHat(StrEnum):
    PARTY = "party"
    BEANIE = "beanie"
    TOPHAT = "tophat"
    CROWN = "crown"
    CAP = "cap"
    BERET = "beret"
    WIZARD = "wizard"
    CHEF = "chef"
    SPROUT = "sprout"
    ANTENNA = "antenna"


class AvatarExtra(StrEnum):
    BLUSH = "blush"
    BOWTIE = "bowtie"
    FLOWER = "flower"
    FRECKLES = "freckles"


class BotAvatar(Schema):
    shape: AvatarShape
    color: AvatarColor
    face: AvatarFace
    glasses: AvatarGlasses | None = None
    hat: AvatarHat | None = None
    extra: AvatarExtra | None = None


class AvatarSwatch(Schema):
    body: str
    background: str
