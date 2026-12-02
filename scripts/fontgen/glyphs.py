"""手写数学符号字形定义（1000 upem，baseline=0）。"""

from __future__ import annotations

import math
from dataclasses import dataclass

from .geometry import Point, circle, hand_loop, polygon, sample_arc, sample_cubic, sample_ellipse, sample_line, sample_quad, stroke


@dataclass(frozen=True)
class Glyph:
    name: str
    codepoint: int
    width: int
    contours: list[list[Point]]


def _wave(y: float, amp: float, cycles: float) -> list[Point]:
    pts = []
    for i in range(41):
        t = i / 40
        x = 150 + 500 * t
        pts.append((x, y + amp * math.sin(math.tau * cycles * t)))
    return pts


def glyphs() -> list[Glyph]:
    out: list[Glyph] = []

    def add(name: str, cp: int, width: int, contours: list[list[Point]]) -> None:
        out.append(Glyph(name, cp, width, contours))

    add(
        "summation",
        0x2211,
        800,
        stroke(sample_quad((120, 650), (400, 665), (700, 642), 30), 86, 76, 1)
        + stroke(sample_quad((120, 12), (400, -6), (700, 2), 30), 82, 74, 2)
        + stroke(sample_quad((680, 638), (170, 330), (680, 12), 36), 76, 54, 3),
    )
    add(
        "product",
        0x220F,
        800,
        stroke(sample_quad((150, 650), (400, 662), (650, 642), 30), 84, 76, 4)
        + stroke(sample_line((235, 650), (210, 25), 24), 82, 50, 5)
        + stroke(sample_line((565, 650), (600, 25), 24), 82, 50, 6),
    )
    add(
        "integral",
        0x222B,
        700,
        stroke(
            sample_cubic((610, 720), (250, 680), (690, -40), (170, -250), 44),
            98,
            46,
            7,
        ),
    )
    add(
        "infinity",
        0x221E,
        900,
        stroke(
            [
                (450 + 290 * math.cos(math.tau * i / 48), 350 + 130 * math.sin(2 * math.tau * i / 48))
                for i in range(49)
            ],
            82,
            58,
            8,
        ),
    )
    add(
        "radical",
        0x221A,
        900,
        stroke(sample_quad((150, 310), (260, 120), (440, 650), 26), 76, 56, 9)
        + stroke(sample_quad((440, 650), (600, 658), (760, 646), 28), 78, 72, 10),
    )
    add(
        "lessequal",
        0x2264,
        800,
        stroke([(650, 600), (150, 400)], 64, 64, 11)
        + stroke([(150, 400), (650, 200)], 64, 64, 12)
        + stroke([(150, 60), (650, 60)], 64, 64, 13),
    )
    add(
        "greaterequal",
        0x2265,
        800,
        stroke([(150, 600), (650, 400)], 64, 64, 14)
        + stroke([(650, 400), (150, 200)], 64, 64, 15)
        + stroke([(150, 60), (650, 60)], 64, 64, 16),
    )
    add(
        "notequal",
        0x2260,
        800,
        stroke([(150, 520), (650, 520)], 64, 64, 17)
        + stroke([(150, 220), (650, 220)], 64, 64, 18)
        + stroke([(650, 650), (150, 50)], 60, 60, 19),
    )
    add(
        "approxequal",
        0x2248,
        800,
        stroke(_wave(520, 42, 2.0), 62, 62, 20)
        + stroke(_wave(260, 42, 2.0), 62, 62, 21),
    )
    add(
        "equivalent",
        0x2261,
        800,
        stroke([(150, 560), (650, 560)], 62, 62, 22)
        + stroke([(150, 380), (650, 380)], 62, 62, 23)
        + stroke([(150, 200), (650, 200)], 62, 62, 24),
    )
    add(
        "plusminus",
        0x00B1,
        800,
        stroke([(200, 470), (600, 470)], 66, 66, 25)
        + stroke([(400, 660), (400, 280)], 66, 66, 26)
        + stroke([(200, 90), (600, 90)], 62, 62, 27),
    )
    add(
        "times",
        0x00D7,
        800,
        stroke([(200, 600), (600, 200)], 66, 66, 28)
        + stroke([(200, 200), (600, 600)], 66, 66, 29),
    )
    add(
        "divide",
        0x00F7,
        800,
        stroke([(200, 430), (600, 430)], 64, 64, 30)
        + [circle(400, 640, 62, 31), circle(400, 240, 62, 32)],
    )
    add("cdot", 0x00B7, 800, [circle(400, 350, 68, 33)])

    def arrow_right(x0: int = 120, x1: int = 680, y: int = 350) -> list[list[Point]]:
        return stroke([(x0, y), (x1, y)], 66, 62, 40) + stroke(
            [(x1, y), (x1 - 150, y + 140)], 62, 54, 41
        ) + stroke([(x1, y), (x1 - 150, y - 140)], 62, 54, 42)

    add("arrowright", 0x2192, 900, arrow_right())
    add(
        "arrowleft",
        0x2190,
        900,
        stroke([(780, 350), (220, 350)], 66, 62, 43)
        + stroke([(220, 350), (370, 490)], 62, 54, 44)
        + stroke([(220, 350), (370, 210)], 62, 54, 45),
    )
    add(
        "arrowboth",
        0x2194,
        900,
        stroke([(120, 350), (780, 350)], 66, 62, 46)
        + stroke([(780, 350), (630, 490)], 62, 54, 47)
        + stroke([(780, 350), (630, 210)], 62, 54, 48)
        + stroke([(120, 350), (270, 490)], 62, 54, 49)
        + stroke([(120, 350), (270, 210)], 62, 54, 50),
    )
    add(
        "doublerightarrow",
        0x21D2,
        900,
        stroke([(120, 300), (680, 300)], 56, 56, 51)
        + stroke([(120, 410), (680, 410)], 56, 56, 52)
        + stroke([(680, 350), (520, 510)], 56, 50, 53)
        + stroke([(680, 350), (520, 190)], 56, 50, 54),
    )
    add(
        "mapsto",
        0x21A6,
        900,
        stroke([(170, 180), (170, 520)], 58, 58, 55)
        + stroke([(190, 350), (700, 350)], 66, 60, 56)
        + stroke([(700, 350), (550, 500)], 60, 52, 57)
        + stroke([(700, 350), (550, 200)], 60, 52, 58),
    )
    add(
        "element",
        0x2208,
        800,
        stroke(sample_arc(450, 350, 230, 260, 50, 310, 42), 64, 64, 59)
        + stroke([(260, 350), (620, 350)], 62, 62, 60),
    )
    add(
        "notelement",
        0x2209,
        800,
        stroke(sample_arc(450, 350, 230, 260, 50, 310, 42), 62, 62, 61)
        + stroke([(260, 350), (620, 350)], 58, 58, 62)
        + stroke([(640, 640), (180, 80)], 54, 54, 63),
    )
    add(
        "subset",
        0x2282,
        800,
        stroke(sample_arc(450, 350, 230, 260, 45, 315, 44), 66, 66, 64),
    )
    add(
        "superset",
        0x2283,
        800,
        stroke(sample_arc(450, 350, 230, 260, 135, 405, 44), 66, 66, 65),
    )
    add(
        "subsetequal",
        0x2286,
        800,
        stroke(sample_arc(450, 390, 230, 240, 45, 315, 44), 62, 62, 66)
        + stroke([(200, 60), (650, 60)], 60, 60, 67),
    )
    add(
        "supersetequal",
        0x2287,
        800,
        stroke(sample_arc(450, 390, 230, 240, 135, 405, 44), 62, 62, 68)
        + stroke([(200, 60), (650, 60)], 60, 60, 69),
    )
    add(
        "union",
        0x222A,
        800,
        stroke([(200, 640), (200, 300)], 66, 66, 70)
        + stroke(sample_arc(400, 300, 200, 190, 180, 360, 30), 66, 66, 71)
        + stroke([(600, 300), (600, 640)], 66, 66, 72),
    )
    add(
        "intersection",
        0x2229,
        800,
        stroke([(200, 300), (200, 20)], 64, 64, 73)
        + stroke(sample_arc(400, 300, 200, 190, 0, 180, 30), 64, 64, 74)
        + stroke([(600, 300), (600, 20)], 64, 64, 75),
    )
    add(
        "emptyset",
        0x2205,
        800,
        stroke(hand_loop(400, 350, 220, 250, 110), 70, 56, 76)
        + stroke(sample_quad((620, 640), (400, 360), (180, 60), 24), 60, 54, 77),
    )
    add(
        "forall",
        0x2200,
        800,
        stroke([(150, 620), (400, 90)], 66, 62, 78)
        + stroke([(650, 620), (400, 90)], 66, 62, 79)
        + stroke([(245, 330), (555, 330)], 60, 60, 80),
    )
    add(
        "exists",
        0x2203,
        800,
        stroke([(260, 100), (260, 620)], 64, 64, 81)
        + stroke([(260, 620), (650, 620)], 60, 60, 82)
        + stroke([(260, 360), (600, 360)], 58, 58, 83)
        + stroke([(260, 100), (650, 100)], 60, 60, 84),
    )
    add(
        "negation",
        0x00AC,
        800,
        stroke([(160, 430), (640, 430)], 64, 64, 85)
        + stroke([(640, 430), (640, 140)], 58, 58, 86),
    )
    add(
        "logicaland",
        0x2227,
        800,
        stroke([(150, 100), (400, 600)], 66, 62, 87)
        + stroke([(650, 100), (400, 600)], 66, 62, 88),
    )
    add(
        "logicalor",
        0x2228,
        800,
        stroke([(150, 600), (400, 100)], 66, 62, 89)
        + stroke([(650, 600), (400, 100)], 66, 62, 90),
    )
    add(
        "partialdiff",
        0x2202,
        800,
        stroke(hand_loop(390, 250, 190, 160, 95), 70, 54, 91)
        + stroke(sample_cubic((520, 650), (300, 640), (250, 430), (270, 300), 30), 66, 48, 92),
    )
    add(
        "nabla",
        0x2207,
        800,
        stroke([(140, 620), (660, 620)], 64, 64, 93)
        + stroke([(660, 620), (400, 80)], 64, 60, 94)
        + stroke([(400, 80), (140, 620)], 64, 60, 95),
    )
    add("degree", 0x00B0, 650, stroke(hand_loop(380, 560, 92, 92, 120), 56, 46, 96))
    add("prime", 0x2032, 500, stroke([(330, 600), (470, 760)], 54, 44, 97))
    add(
        "doubleprime",
        0x2033,
        600,
        stroke([(300, 600), (430, 760)], 52, 42, 98)
        + stroke([(450, 600), (580, 760)], 52, 42, 99),
    )

    # Greek lowercase
    add(
        "alpha",
        0x03B1,
        650,
        stroke(hand_loop(370, 300, 180, 150, 100), 68, 50, 101)
        + stroke(sample_quad((540, 290), (610, 250), (650, 150), 18), 62, 44, 102),
    )
    add(
        "beta",
        0x03B2,
        650,
        stroke(sample_line((300, 650), (300, -220), 32), 66, 48, 103)
        + stroke(hand_loop(440, 480, 150, 150, 90), 64, 50, 104)
        + stroke(hand_loop(440, 190, 160, 140, 80), 62, 48, 105),
    )
    add(
        "gamma",
        0x03B3,
        650,
        stroke(sample_quad((200, 550), (300, 400), (420, 150), 24), 64, 48, 106)
        + stroke(sample_quad((650, 550), (540, 400), (420, 150), 24), 64, 48, 107)
        + stroke(sample_quad((420, 150), (470, 0), (520, -220), 20), 58, 40, 108),
    )
    add(
        "delta",
        0x03B4,
        650,
        stroke(hand_loop(390, 270, 180, 140, 95), 66, 52, 109)
        + stroke(sample_quad((290, 600), (420, 640), (560, 650), 20), 60, 46, 110),
    )
    add(
        "theta",
        0x03B8,
        650,
        stroke(hand_loop(390, 350, 180, 280, 100), 66, 52, 111)
        + stroke(sample_quad((230, 350), (400, 358), (570, 346), 20), 60, 52, 112),
    )
    add(
        "lambda",
        0x03BB,
        650,
        stroke(sample_quad((200, 650), (320, 390), (450, 120), 26), 64, 48, 113)
        + stroke(sample_quad((450, 120), (550, 350), (650, 650), 26), 62, 46, 114),
    )
    add(
        "mu",
        0x03BC,
        650,
        stroke(sample_line((250, 500), (250, 100), 20), 62, 48, 115)
        + stroke(sample_arc(400, 100, 150, 150, 180, 360, 26), 62, 50, 116)
        + stroke(sample_line((550, 500), (550, 100), 20), 62, 48, 117)
        + stroke(sample_quad((550, 100), (590, -80), (650, -220), 18), 56, 38, 118),
    )
    add(
        "pi",
        0x03C0,
        650,
        stroke(sample_quad((200, 550), (400, 560), (650, 548), 22), 64, 56, 119)
        + stroke(sample_line((300, 550), (300, 100), 20), 60, 46, 120)
        + stroke(sample_line((600, 550), (600, 100), 20), 60, 46, 121),
    )
    add(
        "sigma",
        0x03C3,
        650,
        stroke(hand_loop(350, 300, 170, 150, 90), 66, 50, 122)
        + stroke(sample_quad((500, 300), (580, 240), (650, 150), 18), 60, 42, 123),
    )
    add(
        "phi",
        0x03C6,
        650,
        stroke(sample_line((400, 650), (400, -100), 30), 62, 46, 124)
        + stroke(hand_loop(400, 350, 180, 160, 95), 64, 50, 125),
    )
    add(
        "omega",
        0x03C9,
        650,
        stroke(
            sample_quad((120, 500), (270, 150), (400, 350), 24)
            + sample_quad((400, 350), (530, 150), (680, 500), 24),
            64,
            62,
            126,
        ),
    )

    return out
