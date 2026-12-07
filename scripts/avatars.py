import io
import json
import math
import sys
from collections.abc import Callable
from pathlib import Path

import resvg_py
from PIL import Image

type Point = tuple[float, float]
type Segment = tuple[Point, Point, Point, Point]
type Parts = dict[str, list[str]]

INK = "#241F31"
CREAM = "#FFF7EC"
R = 150
LEFT_EYE = 212
RIGHT_EYE = 300
EYE_Y = 322
MEASURE_SIZE = 768
EAR_ANGLES = {"star": 36.0, "onigiri": 24.0, "drop": 28.0, "pill": 30.0}
DEFAULT_EAR_ANGLE = 36.0
CROWN_TOLERANCE = 4
EAR_SINK = 16.0
EAR_LEAN = 0.65


def fmt(value: float) -> str:
    text = f"{value:.1f}"
    return text.removesuffix(".0")


def pt(point: Point) -> str:
    return f"{fmt(point[0])} {fmt(point[1])}"


def mix(*pairs: tuple[float, Point]) -> Point:
    return (
        sum(weight * point[0] for weight, point in pairs),
        sum(weight * point[1] for weight, point in pairs),
    )


def bspline(control: list[Point]) -> tuple[str, list[Segment]]:
    count = len(control)
    segments: list[Segment] = []

    for index in range(count):
        p0, p1, p2, p3 = (control[(index + offset) % count] for offset in (-1, 0, 1, 2))
        segments.append(
            (
                mix((1 / 6, p0), (4 / 6, p1), (1 / 6, p2)),
                mix((2 / 3, p1), (1 / 3, p2)),
                mix((1 / 3, p1), (2 / 3, p2)),
                mix((1 / 6, p1), (4 / 6, p2), (1 / 6, p3)),
            )
        )

    path = f"M{pt(segments[0][0])} " + " ".join(f"C{pt(b1)} {pt(b2)} {pt(b3)}" for _, b1, b2, b3 in segments)
    return path + "Z", segments


def through(points: list[Point], tension: float = 1 / 6) -> tuple[str, list[Segment]]:
    count = len(points)
    segments: list[Segment] = []

    for index in range(count):
        p0, p1, p2, p3 = (points[(index + offset) % count] for offset in (-1, 0, 1, 2))
        c1 = (p1[0] + (p2[0] - p0[0]) * tension, p1[1] + (p2[1] - p0[1]) * tension)
        c2 = (p2[0] - (p3[0] - p1[0]) * tension, p2[1] - (p3[1] - p1[1]) * tension)
        segments.append((p1, c1, c2, p2))

    path = f"M{pt(points[0])} " + " ".join(f"C{pt(c1)} {pt(c2)} {pt(p2)}" for _, c1, c2, p2 in segments)
    return path + "Z", segments


def superellipse(
    center: Point, radii: Point, top: float = 2.4, bottom: float = 2.4, count: int = 72
) -> tuple[str, list[Segment]]:
    points: list[Point] = []

    for index in range(count):
        angle = 2 * math.pi * index / count
        cosine, sine = math.cos(angle), math.sin(angle)
        exponent = bottom if sine > 0 else top
        points.append(
            (
                center[0] + radii[0] * math.copysign(abs(cosine) ** (2 / exponent), cosine),
                center[1] + radii[1] * math.copysign(abs(sine) ** (2 / exponent), sine),
            )
        )

    return through(points=points)


def grow(points: list[Point], factor: float = 1.14, rise: float = 18) -> list[Point]:
    return [(256 + (x - 256) * factor, 300 + (y - 300) * factor + rise) for x, y in points]


def polar(center: Point, radius: Callable[[int], float], count: int) -> list[Point]:
    return [
        (
            center[0] + radius(index) * math.cos(-math.pi / 2 + 2 * math.pi * index / count),
            center[1] + radius(index) * math.sin(-math.pi / 2 + 2 * math.pi * index / count),
        )
        for index in range(count)
    ]


def sample(segments: list[Segment], steps: int = 40) -> list[Point]:
    points: list[Point] = []

    for b0, b1, b2, b3 in segments:
        for step in range(steps):
            t = step / steps
            u = 1 - t
            points.append(
                (
                    u**3 * b0[0] + 3 * u * u * t * b1[0] + 3 * u * t * t * b2[0] + t**3 * b3[0],
                    u**3 * b0[1] + 3 * u * u * t * b1[1] + 3 * u * t * t * b2[1] + t**3 * b3[1],
                )
            )

    return points


def span(points: list[Point], y: float) -> tuple[float, float]:
    crossings = [
        x1 + (y - y1) * (x2 - x1) / (y2 - y1)
        for (x1, y1), (x2, y2) in zip(points, [*points[1:], points[0]], strict=True)
        if (y1 - y) * (y2 - y) <= 0 and y1 != y2
    ]
    return min(crossings), max(crossings)


def document(body: list[str], attributes: str = "", view: str = "0 0 512 512") -> str:
    lines = "\n".join(f"  {line}" for line in body)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}"{attributes}>\n{lines}\n</svg>\n'


def measure(body: list[str], origin: float) -> tuple[float, float, float, float]:
    view = f"{fmt(origin)} {fmt(origin)} {MEASURE_SIZE} {MEASURE_SIZE}"
    png = resvg_py.svg_to_bytes(
        svg_string=document(body=body, view=view),
        width=MEASURE_SIZE,
        height=MEASURE_SIZE,
        skip_system_fonts=True,
    )
    box = Image.open(io.BytesIO(png)).getchannel("A").getbbox()

    if box is None:
        raise ValueError("an avatar part draws nothing")

    left, top, right, bottom = box
    return (origin + left, origin + top, origin + right, origin + bottom)


def bounds_attribute(box: tuple[float, float, float, float]) -> str:
    return f' data-bounds="{" ".join(fmt(value) for value in box)}"'


def ear_anchor(points: list[Point], side: int, angle: float) -> tuple[float, float, float]:
    top = min(y for _, y in points)
    bottom = max(y for _, y in points)
    center = (256.0, (top + bottom) / 2)
    target = (side * math.sin(math.radians(angle)), -math.cos(math.radians(angle)))

    def alignment(index: int) -> float:
        x, y = points[index]
        length = math.hypot(x - center[0], y - center[1])
        return ((x - center[0]) * target[0] + (y - center[1]) * target[1]) / length

    index = max(range(len(points)), key=alignment)
    before, after = points[index - 1], points[(index + 1) % len(points)]
    tangent = (after[0] - before[0], after[1] - before[1])
    normal = (tangent[1], -tangent[0])
    outward = (points[index][0] - center[0], points[index][1] - center[1])

    if normal[0] * outward[0] + normal[1] * outward[1] < 0:
        normal = (-normal[0], -normal[1])

    length = math.hypot(*normal)
    normal = (normal[0] / length, normal[1] / length)
    lean = math.degrees(math.atan2(normal[0], -normal[1])) * EAR_LEAN
    x = points[index][0] - normal[0] * EAR_SINK
    y = points[index][1] - normal[1] * EAR_SINK
    return x, y, lean


def build_shapes() -> dict[str, tuple[str, list[Segment]]]:
    return {
        "round": superellipse(center=(256, 318), radii=(158, 150), top=2.05, bottom=2.35),
        "squircle": superellipse(center=(256, 318), radii=(156, 148), top=4.0, bottom=4.4),
        "pill": superellipse(center=(256, 316), radii=(124, 160), top=2.3, bottom=2.5),
        "bean": bspline(
            control=grow(
                points=[
                    (150, 250),
                    (196, 156),
                    (300, 150),
                    (380, 212),
                    (392, 330),
                    (330, 436),
                    (200, 446),
                    (128, 380),
                ]
            )
        ),
        "drop": bspline(
            control=grow(
                points=[
                    (256, 128),
                    (300, 150),
                    (382, 270),
                    (392, 372),
                    (320, 446),
                    (192, 446),
                    (120, 372),
                    (130, 270),
                    (212, 150),
                ]
            )
        ),
        "ghost": bspline(
            control=grow(
                points=[
                    (256, 150),
                    (370, 158),
                    (386, 300),
                    (392, 436),
                    (352, 420),
                    (322, 446),
                    (288, 422),
                    (256, 446),
                    (224, 422),
                    (190, 446),
                    (160, 420),
                    (120, 436),
                    (126, 300),
                    (142, 158),
                ]
            )
        ),
        "onigiri": bspline(
            control=grow(
                points=[(256, 142), (310, 160), (420, 396), (398, 444), (114, 444), (92, 396), (202, 160)]
            )
        ),
        "cloud": bspline(
            control=grow(
                points=[
                    (256, 158),
                    (318, 160),
                    (340, 226),
                    (404, 238),
                    (412, 336),
                    (388, 430),
                    (124, 430),
                    (100, 336),
                    (108, 238),
                    (172, 226),
                    (194, 160),
                ]
            )
        ),
        "star": through(
            points=polar(center=(256, 330), radius=lambda index: 186 if index % 2 == 0 else 116, count=10),
            tension=0.24,
        ),
    }


def oval_eye(x: float) -> list[str]:
    return [
        f'<ellipse cx="{x}" cy="{EYE_Y}" rx="19" ry="28" fill="{INK}"/>',
        f'<circle cx="{x + 6}" cy="{EYE_Y - 11}" r="7" fill="#FFFFFF"/>',
    ]


def happy_eye(x: float) -> str:
    return f'<path d="M{x - 19} {EYE_Y + 10} C{x - 13} {EYE_Y - 15} {x + 13} {EYE_Y - 15} {x + 19} {EYE_Y + 10}" fill="none" stroke="{INK}" stroke-width="12" stroke-linecap="round"/>'


def closed_eye(x: float) -> str:
    return f'<path d="M{x - 19} {EYE_Y} C{x - 13} {EYE_Y + 18} {x + 13} {EYE_Y + 18} {x + 19} {EYE_Y}" fill="none" stroke="{INK}" stroke-width="11" stroke-linecap="round"/>'


def lidded_eye(x: float) -> str:
    return f'<path d="M{x - 20} {EYE_Y - 4} C{x - 10} {EYE_Y - 9} {x + 10} {EYE_Y - 9} {x + 20} {EYE_Y - 4} C{x + 20} {EYE_Y + 17} {x + 10} {EYE_Y + 25} {x} {EYE_Y + 25} C{x - 10} {EYE_Y + 25} {x - 20} {EYE_Y + 17} {x - 20} {EYE_Y - 4}Z" fill="{INK}"/>'


def wide_eye(x: float) -> list[str]:
    return [
        f'<circle cx="{x}" cy="{EYE_Y}" r="22" fill="{INK}"/>',
        f'<circle cx="{x + 7}" cy="{EYE_Y - 8}" r="7" fill="#FFFFFF"/>',
    ]


def sparkle_eye(x: float) -> list[str]:
    return [
        f'<ellipse cx="{x}" cy="{EYE_Y}" rx="21" ry="27" fill="{INK}"/>',
        f'<circle cx="{x + 7}" cy="{EYE_Y - 9}" r="8.5" fill="#FFFFFF"/>',
        f'<circle cx="{x - 7}" cy="{EYE_Y + 11}" r="4" fill="#FFFFFF"/>',
    ]


def build_eyes() -> Parts:
    return {
        "open": oval_eye(x=LEFT_EYE) + oval_eye(x=RIGHT_EYE),
        "wide": wide_eye(x=LEFT_EYE) + wide_eye(x=RIGHT_EYE),
        "sparkle": sparkle_eye(x=LEFT_EYE) + sparkle_eye(x=RIGHT_EYE),
        "happy": [happy_eye(x=LEFT_EYE), happy_eye(x=RIGHT_EYE)],
        "closed": [closed_eye(x=LEFT_EYE), closed_eye(x=RIGHT_EYE)],
        "wink": [*oval_eye(x=LEFT_EYE), happy_eye(x=RIGHT_EYE)],
        "lidded": [lidded_eye(x=LEFT_EYE), lidded_eye(x=RIGHT_EYE)],
        "dots": [f'<circle cx="{x}" cy="{EYE_Y + 4}" r="12" fill="{INK}"/>' for x in (LEFT_EYE, RIGHT_EYE)],
    }


def line(path: str, width: float = 8) -> str:
    return f'<path d="{path}" fill="none" stroke="{INK}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>'


def build_mouths() -> Parts:
    return {
        "smile": [line(path="M242 362 C249 371 263 371 270 362")],
        "grin": [
            f'<path d="M238 356 C245 354 267 354 274 356 C273 375 264 384 256 384 C248 384 239 375 238 356Z" fill="{INK}"/>',
            '<path d="M247 377 C250 371 262 371 265 377 C262 381 259 383 256 383 C253 383 250 381 247 377Z" fill="#FF8FA3"/>',
        ],
        "oh": [f'<ellipse cx="256" cy="368" rx="9" ry="10" fill="{INK}"/>'],
        "smirk": [line(path="M244 366 C253 370 263 368 270 360")],
        "flat": [line(path="M245 366 C252 368 260 368 267 366")],
        "cat": [line(path="M238 360 C240 369 250 371 256 362 C262 371 272 369 274 360", width=7)],
        "blep": [
            '<path d="M250 366 C249 382 268 384 267 366Z" fill="#FF8FA3"/>',
            line(path="M242 362 C249 371 263 371 270 362"),
        ],
        "fang": [
            '<path d="M259 368 L263.5 381 L268 366Z" fill="#FFFFFF" stroke="#FFFFFF" stroke-width="3" stroke-linejoin="round"/>',
            line(path="M240 360 C248 371 264 371 272 360"),
        ],
    }


def build_glasses() -> Parts:
    stroke = f'fill="none" stroke="{INK}" stroke-width="9" stroke-linecap="round" stroke-linejoin="round"'

    def arms(inner: float) -> str:
        left, right = LEFT_EYE - inner, RIGHT_EYE + inner
        return f'<path d="M{left} {EYE_Y - 8} C{left - 8} {EYE_Y - 11} {left - 16} {EYE_Y - 12} {left - 22} {EYE_Y - 12} M{right} {EYE_Y - 8} C{right + 8} {EYE_Y - 11} {right + 16} {EYE_Y - 12} {right + 22} {EYE_Y - 12}" {stroke}/>'

    def bridge(inner: float, lift: float) -> str:
        left, right = LEFT_EYE + inner, RIGHT_EYE - inner
        return f'<path d="M{left} {EYE_Y - lift} C{left + 4} {EYE_Y - lift - 10} {right - 4} {EYE_Y - lift - 10} {right} {EYE_Y - lift}" {stroke}/>'

    def round_lens(x: float) -> str:
        return f'<circle cx="{x}" cy="{EYE_Y}" r="38" fill="#FFFFFF" fill-opacity="0.22" stroke="{INK}" stroke-width="9"/>'

    def square_lens(x: float) -> str:
        path, _ = superellipse(center=(x, EYE_Y), radii=(40, 33), top=4, bottom=4, count=48)
        return f'<path d="{path}" fill="#FFFFFF" fill-opacity="0.22" stroke="{INK}" stroke-width="9"/>'

    def shade_lens(x: float) -> str:
        path, _ = bspline(
            control=[
                (x - 46, EYE_Y - 22),
                (x, EYE_Y - 27),
                (x + 46, EYE_Y - 22),
                (x + 41, EYE_Y + 26),
                (x, EYE_Y + 36),
                (x - 41, EYE_Y + 26),
            ]
        )
        return f'<path d="{path}" fill="{INK}"/>'

    def heart(x: float, y: float, size: float) -> str:
        path, _ = through(
            points=[
                (x, y - size * 0.45),
                (x + size * 0.55, y - size * 0.95),
                (x + size, y - size * 0.35),
                (x + size * 0.55, y + size * 0.45),
                (x, y + size * 0.95),
                (x - size * 0.55, y + size * 0.45),
                (x - size, y - size * 0.35),
                (x - size * 0.55, y - size * 0.95),
            ],
            tension=0.2,
        )
        return path

    shine = [
        f'<path d="M{x - 26} {EYE_Y - 6} L{x - 12} {EYE_Y - 16}" stroke="#FFFFFF" stroke-opacity="0.55" stroke-width="7" stroke-linecap="round"/>'
        for x in (LEFT_EYE, RIGHT_EYE)
    ]
    hearts = [
        f'<path d="{heart(x=x, y=EYE_Y + 2, size=40)}" fill="#FF6F91" fill-opacity="0.85" stroke="{INK}" stroke-width="8" stroke-linejoin="round"/>'
        for x in (LEFT_EYE, RIGHT_EYE)
    ]
    return {
        "round": [arms(inner=38), bridge(inner=36, lift=8), round_lens(x=LEFT_EYE), round_lens(x=RIGHT_EYE)],
        "square": [
            arms(inner=40),
            bridge(inner=38, lift=6),
            square_lens(x=LEFT_EYE),
            square_lens(x=RIGHT_EYE),
        ],
        "shades": [
            arms(inner=44),
            bridge(inner=36, lift=12),
            shade_lens(x=LEFT_EYE),
            shade_lens(x=RIGHT_EYE),
            *shine,
        ],
        "hearts": [arms(inner=38), bridge(inner=30, lift=6), *hearts],
    }


def build_ears() -> Parts:
    inner_pink = 'fill="#FF8FA8" fill-opacity="0.6"'
    inner_light = 'fill="#FFFFFF" fill-opacity="0.32"'
    cat, _ = bspline(control=[(-44, 34), (-42, 4), (-12, -72), (2, -80), (40, 4), (44, 34)])
    cat_inner, _ = bspline(control=[(-24, 14), (-8, -44), (2, -50), (22, 14)])
    fox, _ = bspline(control=[(-50, 34), (-46, -6), (-12, -100), (2, -108), (44, -6), (50, 34)])
    fox_inner, _ = bspline(control=[(-28, 18), (-8, -64), (2, -70), (26, 18)])
    bunny, _ = bspline(control=[(-26, 40), (-34, -50), (-22, -136), (18, -140), (34, -50), (26, 40)])
    bunny_inner, _ = bspline(control=[(-12, 16), (-16, -54), (-8, -108), (8, -110), (16, -54), (12, 16)])
    return {
        "cat": [f'<path d="{cat}" fill="currentColor"/>', f'<path d="{cat_inner}" {inner_pink}/>'],
        "fox": [f'<path d="{fox}" fill="currentColor"/>', f'<path d="{fox_inner}" {inner_light}/>'],
        "bunny": [f'<path d="{bunny}" fill="currentColor"/>', f'<path d="{bunny_inner}" {inner_pink}/>'],
        "bear": [
            '<circle cx="0" cy="-20" r="38" fill="currentColor"/>',
            f'<circle cx="0" cy="-22" r="20" {inner_light}/>',
        ],
        "mouse": [
            '<circle cx="0" cy="-34" r="52" fill="currentColor"/>',
            f'<circle cx="0" cy="-34" r="32" {inner_pink}/>',
        ],
    }


def band(y: float, half: float, sag: float, color: str, width: float) -> str:
    return f'<path d="M{256 - half} {y} C{256 - half * 0.5} {y + sag} {256 + half * 0.5} {y + sag} {256 + half} {y}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round"/>'


def tilt(angle: float, body: list[str]) -> list[str]:
    return [f'<g transform="rotate({angle} 256 {R + 10})">', *body, "</g>"]


def build_hats() -> Parts:
    party_d, _ = bspline(
        [
            (256, R - 112),
            (262, R - 110),
            (312, R + 2),
            (300, R + 16),
            (212, R + 16),
            (200, R + 2),
            (250, R - 110),
        ]
    )
    beanie_d, _ = bspline([(178, R + 8), (184, R - 64), (256, R - 92), (328, R - 64), (334, R + 8)])
    tophat_d, _ = bspline(
        [
            (202, R - 106),
            (256, R - 112),
            (310, R - 106),
            (296, R - 60),
            (300, R + 2),
            (256, R + 8),
            (212, R + 2),
            (216, R - 60),
        ]
    )
    crown_d, _ = bspline(
        [
            (186, R + 10),
            (180, R - 56),
            (182, R - 58),
            (220, R - 22),
            (254, R - 76),
            (258, R - 76),
            (292, R - 22),
            (330, R - 58),
            (332, R - 56),
            (326, R + 10),
            (256, R + 18),
        ]
    )
    cap_d, _ = bspline(
        [(172, R + 22), (176, R - 46), (256, R - 78), (336, R - 46), (340, R + 22), (256, R + 32)]
    )
    visor_d, _ = bspline(
        [
            (266, R + 4),
            (334, R - 12),
            (398, R - 2),
            (424, R + 18),
            (398, R + 32),
            (318, R + 30),
            (262, R + 24),
        ]
    )
    beret_d, _ = bspline(
        [
            (168, R + 6),
            (166, R - 34),
            (228, R - 64),
            (318, R - 58),
            (360, R - 22),
            (348, R + 10),
            (256, R + 22),
        ]
    )
    wizard_d, _ = bspline(
        [
            (186, R + 2),
            (214, R - 56),
            (236, R - 98),
            (264, R - 120),
            (312, R - 116),
            (328, R - 102),
            (298, R - 102),
            (280, R - 86),
            (290, R - 46),
            (326, R + 2),
            (256, R + 14),
        ]
    )
    chef_top_d, _ = bspline(
        [
            (204, R - 6),
            (172, R - 50),
            (190, R - 98),
            (228, R - 106),
            (256, R - 128),
            (292, R - 108),
            (330, R - 100),
            (344, R - 52),
            (308, R - 6),
        ]
    )
    leaf_left = (
        f"M252 {R - 34} C232 {R - 40} 200 {R - 52} 190 {R - 86} C222 {R - 94} 248 {R - 70} 252 {R - 34}Z"
    )
    leaf_right = (
        f"M260 {R - 46} C276 {R - 62} 304 {R - 96} 340 {R - 96} C340 {R - 60} 300 {R - 40} 260 {R - 46}Z"
    )

    return {
        "party": tilt(
            9,
            [
                f'<clipPath id="party-cone"><path d="{party_d}"/></clipPath>',
                f'<path d="{party_d}" fill="#5B8DEF"/>',
                f'<g clip-path="url(#party-cone)" fill="none" stroke="#FFC94A" stroke-width="14" stroke-linecap="round"><path d="M180 {R - 30} C220 {R - 44} 290 {R - 44} 330 {R - 30}"/><path d="M180 {R - 74} C220 {R - 86} 290 {R - 86} 330 {R - 74}"/></g>',
                band(R + 8, 46, 12, "#FFC94A", 16),
                f'<circle cx="256" cy="{R - 116}" r="17" fill="#FF6F91"/>',
            ],
        ),
        "beanie": tilt(
            -6,
            [
                f'<path d="{beanie_d}" fill="#EF5A5A"/>',
                f'<path d="M222 {R - 66} C220 {R - 40} 222 {R - 14} 224 {R + 2} M290 {R - 66} C292 {R - 40} 290 {R - 14} 288 {R + 2}" fill="none" stroke="#D44444" stroke-width="8" stroke-linecap="round"/>',
                band(R + 4, 76, 14, "#D44444", 30),
                f'<circle cx="256" cy="{R - 92}" r="22" fill="{CREAM}"/>',
            ],
        ),
        "tophat": tilt(
            5,
            [
                band(R + 4, 82, 12, INK, 18),
                f'<path d="{tophat_d}" fill="{INK}"/>',
                band(R - 22, 44, 8, "#EF5A5A", 14),
            ],
        ),
        "crown": [
            f'<path d="{crown_d}" fill="#FFC94A"/>',
            band(R + 2, 66, 10, "#E9A928", 12),
            f'<circle cx="256" cy="{R - 22}" r="9" fill="#EF5A5A"/>',
            f'<circle cx="212" cy="{R - 14}" r="6" fill="#5B8DEF"/>',
            f'<circle cx="300" cy="{R - 14}" r="6" fill="#5B8DEF"/>',
        ],
        "cap": [
            f'<path d="{cap_d}" fill="#3D6BE0"/>',
            f'<path d="{visor_d}" fill="#2F55B8"/>',
            f'<path d="M256 {R - 76} C252 {R - 50} 250 {R - 24} 252 {R + 8}" fill="none" stroke="#2F55B8" stroke-width="6" stroke-linecap="round"/>',
            f'<circle cx="256" cy="{R - 76}" r="9" fill="#2F55B8"/>',
        ],
        "beret": tilt(
            -10,
            [
                f'<path d="{beret_d}" fill="#8C5CF0"/>',
                f'<path d="M262 {R - 58} C262 {R - 70} 266 {R - 76} 272 {R - 80}" fill="none" stroke="#8C5CF0" stroke-width="9" stroke-linecap="round"/>',
            ],
        ),
        "wizard": tilt(
            -4,
            [
                f'<path d="{wizard_d}" fill="#5B4BC4"/>',
                band(R + 6, 92, 14, "#463A9E", 22),
                f'<path d="M232 {R - 46} l5 11 12 1 -9 8 3 12 -11 -6 -11 6 3 -12 -9 -8 12 -1Z" fill="#FFC94A" stroke="#FFC94A" stroke-width="3" stroke-linejoin="round"/>',
                f'<circle cx="276" cy="{R - 24}" r="4.5" fill="#FFC94A"/>',
                f'<circle cx="268" cy="{R - 74}" r="3.5" fill="#FFC94A"/>',
            ],
        ),
        "chef": [
            f'<path d="M206 {R + 14} C204 {R - 4} 206 {R - 20} 208 {R - 30} L304 {R - 30} C306 {R - 20} 308 {R - 4} 306 {R + 14} C276 {R + 22} 236 {R + 22} 206 {R + 14}Z" fill="#EADFD2"/>',
            f'<path d="{chef_top_d}" fill="{CREAM}"/>',
            f'<path d="M236 {R - 44} C238 {R - 30} 238 {R - 20} 238 {R - 8} M276 {R - 44} C274 {R - 30} 274 {R - 20} 274 {R - 8}" fill="none" stroke="#EADFD2" stroke-width="6" stroke-linecap="round"/>',
        ],
        "sprout": [
            f'<path d="M256 {R + 10} C256 {R - 10} 254 {R - 30} 258 {R - 48}" fill="none" stroke="#3A9555" stroke-width="8" stroke-linecap="round"/>',
            f'<path d="{leaf_left}" fill="#4CB86B"/>',
            f'<path d="{leaf_right}" fill="#5FCB7C"/>',
            f'<path d="M252 {R - 36} C236 {R - 46} 214 {R - 60} 200 {R - 80}" fill="none" stroke="#3A9555" stroke-width="4" stroke-linecap="round" opacity="0.6"/>',
        ],
        "antenna": [
            f'<path d="M256 {R + 10} C256 {R - 20} 262 {R - 46} 280 {R - 70}" fill="none" stroke="{INK}" stroke-width="8" stroke-linecap="round"/>',
            f'<circle cx="284" cy="{R - 78}" r="17" fill="#FF6F91"/>',
            f'<circle cx="289" cy="{R - 84}" r="5" fill="#FFFFFF" opacity="0.8"/>',
        ],
    }


def build_extras() -> Parts:
    bow_left, _ = bspline(control=[(250, 428), (206, 400), (190, 406), (190, 454), (206, 460), (250, 434)])
    bow_right, _ = bspline(control=[(262, 428), (306, 400), (322, 406), (322, 454), (306, 460), (262, 434)])
    petals = "".join(
        f'<ellipse cx="{fmt(344 + 15 * math.cos(math.radians(angle)))}" cy="{fmt(R + 28 + 15 * math.sin(math.radians(angle)))}" rx="12" ry="9" '
        f'transform="rotate({angle} {fmt(344 + 15 * math.cos(math.radians(angle)))} {fmt(R + 28 + 15 * math.sin(math.radians(angle)))})" fill="{CREAM}"/>'
        for angle in range(-90, 270, 72)
    )
    freckles = ((158, 356), (172, 368), (178, 352), (334, 352), (340, 368), (354, 356))
    return {
        "blush": [
            f'<ellipse cx="{x}" cy="360" rx="24" ry="13" fill="#FF6F91" opacity="0.35"/>' for x in (168, 344)
        ],
        "bowtie": [
            f'<path d="{bow_left}" fill="#EF5A5A"/>',
            f'<path d="{bow_right}" fill="#EF5A5A"/>',
            '<ellipse cx="256" cy="431" rx="13" ry="14" fill="#D44444"/>',
        ],
        "flower": [f"<g>{petals}</g>", f'<circle cx="344" cy="{R + 28}" r="8" fill="#FFC94A"/>'],
        "freckles": [f'<circle cx="{x}" cy="{y}" r="4.5" fill="{INK}" opacity="0.28"/>' for x, y in freckles],
    }


PALETTE = {
    "tangerine": {"body": "#FF8548", "background": "#FFEADD"},
    "lemon": {"body": "#FFC53D", "background": "#FFF5D9"},
    "lime": {"body": "#8FCB5C", "background": "#EDF7E3"},
    "mint": {"body": "#3CC4A0", "background": "#DEF5EC"},
    "sky": {"body": "#5B9BFF", "background": "#E2EDFF"},
    "grape": {"body": "#9B7BF4", "background": "#EEE9FF"},
    "rose": {"body": "#FF7BA3", "background": "#FFE6ED"},
    "cocoa": {"body": "#B9825F", "background": "#F5EBE2"},
    "slate": {"body": "#64708A", "background": "#E7EAF0"},
}


def write_parts(root: Path, kind: str, parts: Parts, measured: bool, origin: float = -128) -> None:
    directory = root / kind
    directory.mkdir(parents=True, exist_ok=True)

    for stale in directory.glob("*.svg"):
        stale.unlink()

    for name, body in parts.items():
        attributes = bounds_attribute(box=measure(body=body, origin=origin)) if measured else ""
        (directory / f"{name}.svg").write_text(document(body=body, attributes=attributes))


def write_shapes(root: Path) -> None:
    directory = root / "shapes"
    directory.mkdir(parents=True, exist_ok=True)

    for stale in directory.glob("*.svg"):
        stale.unlink()

    shapes = build_shapes()
    reference = sample(segments=shapes["round"][1])
    reference_left, reference_right = span(
        points=reference, y=min(y for x, y in reference if abs(x - 256) < CROWN_TOLERANCE) + 34
    )

    for name, (path, segments) in shapes.items():
        points = sample(segments=segments)
        crown = min(y for x, y in points if abs(x - 256) < CROWN_TOLERANCE)
        left, right = span(points=points, y=crown + 34)
        scale = 1.12 * max(0.82, min(1.05, (right - left) / (reference_right - reference_left)))
        angle = EAR_ANGLES.get(name, DEFAULT_EAR_ANGLE)
        ears = [
            *ear_anchor(points=points, side=-1, angle=angle),
            *ear_anchor(points=points, side=1, angle=angle),
        ]
        body = [f'<path d="{path}" fill="currentColor"/>']
        attributes = (
            f' data-crown="{round(crown)}" data-hat-scale="{scale:.2f}"'
            f' data-ears="{" ".join(fmt(value) for value in ears)}"'
            f"{bounds_attribute(box=measure(body=body, origin=-128))}"
        )
        (directory / f"{name}.svg").write_text(document(body=body, attributes=attributes))


def main() -> None:
    root = (
        Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[1] / "tanuki" / "avatars"
    )
    write_shapes(root=root)
    write_parts(root=root, kind="eyes", parts=build_eyes(), measured=False)
    write_parts(root=root, kind="mouths", parts=build_mouths(), measured=False)
    write_parts(root=root, kind="glasses", parts=build_glasses(), measured=False)
    write_parts(root=root, kind="ears", parts=build_ears(), measured=True, origin=-384)
    write_parts(root=root, kind="hats", parts=build_hats(), measured=True)
    write_parts(root=root, kind="extras", parts=build_extras(), measured=True)
    (root / "palette.json").write_text(json.dumps(PALETTE, indent=2) + "\n")


if __name__ == "__main__":
    main()
