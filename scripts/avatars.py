import sys
from pathlib import Path

INK = "#352432"
CREAM = "#FFF3D9"
MILK = "#FFFBF0"
PINK = "#FF9296"
HONEY = "#FFCF55"
CORAL = "#F4565D"
JADE = "#58CD98"
COAT = "M14 76C14 50 34 30 64 30S114 50 114 76C114 99 93 110 64 110S14 99 14 76Z"
FLUFF = "M19 65Q26 30 64 30Q102 30 109 65L117 70Q120 73 113 79L118 83Q120 86 112 90Q101 110 64 110T16 90Q8 86 10 83L15 79Q8 73 11 70Z"
POINTED = "M14 80Q12 70 17 56Q12 18 21 17Q29 14 48 32Q64 28 80 32Q99 14 107 17Q116 18 111 56Q116 70 114 80Q111 110 64 110T14 80Z"
BIB = "M16 79Q30 71 48 80Q64 66 80 80Q98 71 112 79Q111 108 64 108T16 79"
INNER = "M23 48Q20 20 26 26L40 38Q30 40 23 48"


def path(data: str, fill: str, width: float = 0, stroke: str = INK) -> str:
    border = f' stroke="{stroke}" stroke-width="{width}"' if width else ""
    return f'<path d="{data}" fill="{fill}"{border}/>'


def line(data: str, width: float = 3, color: str = INK) -> str:
    return path(data=data, fill="none", width=width, stroke=color)


def oval(x: float, y: float, rx: float, ry: float, fill: str, *, width: float = 0) -> str:
    border = f' stroke="{INK}" stroke-width="{width}"' if width else ""
    return f'<ellipse cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" fill="{fill}"{border}/>'


def dot(x: float, y: float, radius: float, fill: str, width: float = 0) -> str:
    return oval(x=x, y=y, rx=radius, ry=radius, fill=fill, width=width)


def pair(part: str) -> str:
    return part + f'<g transform="translate(128 0) scale(-1 1)">{part}</g>'


def star(x: float, y: float, size: float, fill: str = MILK) -> str:
    return (
        f'<g transform="translate({x} {y}) scale({size})">'
        + path(data="M0 -1Q.2 -.2 1 0Q.2 .2 0 1Q-.2 .2 -1 0Q-.2 -.2 0 -1", fill=fill)
        + "</g>"
    )


def backgrounds() -> dict[str, str]:
    colors = {
        "tangerine": "#FFBA90",
        "lemon": "#FFE58D",
        "lime": "#CDEB94",
        "mint": "#9FE5D4",
        "sky": "#A6D9FF",
        "grape": "#CBB8FC",
        "rose": "#FFBDD6",
        "cocoa": "#F0D0B3",
        "slate": "#ADBCDF",
    }
    glow = oval(x=64, y=68, rx=58, ry=58, fill="#FFFFFF42")
    sparkles = (
        star(x=13, y=39, size=6)
        + star(x=108, y=106, size=7)
        + star(x=113, y=16, size=4)
        + dot(x=18, y=102, radius=2.5, fill=MILK)
        + dot(x=98, y=111, radius=2, fill=MILK)
    )
    return {
        name: path(data="M0 0H128V128H0Z", fill=color) + glow + sparkles for name, color in colors.items()
    }


def round_ears(fur: str, inner: str, radius: float = 17) -> str:
    return pair(
        part=dot(x=29, y=39, radius=radius, fill=fur, width=4)
        + dot(x=29, y=39, radius=radius * 0.58, fill=inner)
    )


def nose() -> str:
    return path(data="M58 78C58 75 70 75 70 78Q70 82 64 83Q58 82 58 78", fill=INK) + oval(
        x=62, y=78, rx=1.8, ry=1, fill="#966C68"
    )


def cheeks() -> str:
    return pair(part=oval(x=29, y=83, rx=6.5, ry=3.8, fill="#FF8887C9"))


def whiskers() -> str:
    return pair(part=line(data="M24 79L12 77M25 86L14 89", width=2.6))


def animals() -> dict[str, str]:
    tanuki = (
        round_ears(fur="#C77845", inner="#654048")
        + path(data=FLUFF, fill="#ECA357", width=4)
        + path(data="M13 84Q23 81 38 86L64 74L90 86Q105 81 115 84Q98 109 64 108Q30 109 13 84", fill=CREAM)
        + path(
            data="M20 72Q23 51 45 56L64 63L83 56Q105 51 108 72Q109 90 87 85L64 77L41 85Q19 90 20 72",
            fill="#674047",
        )
        + pair(part=path(data="M32 51Q36 44 43 47Q47 50 41 52L34 54Q31 54 32 51", fill=CREAM))
        + oval(x=64, y=86, rx=18, ry=11, fill=CREAM)
        + cheeks()
        + nose()
    )
    fox = (
        pair(
            part=path(data="M15 68Q5 15 15 14Q28 12 57 39Z", fill="#FF8745", width=4)
            + path(data="M22 53L18 25Q34 33 41 43Z", fill=CREAM)
        )
        + path(data=FLUFF, fill="#FF8C42", width=4)
        + path(
            data="M13 71Q42 64 57 78Q64 73 71 78Q86 64 115 71L109 79L115 85Q93 109 64 108Q35 109 13 85L19 79Z",
            fill=CREAM,
        )
        + pair(part=path(data="M33 54Q37 47 46 49Q46 54 33 54", fill=CREAM))
        + cheeks()
        + nose()
    )
    cat = (
        path(data=POINTED, fill="#FFF2D9", width=4)
        + path(data="M19 60Q14 18 23 19Q29 16 49 34Q55 56 38 63Q26 68 19 60", fill="#F2A24E")
        + path(data="M77 35Q102 13 106 20Q111 23 109 57Q92 61 77 35", fill="#68515B")
        + path(data="M55 33Q63 31 71 33Q71 44 66 46Q62 44 62 36Q60 45 56 42Z", fill="#EEAA54")
        + pair(part=path(data=INNER, fill="#F69A99", width=2.5))
        + cheeks()
        + whiskers()
        + path(data="M60 77Q64 75 68 77Q69 79 64 82Q59 79 60 77", fill="#CC656F", width=1.8)
    )
    shiba = (
        path(data=POINTED, fill="#E79947", width=4)
        + pair(part=path(data=INNER, fill="#944D37"))
        + path(
            data="M16 76Q25 67 42 81Q47 84 51 78Q64 66 77 78Q81 84 86 81Q103 67 112 76Q112 108 64 108T16 76",
            fill=CREAM,
        )
        + pair(part=oval(x=42, y=53, rx=6, ry=3.8, fill=CREAM))
        + cheeks()
        + nose()
    )
    bunny = (
        pair(
            part=path(data="M26 56C21 42 14 6 30 5Q48 3 53 40Z", fill=MILK, width=4)
            + path(data="M32 46Q21 10 31 13Q40 15 44 42", fill="#FFA2AE")
        )
        + path(data=COAT, fill=MILK, width=4)
        + pair(part=oval(x=30, y=82, rx=9, ry=5, fill="#FFADAE"))
        + path(data="M60 77Q64 75 68 77L64 81Z", fill="#BA5868", width=1.5)
    )
    panda = (
        round_ears(fur="#42323F", inner="#6E5058")
        + path(data=COAT, fill=MILK, width=4)
        + pair(part=path(data="M25 75C25 65 35 53 45 54Q60 55 55 70Q49 85 35 85Q25 85 25 75", fill="#58404B"))
        + cheeks()
        + nose()
    )
    bear = (
        round_ears(fur="#B77551", inner="#6E4040")
        + path(data=COAT, fill="#BE8058", width=4)
        + pair(part=oval(x=43, y=53, rx=4.5, ry=2.4, fill="#71433B"))
        + oval(x=64, y=87, rx=19, ry=15, fill="#FFE0A6")
        + cheeks()
        + oval(x=64, y=78, rx=7, ry=4.7, fill=INK)
        + oval(x=62, y=77, rx=2, ry=1, fill="#AB837C")
    )
    koala = (
        pair(
            part=path(data="M47 39Q28 12 12 29Q1 39 6 50Q0 61 15 68Q23 75 34 68Z", fill="#9AADC0", width=4)
            + oval(x=24, y=48, rx=13, ry=15, fill="#FCE2D0")
        )
        + path(data=COAT, fill="#A6BCCC", width=4)
        + path(data="M26 57Q17 72 23 80", fill="none", width=4, stroke="#CBDCE3")
        + oval(x=64, y=90, rx=20, ry=15, fill="#E6F0ED")
        + cheeks()
        + path(data="M55 77Q56 63 64 63Q72 63 73 77C74 85 54 85 55 77", fill=INK)
        + oval(x=61, y=69, rx=2.5, ry=3, fill="#987986")
    )
    otter = (
        pair(
            part=dot(x=20, y=58, radius=11, fill="#A86746", width=4)
            + dot(x=20, y=58, radius=5, fill="#72413F")
        )
        + path(data=COAT, fill="#B87952", width=4)
        + path(data="M17 78Q24 71 38 78Q64 61 90 78Q104 71 111 78Q113 108 64 108T17 78", fill="#FFE1B3")
        + pair(
            part=oval(x=56, y=82, rx=11, ry=8, fill=CREAM)
            + dot(x=53, y=81, radius=1, fill="#AF774D")
            + dot(x=49, y=84, radius=1, fill="#AF774D")
        )
        + cheeks()
        + whiskers()
        + nose()
    )
    tiger = (
        round_ears(fur="#EE8B34", inner=INK)
        + path(data=COAT, fill="#FFAC45", width=4)
        + path(data=BIB, fill=CREAM)
        + path(data="M57 33Q64 31 71 33Q64 64 57 33", fill=INK)
        + pair(
            part=path(
                data="M43 36L50 34Q52 58 43 36M20 57L24 49Q46 63 20 57M16 72L17 64Q42 70 16 72M19 88L16 79Q44 79 19 88",
                fill=INK,
            )
        )
        + cheeks()
        + nose()
    )
    red_panda = (
        pair(
            part=path(data="M17 61Q7 21 18 18Q29 14 51 39Z", fill=CREAM, width=4)
            + path(data="M22 51L21 27L40 42", fill="#683D42")
        )
        + path(data=FLUFF, fill="#D86034", width=4)
        + pair(
            part=path(data="M12 75Q29 69 31 52Q45 32 52 54Q24 55 37 87L23 94Z", fill=CREAM)
            + path(data="M35 74Q42 84 48 76L46 104L33 99Z", fill="#763B37")
        )
        + oval(x=64, y=88, rx=21, ry=16, fill=CREAM)
        + cheeks()
        + nose()
    )
    mouse = (
        round_ears(fur="#ABA0BE", inner="#FCA3AF", radius=23)
        + path(data=COAT, fill="#BFB4CE", width=4)
        + path(data=BIB, fill="#F6E8EB")
        + cheeks()
        + whiskers()
        + oval(x=64, y=78, rx=5.5, ry=4, fill="#EE858A", width=2)
    )
    frog = (
        path(
            data="M10 79Q10 66 20 57C19 30 41 23 54 32Q64 30 74 32C87 23 109 30 108 57Q118 66 118 79Q118 110 64 110T10 79Z",
            fill="#91D675",
            width=4,
        )
        + path(data="M16 87Q64 63 112 87Q103 108 64 108T16 87", fill="#F6F5B9")
        + pair(
            part=oval(x=42, y=67, rx=16, ry=16, fill="#E3F7B0")
            + dot(x=60, y=78, radius=1.6, fill="#61433B")
            + dot(x=34, y=44, radius=4, fill="#60B467")
            + dot(x=42, y=40, radius=2.4, fill="#60B467")
        )
        + cheeks()
    )
    axolotl = (
        pair(
            part=path(
                data="M25 94Q-6 101 7 83L15 73Q-3 57 7 53L17 54C-2 25 17 20 33 49Z", fill="#FF708F", width=4
            )
            + line(data="M13 40L25 58M10 62L23 68M11 88L22 78", width=3, color="#FFBAC8")
        )
        + path(data="M20 76Q20 30 64 30T108 76Q108 110 64 110T20 76Z", fill="#FFBDD0", width=4)
        + pair(
            part=oval(x=34, y=82, rx=7, ry=4, fill="#FC7896") + dot(x=60, y=78, radius=1.3, fill="#AE5873")
        )
        + oval(x=64, y=96, rx=24, ry=10, fill="#FFE0DF")
    )
    penguin = (
        path(data="M14 76C14 49 33 28 64 28S114 49 114 76Q114 110 64 110T14 76", fill="#3D4762", width=4)
        + path(data="M21 76C21 47 49 41 64 56C79 41 107 47 107 76Q107 108 64 108T21 76", fill=MILK)
        + cheeks()
        + path(data="M54 78Q64 68 74 78Q64 88 54 78Z", fill="#FFAE3D", width=2.5)
    )
    seal = (
        path(data=COAT, fill="#EDF5FF", width=4)
        + pair(part=oval(x=28, y=58, rx=4, ry=5, fill="#ADC6DF") + dot(x=36, y=51, radius=3, fill="#ADC6DF"))
        + pair(part=oval(x=55, y=82, rx=12, ry=9, fill=MILK))
        + cheeks()
        + whiskers()
        + nose()
    )
    faces = {
        "tanuki": tanuki,
        "fox": fox,
        "cat": cat,
        "shiba": shiba,
        "bunny": bunny,
        "panda": panda,
        "bear": bear,
        "koala": koala,
        "otter": otter,
        "tiger": tiger,
        "red_panda": red_panda,
        "mouse": mouse,
        "frog": frog,
        "axolotl": axolotl,
        "penguin": penguin,
        "seal": seal,
    }
    shadow = path(data="M30 98Q64 111 98 98Q87 108 64 108T30 98", fill="#7E37531A")
    shine = line(data="M34 48Q38 44 43 42", width=4.5, color="#FFFFFF73") + dot(
        x=49, y=40, radius=2.1, fill="#FFFFFF73"
    )
    return {
        name: face + shadow + ("" if name in {"frog", "red_panda", "tiger", "cat", "koala"} else shine)
        for name, face in faces.items()
    }


def eyes() -> dict[str, str]:
    def arc(data: str) -> str:
        return line(data=data, width=6, color="#FFF6DFAC") + line(data=data, width=3.8)

    def pupil(x: int, width: float, height: float) -> str:
        return oval(x=x, y=69, rx=width + 1.2, ry=height + 1.2, fill="#FFF6DFAC") + oval(
            x=x, y=69, rx=width, ry=height, fill="#2D1D2A"
        )

    opened = pupil(x=43, width=5.6, height=7.6) + dot(x=41.5, y=66, radius=2.1, fill=MILK)
    happy = arc(data="M36 71Q43 59 50 71")
    sparkle = (
        pupil(x=43, width=8, height=9) + star(x=41, y=66, size=4.7) + dot(x=46, y=72, radius=2.1, fill=MILK)
    )
    wide = (
        dot(x=43, y=69, radius=10, fill=MILK)
        + dot(x=44, y=69, radius=7.5, fill=INK)
        + dot(x=42, y=66, radius=2.7, fill=MILK)
    )
    return {
        "open": pair(part=opened),
        "wide": pair(part=wide),
        "sparkle": pair(part=sparkle),
        "happy": pair(part=happy),
        "closed": pair(part=arc(data="M36 68Q43 75 50 68")),
        "wink": opened + arc(data="M92 65L80 69L92 73"),
        "lidded": pair(
            part=path(data="M36 67H50Q50 76 43 76T36 67", fill=INK, width=1, stroke=MILK)
            + line(data="M34 66H51", width=3.5)
            + dot(x=41, y=69, radius=1.5, fill=MILK)
        ),
        "dots": pair(part=pupil(x=43, width=4.5, height=4.5)),
    }


def mouths() -> dict[str, str]:
    smile = line(data="M57 87Q64 94 71 87", width=3.2)
    return {
        "smile": smile,
        "grin": path(data="M55 87Q64 89 73 87C72 101 56 101 55 87", fill=INK, width=2.6)
        + path(data="M58.5 94Q64 90 69.5 94Q64 99 58.5 94", fill=PINK),
        "oh": oval(x=64, y=91, rx=4.5, ry=5.4, fill=INK) + oval(x=64, y=93, rx=2.4, ry=1.7, fill=PINK),
        "smirk": line(data="M58 90Q66 93 71 86"),
        "flat": line(data="M58 89H70"),
        "cat": line(data="M54 87Q59 94 64 87Q69 94 74 87", width=3.1),
        "blep": path(data="M59 88V92C59 101 69 101 69 92V88", fill=PINK, width=2.6)
        + line(data="M64 90V93", width=1.6, color="#D84C73")
        + line(data="M55 87Q59 91 64 88Q69 91 73 87"),
        "fang": path(data="M64 90L69 96L72 87Z", fill=MILK, width=2.2) + smile,
    }


def glasses() -> dict[str, str]:
    bridge = line(data="M59 68Q64 64 69 68M27 66L18 63M101 66L110 63", width=3.2)
    lenses = "M29 59Q26 60 27 67L29 74Q30 80 36 80H50Q57 80 58 73L59 65Q59 59 54 59Z"
    reflection = line(data="M32 68L38 62M35 72L45 62", width=2, color="#FFFFFF93")
    return {
        "round": bridge
        + pair(
            part=dot(x=43, y=69, radius=15.5, fill="#CCEBFF24", width=3.1)
            + line(data="M31 66Q32 62 36 60", width=2.4, color=MILK)
        ),
        "square": bridge
        + pair(
            part=path(data=lenses, fill="#A0CFFF29", width=3.3)
            + line(data="M31 66V63H35", width=2, color=MILK)
        ),
        "shades": bridge + pair(part=path(data=lenses, fill="#372F4C", width=3.4) + reflection),
        "hearts": bridge
        + pair(
            part=path(data="M43 85C11 65 31 48 43 61C55 48 75 65 43 85Z", fill="#FC5980", width=3.2)
            + line(data="M31 66Q32 61 37 62", width=2.5, color=MILK)
            + star(x=49, y=70, size=4)
        ),
    }


def hats() -> dict[str, str]:
    leaf = path(data="M56 33C49 15 69 6 91 9Q86 38 56 33Z", fill=JADE, width=3.5) + line(
        data="M47 40Q59 29 77 19M66 25L75 26", width=3
    )
    sprout = (
        line(data="M64 35Q66 23 61 19", width=4)
        + path(data="M63 25Q42 29 39 9Q60 6 63 25Z", fill="#B2E566", width=3)
        + path(data="M65 27Q67 8 88 10Q86 29 65 27Z", fill=JADE, width=3)
    )
    duck = (
        path(data="M49 25C45 5 68 2 71 19Q80 24 83 18Q87 40 57 36Q41 34 49 25", fill=HONEY, width=3.4)
        + path(data="M53 18L43 20L54 24Z", fill="#FF8847", width=2.3)
        + dot(x=57, y=16, radius=2.4, fill=INK)
        + path(data="M62 26Q67 31 74 25Q72 35 62 31", fill="#EDA139")
    )
    yuzu = (
        oval(x=64, y=24, rx=16, ry=12, fill="#FFAC31", width=3.2)
        + path(data="M63 14Q66 2 80 6Q75 18 63 14", fill=JADE, width=2.8)
        + line(data="M54 22Q55 19 59 18", width=3, color=CREAM)
        + dot(x=71, y=27, radius=1.2, fill="#D77519")
        + dot(x=68, y=30, radius=1.2, fill="#D77519")
    )
    beret = (
        line(data="M57 15L54 8", width=6)
        + path(data="M40 38Q33 27 54 23T94 31L92 39Q65 30 40 38", fill="#B73748", width=3)
        + path(data="M34 35C21 30 28 16 44 14Q74 5 92 23Q99 28 93 35Q61 27 34 35", fill=CORAL, width=3.7)
        + line(data="M37 24Q40 20 48 19", width=3, color="#FFB993")
    )
    beanie = (
        dot(x=65, y=12, radius=8, fill=MILK, width=3)
        + path(data="M37 34Q42 11 64 13Q86 11 91 34Z", fill="#4C9ADD", width=3)
        + pair(part=line(data="M51 30L55 17", width=2.6, color="#236BAF"))
        + path(data="M36 31Q64 23 92 31L94 42Q64 35 34 42Z", fill="#7FD2FF", width=3.5)
        + path(data="M70 29H81V39H70Z", fill=HONEY, width=2.3)
    )
    wizard = (
        path(data="M43 35Q60 -6 88 10L75 17L84 36Z", fill="#8166D2", width=3.5)
        + star(x=63, y=24, size=7, fill=HONEY)
        + path(data="M32 38Q60 22 94 34Q106 39 93 41Q62 36 35 44Q23 44 32 38", fill="#AF91FF", width=3.4)
        + dot(x=88, y=11, radius=5, fill=HONEY, width=2.4)
    )
    crown = (
        path(data="M43 17L56 24L64 10L72 24L85 17L81 36Q64 32 47 36Z", fill=HONEY, width=3.2)
        + path(data="M59 27L64 21L69 27L64 32Z", fill=CORAL, width=1.6)
        + pair(part=dot(x=43, y=16, radius=3.5, fill=HONEY, width=2.2))
        + dot(x=64, y=10, radius=3.7, fill=HONEY, width=2.2)
    )
    cap = (
        dot(x=61, y=12, radius=4, fill=HONEY, width=2.5)
        + path(data="M36 37Q39 13 61 13Q83 12 91 37Z", fill="#447BDC", width=3.4)
        + path(data="M49 36Q50 16 61 14Q72 13 79 34", fill="#82B6FF", width=2.5)
        + path(data="M36 37Q69 25 98 34Q108 41 96 43Q74 37 36 37", fill="#3160B0", width=3)
        + star(x=63, y=25, size=6, fill=HONEY)
    )
    party = (
        path(data="M39 39L53 10L78 33Z", fill="#62C1FF", width=3.4)
        + path(data="M45 30L66 25L60 19L49 22Z", fill=HONEY)
        + dot(x=53, y=11, radius=6.5, fill=CORAL, width=3)
    )
    tophat = (
        path(data="M44 11Q64 6 84 11L81 34H47Z", fill="#514663", width=3.5)
        + path(data="M46 25Q64 22 82 25V33H46Z", fill=CORAL, width=2.5)
        + path(data="M35 34Q64 29 93 34V40Q64 36 35 40Z", fill="#514663", width=3.4)
    )
    chef = path(
        data="M43 36L42 29C24 24 38 5 51 13Q64 -3 77 13C90 5 104 24 86 29L85 36Q64 33 43 36Z",
        fill=MILK,
        width=3.4,
    ) + line(data="M44 29Q64 26 84 29M56 27L54 22M72 27L74 22", width=2.7, color="#AB8A86")
    antenna = (
        line(data="M65 34Q77 19 62 20T56 13", width=3.6)
        + dot(x=56, y=13, radius=8, fill=CORAL, width=3)
        + dot(x=54, y=11, radius=2.5, fill=MILK)
    )
    return {
        "leaf": leaf,
        "sprout": sprout,
        "duck": duck,
        "yuzu": yuzu,
        "beret": beret,
        "beanie": beanie,
        "wizard": wizard,
        "crown": crown,
        "cap": cap,
        "party": party,
        "tophat": tophat,
        "chef": chef,
        "antenna": antenna,
    }


def extras() -> dict[str, str]:
    return {
        "bowtie": pair(
            part=path(data="M64 111Q39 91 44 115Q44 125 64 112Z", fill=CORAL, width=3)
            + line(data="M53 111L61 112", width=2, color="#A73042")
        )
        + dot(x=64, y=111, radius=6, fill="#FF797D", width=2.7),
        "scarf": path(data="M40 109L31 118L46 123L57 112Z", fill="#1A957E", width=3)
        + path(data="M35 107Q64 114 93 107Q99 114 91 117Q64 122 37 117Q30 114 35 107Z", fill=JADE, width=3)
        + line(data="M46 111L44 116M53 112L51 117M79 112L77 117M86 111L84 116", width=3, color=CREAM),
        "bell": path(data="M38 106Q64 113 90 106L88 112Q64 118 40 112Z", fill=CORAL, width=2.7)
        + dot(x=64, y=114, radius=9, fill=HONEY, width=3)
        + line(data="M57 112H71M64 117V122", width=2.2)
        + dot(x=64, y=117, radius=2.5, fill=INK),
        "bandana": path(data="M34 105Q64 113 94 105L69 122Q64 125 59 122Z", fill=CORAL, width=3)
        + star(x=64, y=115, size=5),
        "flower": path(
            data="M100 43C113 29 123 46 110 50C120 62 101 66 99 55C86 64 81 48 92 47C82 37 100 31 100 43",
            fill=MILK,
            width=2.8,
        )
        + dot(x=101, y=48, radius=5.7, fill=HONEY, width=2.3),
        "star": path(
            data="M99 35L105 42L114 43L108 51L109 60L99 56L91 60L92 51L85 43L95 42Z", fill=HONEY, width=3
        )
        + star(x=98, y=46, size=4),
        "blush": pair(
            part=oval(x=29, y=84, rx=10, ry=5, fill="#FF8280")
            + line(data="M26 82L24 85M31 82L29 85M36 82L34 85", width=1.7, color="#FFE4D9")
        ),
        "freckles": pair(
            part=dot(x=34, y=84, radius=1.6, fill=INK)
            + dot(x=40, y=87, radius=1.6, fill=INK)
            + dot(x=43, y=82, radius=1.6, fill=INK)
        ),
    }


def main() -> None:
    root = (
        Path(sys.argv[1])
        if len(sys.argv) > 1
        else Path(__file__).resolve().parents[1] / "packages" / "core" / "tanuki" / "avatars"
    )
    for folder, parts in (
        ("backgrounds", backgrounds()),
        ("animals", animals()),
        ("eyes", eyes()),
        ("mouths", mouths()),
        ("glasses", glasses()),
        ("hats", hats()),
        ("extras", extras()),
    ):
        directory = root / folder
        directory.mkdir(parents=True, exist_ok=True)
        for name, body in parts.items():
            document = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" stroke-linejoin="round" stroke-linecap="round">{body}</svg>'
            (directory / f"{name}.svg").write_text(document + "\n")


if __name__ == "__main__":
    main()
