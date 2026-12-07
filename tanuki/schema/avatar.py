from enum import StrEnum
from typing import Annotated

from pydantic import Field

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


class AvatarEars(StrEnum):
    CAT = "cat"
    FOX = "fox"
    BUNNY = "bunny"
    BEAR = "bear"
    MOUSE = "mouse"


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
    shape: Annotated[
        AvatarShape,
        Field(
            description=(
                "The body's silhouette. round: a plump circle, slightly fuller at the bottom; squircle: "
                "a soft rounded square; pill: a tall capsule; bean: a lopsided blob leaning to one side; "
                "drop: a teardrop with a soft point on top; ghost: a dome with a wavy hem; onigiri: a "
                "soft rounded triangle, like a rice ball; cloud: a fluffy cloud with lumpy shoulders; "
                "star: a chubby five-pointed star."
            )
        ),
    ]
    color: Annotated[
        AvatarColor,
        Field(
            description=(
                "The body color, on a pale tint of itself. tangerine: warm orange; lemon: sunny yellow; "
                "lime: fresh green; mint: teal green; sky: bright blue; grape: lavender purple; rose: "
                "pink; cocoa: warm brown; slate: muted blue-grey."
            )
        ),
    ]
    eyes: Annotated[
        AvatarEyes,
        Field(
            description=(
                "The eyes. open: tall ovals with a highlight; wide: big round eyes; sparkle: shiny eyes "
                "with two highlights; happy: closed upward arcs, like laughing; closed: closed downward "
                "arcs, sleeping or calm; wink: one open, one winking; lidded: half-closed, knowing; "
                "dots: small plain dots."
            )
        ),
    ]
    mouth: Annotated[
        AvatarMouth | None,
        Field(
            description=(
                "Optional mouth; leave it out for a quiet, mouthless look. smile: a small smile; grin: "
                "an open laugh with a tongue; oh: a small round mouth; smirk: a lopsided smirk; flat: a "
                "neutral line; cat: a cat-like w; blep: a smile with the tongue poking out; fang: a "
                "smile with one little fang."
            )
        ),
    ] = None
    glasses: Annotated[
        AvatarGlasses | None,
        Field(
            description=(
                "Optional glasses. round: thin round frames; square: soft rectangular frames; shades: "
                "dark sunglasses; hearts: pink heart-shaped lenses."
            )
        ),
    ] = None
    ears: Annotated[
        AvatarEars | None,
        Field(
            description=(
                "Optional ears in the body color, growing from the top of the head. cat: pointed with "
                "pink insides; fox: tall and pointed; bunny: long upright ears; bear: small round ears; "
                "mouse: big round ears with pink insides. Ears and a hat can be worn together, but one "
                "topper usually reads better."
            )
        ),
    ] = None
    hat: Annotated[
        AvatarHat | None,
        Field(
            description=(
                "Optional hat, in fixed colors, so avoid one that matches the body. party: tilted blue "
                "striped cone with a pink pompom; beanie: red knit beanie with a cream pompom; tophat: "
                "black top hat with a red band; crown: small gold crown with gems; cap: blue baseball "
                "cap with the visor to the side; beret: tilted purple beret; wizard: purple wizard hat "
                "with a bent tip and gold stars; chef: white puffy chef's hat; sprout: two green leaves "
                "growing from the head; antenna: a curly antenna with a pink bulb."
            )
        ),
    ] = None
    extra: Annotated[
        AvatarExtra | None,
        Field(
            description=(
                "Optional finishing touch. blush: pink cheeks; bowtie: red bow tie below the face; "
                "flower: small white flower beside the head; freckles: freckles on the cheeks."
            )
        ),
    ] = None


class AvatarSwatch(Schema):
    body: str
    background: str
