"""从一个点开始 · six original animated ink vignettes for Frameflow.
Optional art source. Render to a fresh directory with Python, pycairo, Pillow
and FFmpeg (libx264). The app embeds the finished MP4s, never runs this script.
Coordinates use a 540 x 960 canvas at 2x. All motion is in local 30 fps frames.
Keep the pose choices and durations in sync with skills/packs.rs and presets.json.
"""

import argparse
import random
import subprocess
import sys
from contextlib import contextmanager
from math import cos, pi, sin, tau
from pathlib import Path

import cairo
from PIL import Image

INK = "#172839"
PAPER = "#FFF9EA"
WHITE = "#FFFDF5"
MINT = "#C7E7D8"
TEAL = "#208777"
LEAF = "#6FC4A3"
YELLOW = "#FFCB40"
RED = "#FF654D"
BURNT = "#D84233"
LIGHT = "#FF9B79"
PEACH = "#F7CEAA"
WOOD = "#F6DDAA"
LENGTHS = (75, 75, 60, 75, 105, 90)
STILLS = (49, 39, 39, 52, 99, 58)


def sat(x):
    return min(1, max(x, 0))


def mix(a, b, t):
    return a + (b - a) * t


def lin(t, a, b):
    return sat((t - a) / (b - a))


def ease(t, a, b):
    p = lin(t, a, b)
    return p * p * (3 - 2 * p)


def pop(t, a, b):
    x = lin(t, a, b) - 1
    return 1 + x * x * (2.65 * x + 1.65)


def arc(t, a, b):
    return sin(pi * lin(t, a, b))


def xy(a, b, t):
    return mix(a[0], b[0], t), mix(a[1], b[1], t)


def col(s, alpha=1):
    if len(s) > 7:
        alpha *= int(s[7:], 16) / 255
    c.set_source_rgba(*(int(s[i : i + 2], 16) / 255 for i in (1, 3, 5)), alpha)


@contextmanager
def pose(x, y, a=0, s=1, ys=None):
    c.save()
    c.translate(x, y)
    c.rotate(a)
    c.scale(max(0.0001, s), max(0.0001, ys if ys is not None else s))
    try:
        yield
    finally:
        c.restore()


def paint(fill=None, stroke=INK, w=4):
    if fill:
        col(fill)
        c.fill_preserve()
    if stroke:
        col(stroke)
        c.set_line_width(w)
        c.stroke()
    c.new_path()


def path(p, *rest, fill=None, k=INK, w=4, closed=False):
    c.new_path()
    c.move_to(*p)
    for pt in rest:
        if len(pt) == 2:
            c.line_to(*pt)
        elif len(pt) == 4:
            x, y = c.get_current_point()
            c.curve_to(*xy((x, y), pt[:2], 2 / 3), *xy(pt[2:], pt[:2], 2 / 3), *pt[2:])
        else:
            c.curve_to(*pt)
    if closed:
        c.close_path()
    paint(fill, k, w)


def shape(p, *rest, fill, k=INK, w=4):
    path(p, *rest, fill=fill, k=k, w=w, closed=True)


def oval(x, y, r, h=None, fill=WHITE, k=INK, w=4, a=0):
    if min(r, h or r) < 0.01:
        return
    with pose(x, y, a, r, h or r):
        c.new_path()
        c.arc(0, 0, 1, 0, tau)
    paint(fill, k, w)


def dot(x, y, r, fill=INK):
    oval(x, y, r, fill=fill, k=None)


def box(x, y, w, h, r=8, fill=WHITE, k=INK, sw=4):
    c.new_path()
    for i, (a, b) in enumerate(
        [(x + w - r, y + r), (x + w - r, y + h - r), (x + r, y + h - r), (x + r, y + r)]
    ):
        c.arc(a, b, r, (i - 1) * pi / 2, i * pi / 2)
    c.close_path()
    paint(fill, k, sw)


def shine(x, y, r, a=0, fill=YELLOW):
    if r < 1:
        return
    with pose(x, y, a, r / 20):
        shape((0, -24), (3, -3, 18, 0), (3, 3, 0, 24), (-3, 3, -18, 0), (-3, -3, 0, -24), fill=fill, w=3)


def rays(x, y, r, t, a=-pi, b=0, n=7, h=28, k=INK, w=4):
    for i in range(n):
        ang = mix(a, b, i / max(1, n - 1))
        with pose(x, y, ang):
            if t > 0.01:
                path((r, 0), (r + h * t * (0.87 + 0.15 * cos(i * 3)), 0), k=k, w=w)


def paper():
    col(PAPER)
    c.paint()
    for x in range(0, 541, 25):
        for y in range(5, 960, 25):
            dot(x, y, 1.05, "#CED8C8")


def halo(x, y, r, shade=MINT):
    with pose(x, y, 0, r / 200):
        shape(
            (-185, -44),
            (-131, -233, 131, -233, 181, -58),
            (260, 167, 78, 215, -76, 188),
            (-220, 162, -237, 35, -185, -44),
            fill=shade,
            k=None,
        )
        for i in range(6):
            path((-194 + i * 7, 78 + i * 9), (-171 + i * 7, 60 + i * 9), k="#94C7B5", w=3)


def head(x, y, t, a=0, s=1, eyes=(0, 0), mood="hmm", blink=0, joy=0):
    with pose(x, y, a, s):
        path(
            (-12, -95),
            (-31, -124, -50, -113, -35, -105),
            (-12, -89, 2, -144, 20, -122),
            (26, -112, 9, -100, 3, -96),
            w=5,
        )
        shape(
            (1, -101),
            (57, -102, 102, -63, 102, -4),
            (104, 65, 55, 99, 0, 98),
            (-59, 100, -104, 64, -103, 0),
            (-103, -54, -63, -100, 1, -101),
            fill=WHITE,
            w=6,
        )
        path((-95, 13), (-85, 82, 5, 102, 57, 71), (9, 117, -87, 91, -95, 13), fill="#F9EACC", k=None)
        with pose(*eyes):
            for d in [-1, 1]:
                q = 31 * d
                oval(d * 54, 25, 14, 6, "#FFB497", None, a=d * -0.17)
                for m in [-3, 3]:
                    path((d * 54 + m + 1, 22), (d * 54 + m - 1, 27), w=1.6, k="#F77B68")
                if mood == "squeeze":
                    path((q + 12 * d, -19), (q - 5 * d, -9), (q + 13 * d, -2), w=6)
                elif mood == "happy" or joy > 0.6:
                    path((q - 11, -5), (q, -27, q + 11, -5), w=6)
                elif blink > 0.72:
                    path((q - 8, -7), (q, -5, q + 8, -7), w=5)
                else:
                    h = (1 - 0.92 * blink) * (15 if mood == "wow" else 12)
                    oval(q, -9, 6.3, h, INK, None)
                    if h > 6:
                        dot(q + 1, -9 - 0.45 * h, 2, WHITE)
                if mood == "hmm":
                    if d < 0:
                        path((-44, -43), (-36, -49, -24, -44), w=4.5)
                    else:
                        path((24, -34), (38, -35, 46, -28), w=4.5)
                if mood == "wow":
                    path((q - 9, -42), (q, -50, q + 9, -42), w=4.5)
                if mood == "squeeze":
                    path((q + 12 * d, -33), (q - 3 * d, -28), w=4.5)
            if mood == "hmm":
                path((-7, 27), (2, 24, 13, 27), w=5)
            elif mood == "wow":
                oval(0, 25, 7, 9, INK, None)
            elif mood == "squeeze":
                path((-13, 30), (0, 15, 13, 30), w=5)
            elif mood == "happy":
                shape((-21, 17), (2, 22, 21, 17), (17, 49, -16, 50, -21, 17), fill=INK, w=3)
                path((-10, 35), (0, 27, 10, 35), (2, 41, -5, 40, -10, 35), fill=RED, k=None)
            else:
                path((-16, 20), (0, 38, 18, 19), w=5)


def scarf(x, y, t, a=0, s=1):
    with pose(x, y, a, s):
        m = sin(t * 0.14) * 8
        shape(
            (-29, -1),
            (-69, -8, -72, 31, -119, 16 + m),
            (-109, 39 + m),
            (-127, 52 + m),
            (-78, 65 + m, -64, 27, -22, 20),
            fill=RED,
            w=5,
        )
        path((-109, 35 + m), (-95, 38 + m, -86, 33 + m), w=3, k=BURNT)
        shape(
            (-36, -6),
            (-22, 1, 21, 1, 36, -7),
            (47, -11, 52, 16, 38, 20),
            (15, 28, -19, 29, -38, 20),
            (-50, 16, -47, -10, -36, -6),
            fill=RED,
            w=5,
        )
        path((-29, 6), (-10, 12, 15, 11), k=LIGHT, w=4)


def glove(x, y, s=1):
    oval(x, y, 12 * s, 13 * s, WHITE, INK, 4.5 * s)


def pencil(x, y, a, s=1, color=YELLOW):
    # Tip is the pivot, shaft runs toward -Y.
    with pose(x, y, a, s):
        box(-10, -154, 20, 126, 3, color, INK, 3.7)
        path((-3, -136), (-3, -37), k=WHITE + "95", w=3)
        shape((-10, -30), (-5, -26, 0, -30), (5, -26, 10, -30), (0, 0), fill=PEACH, w=3.4)
        shape((-3, -10), (3, -10), (0, 0), fill=INK, w=2)
        box(-10, -160, 20, 19, 5, RED, INK, 3.4)
        box(-11, -145, 22, 11, 2, "#9EBFB8", INK, 3.3)


def ball(x, y, r, angle):
    with pose(x, y, angle, r / 28):
        shape(
            (-29, 3),
            (-22, -19),
            (-8, -26),
            (6, -21),
            (16, -23),
            (28, -5),
            (26, 13),
            (9, 24),
            (-9, 25),
            (-20, 19),
            fill=WHITE,
            w=3.5,
        )
        path(
            (-24, 1),
            (-9, 10),
            (-9, 20),
            (9, 19),
            (18, 13),
            (21, -5),
            (23, 11),
            (7, 22),
            (-7, 23),
            (-17, 17),
            fill="#D3DACA",
            k=None,
        )
        path((-21, -17), (-10, -5), (-16, 8), w=2.4)
        path((4, -19), (1, -9), (12, -1), (23, -3), w=2.4)
        path((-10, 20), (-4, 8), (6, 7), (11, 13), w=2.4)


def pot(x, y, flowers=False):
    with pose(x, y):
        oval(1, 0, 51, 9, "#D8BA82", None)
        if flowers:
            for i, a in enumerate([-0.62, 0.48, -0.1]):
                with pose(0, -44, a):
                    h = [81, 64, 94][i]
                    shape(
                        (0, 0),
                        (-22, -49, -19, -h + 4, 0, -h),
                        (18, -h + 4, 21, -38, 0, 0),
                        fill=[TEAL, LEAF, LEAF][i],
                        w=3.6,
                    )
                    path((0, -8), (0, -h * 0.7), w=2.7)
        else:
            for i, a in enumerate([-0.29, 0.29, 0.05]):
                with pose((i - 1) * 5, -23, a):
                    pencil(0, 0, 0, [0.81, 0.79, 0.9][i], [RED, TEAL, YELLOW][i])
        shape((-34, -57), (33, -57), (26, -6), (23, 3, -23, 3, -26, -5), fill=RED if flowers else TEAL, w=4)
        box(-37, -63, 74, 14, 5, LIGHT if flowers else LEAF, INK, 3.7)
        path((-21, -41), (-17, -15), w=4, k=WHITE + "AD")


def desk(cup=True):
    path((-20, 590), (210, 586, 560, 591), (585, 710), (-20, 710), fill=WOOD, w=5)
    box(-30, 709, 605, 25, 4, "#E9BF80", INK, 4)
    for i in range(13):
        x = (75 * i + 150) % 467
        y = 600 + (i * 31) % 102
        path((x, y), (x + 15, y + 2, x + 31 + (i * 11) % 35, y), k="#D9B47B", w=2)
    pot(68, 641, True)
    if cup:
        pot(472, 646)


def sheet():
    shape((155, 607), (362, 606), (395, 686), (127, 684), fill="#EDD0A0", k=None)
    shape((153, 602), (365, 599), (397, 678), (126, 680), fill=WHITE, w=3.5)


def desk_body(x, y, t):
    path((x + 7, y + 70), (260, 528, 265, 636), w=11)
    scarf(x + 3, y + 92, t, 0, 1.08)


def puzzled(t):
    halo(269, 445, 227)
    go = ease(t, 14, 33)
    x = 241 - 7 * go
    y = 393 - 22 * go + 3 * sin(t * 0.11)
    desk_body(x, y, t)
    desk()
    sheet()
    head(
        x, y, t, -0.11 + 0.20 * go, 1.12, (9 + 5 * go, 24 - 36 * go), "hmm", arc(t, 19, 24) + arc(t, 56, 60)
    )
    u, v = x - 59, y + 90
    path((248, y + 132), (155, 629), (u, v), w=9)
    glove(u, v, 1.15)
    tx = 290 + sin(t * 0.14) * 6
    ty = 627 - 31 * go + 4 * sin(t * 0.21)
    oval(323, 645, 29, 5, "#E8DFCA", None)
    a = 0.50 + 0.13 * sin(t * 0.18)
    hx = tx + sin(a) * 64
    hy = ty - cos(a) * 64
    path((261, y + 132), (360, 604), (hx, hy), w=9)
    pencil(tx, ty, a, 1.05)
    glove(hx, hy, 1.19)
    with pose(381, 224 + 5 * sin(0.12 * t), 0.17, pop(t, 18, 31)):
        path((-28, -24), (-26, -65, 36, -65, 30, -25), (28, -2, -1, -9, 0, 20), w=20)
        path((-28, -24), (-26, -65, 36, -65, 30, -25), (28, -2, -1, -9, 0, 20), w=11, k=YELLOW)
        oval(0, 46, 10, fill=YELLOW, w=4)
    rays(385, 219, 61, arc(t, 27, 52), -1.2, -0.1, 3, 16, w=4)
    for i in range(3):
        f = pop(t, 4 + i * 5, 11 + i * 5)
        if f > 0:
            dot(103 + i * 24, 254 - 7 * sin(i), 5 * f)


def toss(t):
    halo(269, 445, 227)
    wind = ease(t, 0, 16) - ease(t, 16, 26)
    fling = ease(t, 16, 26) - ease(t, 35, 57)
    x = 244 - 34 * wind + 22 * fling
    y = 389 + 23 * wind - 21 * fling + 4 * sin(0.14 * t)
    desk_body(x, y, t)
    desk(False)
    sheet()
    for i, (bx, by) in enumerate([(78, 683), (132, 673), (117, 637), (382, 674)]):
        ball(bx, by, 27, 0.54 * i)
    pencil(220, 652, 1.46, 0.83)
    path((249, y + 138), (180, 580), (180, 619), w=9)
    glove(180, 619, 1.13)
    head(
        x,
        y,
        t,
        -0.22 * wind + 0.19 * fling,
        1.12,
        (10 + 9 * fling, 17 - 38 * fling),
        "squeeze" if 6 < t < 25 else "hmm",
        arc(t, 50, 56),
    )
    # The hand and paper share the same release position. The paper follows
    # a ballistic arc, then bounces off the table and rolls to a stop.
    hand = (339 - 49 * wind + 71 * fling, 550 + 21 * wind - 154 * fling)
    path((258, y + 129), (383 + 19 * fling, 591 - 97 * fling), hand, w=9)
    if t < 26:
        bx, by = hand[0] + 12, hand[1] - 16
    elif t < 54:
        p = (t - 26) / 28
        bx, by = 422 + 33 * p, 380 + 290 * p - 4 * 265 * p * (1 - p)
        for i in [1, 2]:
            q = max(0, p - 0.037 * i)
            path(
                (bx - 29 - 9 * i, by),
                (422 + 33 * q - 29 - 9 * i, 380 + 290 * q - 4 * 265 * q * (1 - q)),
                w=3,
                k=TEAL,
            )
    else:
        p = lin(t, 54, 68)
        bx, by = 455 + 40 * ease(t, 54, 74), 670 - 4 * 63 * p * (1 - p) - arc(t, 68, 74) * 9
    if t >= 26:
        rays(*hand, 23, arc(t, 24, 37), -2.4, -0.7, 3, 18)
    ball(bx, by, 31, t * 0.17)
    glove(*hand, 1.18)
    with pose(132, 235, -0.2, pop(t, 0, 12) * (1 - ease(t, 30, 43))):
        path(
            (-37, 18),
            (-52, -29, 41, -45, 32, 7),
            (25, 43, -38, 32, -20, -12),
            (3, -60, 46, 23, 2, 25),
            (-46, 27, 9, -65, 13, -6),
            w=5,
        )
    if t >= 54:
        rays(468, 673, 38, arc(t, 53, 64), -2, -0.5, 4, 20, w=3.4)


def bulb(x, y, t):
    with pose(x, y, 0.08 * sin(t * 0.23), pop(t, 7, 20)):
        oval(0, -14, 103, fill="#FCE6A0", k=None)
        rays(0, -14, 85, pop(t, 15, 25) * (0.93 + 0.15 * sin(t * 0.26)), -pi - 0.46, 0.46, 9, 29, w=5)
        shape(
            (-24, 28),
            (-22, 11, -53, 7, -53, -32),
            (-53, -104, 56, -105, 56, -30),
            (56, 8, 25, 9, 24, 28),
            (16, 36, -15, 36, -24, 28),
            fill=YELLOW,
            w=5.5,
        )
        path((-33, -44), (-25, -64, -6, -65), k=WHITE, w=8)
        path((-6, 31), (-10, -16), (-23, -30, -28, -2, -1, -9), (26, -15, 5, -40, 6, 32), w=4)
        dot(0, 59, 12)
        for i in range(3):
            box(-24 + i * 2, 28 + 10 * i, 48 - 4 * i, 11, 5, WHITE if i % 2 == 0 else "#ACC4C2", INK, 3.4)


def idea(t):
    halo(265, 484, 235)
    up = pop(t, 8, 20)
    x = 222 + 9 * up
    y = 463 - 60 * up + sin(t * 0.16) * 4
    path((x - 5, y + 107), (231, 618, 227, 694), w=13)
    path((226, 555), (129, 617, 166, 661), w=13)
    glove(166, 661, 1.45)
    hx = 345 + 54 * up
    hy = 649 - 168 * up
    path((232, 557), (366, 678 - 89 * up), (hx, hy), w=12)
    with pose(hx, hy, 0.1 + 0.89 * (1 - up), 1.4):
        shape(
            (-11, 8),
            (-18, -8, -12, -14, -7, -9),
            (-7, -27),
            (-6, -39, 5, -39, 5, -28),
            (6, -14),
            (21, -13, 19, 4, 10, 10),
            (3, 14, -6, 13, -11, 8),
            fill=WHITE,
            w=3.8,
        )
    scarf(x - 3, y + 112, t, -0.08, 1.4)
    head(
        x,
        y,
        t,
        mix(-0.12, 0.09, up),
        1.28,
        (8 + 11 * up, 14 - 28 * up),
        "hmm" if t < 14 else "wow" if t < 32 else "smile",
        arc(t, 8, 14) + arc(t, 41, 45),
    )
    bulb(368, 206 + 6 * sin(t * 0.19), t)
    for i, (a, b, r) in enumerate([(76, 291, 19), (431, 371, 17), (94, 229, 10), (469, 484, 11)]):
        shine(a, b, r * pop(t, 18 + i * 2, 30 + i * 2), t * 0.017)
    # A cropped desk continues the angle of the first two shots.
    path((-20, 688), (220, 682, 560, 688), (555, 741), (-20, 741), fill=WOOD, w=5)
    box(-30, 741, 600, 17, 4, "#E9BF80", INK, 4)
    shape((150, 697), (359, 695), (386, 727), (117, 728), fill=WHITE, w=3.5)
    pencil(199, 716, 1.51, 0.88)
    pot(486, 717)


def board():
    with pose(270, 448, -0.035):
        box(-197, -267, 412, 568, 10, "#DED6B9", None)
        box(-206, -275, 412, 568, 10, WHITE, INK, 4)
        with pose(0, -275, 0.04):
            box(-63, -18, 126, 36, 2, "#73C1ABB3", TEAL, 2)
            for i in range(6):
                path((-53 + i * 18, 14), (-38 + i * 18, -14), k=WHITE + "77", w=4)
    with pose(65, 686, -0.27):
        box(-33, -22, 66, 44, 8, LIGHT, INK, 4)
        box(-34, -21, 41, 43, 5, LEAF, INK, 3)
        path((-27, -12), (-7, -12), k=WHITE, w=3)
    pencil(85, 361, -0.31, 1.16, TEAL)
    pencil(480, 569, 0.12, 1.4, RED)


def draw_hand(x, y, t, s=1):
    a = 0.65 + 0.075 * sin(t * 0.12)
    hx = x + sin(a) * 78 * s
    hy = y - cos(a) * 78 * s
    path((589, hy + 158), (hx + 115, hy + 75), (hx, hy), w=14)
    pencil(x, y, a, 1.56 * s)
    with pose(hx, hy, a, s):
        shape(
            (-12, 13),
            (-22, 5, -21, -17, -9, -20),
            (5, -23, 16, -19, 16, -6),
            (26, 0, 22, 15, 10, 19),
            (-2, 24, -9, 19, -12, 13),
            fill=WHITE,
            w=4,
        )
        path((-16, -5), (-5, -12, 3, -5), w=3)


def start(t):
    board()
    x = 266 + 180 * (1 - ease(t, 0, 29)) + 197 * ease(t, 44, 71)
    y = 363 - 103 * (1 - ease(t, 0, 29)) - 121 * ease(t, 44, 71) - 16 * arc(t, 12, 27)
    if t >= 29:
        size = pop(t, 29, 42)
        oval(266, 363, 34 * size, fill=YELLOW, w=5 * size)
        rays(266, 363, 46 + 18 * ease(t, 29, 60), arc(t, 29, 60), 0.1, tau - 0.55, 10, 23, w=4)
    draw_hand(x, y, t)
    shine(175, 314, 15 * arc(t, 44, 74), -0.17)
    shine(327, 469, 11 * arc(t, 45, 74), 0.2)


def flower(t):
    # Each segment of the ink is drawn under the pencil before its fill arrives.
    def trace(pts, begin, end, fill=None, w=5):
        nonlocal tip
        u = lin(t, begin, end)
        if t < begin:
            return
        if u == 1:
            path(*pts, fill=fill, w=w)
            tip = pts[-1]
            return
        p = u * (len(pts) - 1)
        i = int(p)
        tip = xy(pts[i], pts[i + 1], p - i)
        path(*pts[: i + 1], tip, w=w)

    def sample(fn, n):
        return [fn(i / n) for i in range(n + 1)]

    tip = (266, 397)
    # Follow one continuous growing line around eight petals.
    for i in range(8):

        def petal(p, i=i):
            a = pi / 2 + (i + p) * tau / 8
            r = 33 + 101 * sin(pi * p) ** 0.67
            return 266 + cos(a) * r, 363 + sin(a) * r

        trace(sample(petal, 32), 6 + i * 5, 11 + i * 5, RED if i % 2 == 0 else LIGHT)
    # Move down to the base of the bloom, pause at each leaf joint.
    trace([(266, 397), (266, 494)], 46, 50, w=7)
    trace(sample(lambda p: (266 + 13 * p * p, 494 + 66 * p), 16), 50, 56, w=7)
    trace(sample(lambda p: (279 + 5 * p, 560 + 48 * p), 16), 66, 70, w=7)
    trace(sample(lambda p: (284 - 7 * p * p, 608 + 48 * p), 16), 80, 85, w=7)
    for side, beg, base in [(1, 56, (279, 560)), (-1, 70, (284, 608))]:

        def leaf(p, base=base, side=side):
            return (
                base[0] + side * (62 - 62 * cos(tau * p) + 15 * sin(tau * p)),
                base[1] - 39 + 39 * cos(tau * p) + 31 * sin(tau * p),
            )

        trace(sample(leaf, 36), beg, beg + 10, LEAF)
        if t >= beg + 10:
            path(base, (base[0] + side * 76, base[1] - 41), w=3.5, k=TEAL)
    if 66 <= t < 70:
        tip = xy((279, 560), (284, 608), lin(t, 66, 70))
    if t >= 80:
        u = lin(t, 80, 85)
        tip = (284 - 7 * u * u, 608 + 48 * u)
    oval(266, 363, 34, fill=YELLOW, w=5)
    if t >= 83:
        for j, (x, y, r) in enumerate([(134, 494, 19), (409, 259, 10), (371, 493, 17), (139, 276, 12)]):
            shine(x, y, r * pop(t, 83 + j * 2, 94 + j * 2), sin(t * 0.1) * 0.2)
    return tip


def grow(t):
    board()
    tx, ty = flower(t)
    draw_hand(
        tx + 195 * (1 - ease(t, 0, 6)) + 330 * ease(t, 85, 101),
        ty - 162 * (1 - ease(t, 0, 6)) + 100 * ease(t, 85, 101),
        t,
        0.88,
    )


def finish(t):
    halo(271, 462, 220)
    lift = pop(t, 3, 21)
    jump = lin(t, 12, 37)
    h = arc(t, 5, 12) * 29 - 4 * jump * (1 - jump) * 91 + arc(t, 37, 45) * 19
    x = 267 + sin(t * 0.13) * 4
    y = 337 + h + 8 * (1 - lift) + sin(t * 0.19) * 2
    y += 18 * (1 - ease(t, 7, 14))
    oval(266, 709, 115 + 0.33 * h, 14 + 0.044 * h, "#B8CDAB", None)
    for side in (-1, 1):
        u = sin(pi * jump)
        ex = 265 + side * (71 + 36 * u)
        ey = 699 + min(0, h) - 30 * u
        path((267, 552 + h), (266 + side * (45 + 18 * u), 632 + h), (ex, ey), w=11)
        with pose(ex, ey, side * u * 0.6):
            oval(side * 9, 0, 21, 10, INK, None)
            path((-13, 6), (side * 8, 7, 18, 6), k=WHITE, w=2.2)
    path((x, y + 70), (264, 561 + h), w=11)
    bx = 267
    by = 558 + h + 37 * (1 - lift) + sin(t * 0.17) * 5
    angle = 0.05 * sin(t * 0.13) - 0.06
    for side in (-1, 1):
        path((264, y + 110), (265 + side * 160, by + 24), (bx + side * 91, by + 5), w=9)
    scarf(x, y + 85, t, 0, 1)
    head(
        x,
        y,
        t,
        0.09 * sin(0.11 * t),
        0.96,
        (0, 7),
        "smile" if t < 14 or 36 < t < 45 else "happy",
        arc(t, 7, 12),
    )
    with pose(bx, by, angle, 0.87):
        box(-106, -131, 212, 263, 6, WHITE, INK, 5)
        with pose(-120, -189, 0, 0.45):
            flower(101)
        for d in [-1, 1]:
            glove(d * 105, 0, 1.35)
    for i, (u, v) in enumerate([(91, 368), (421, 292), (371, 181), (127, 213), (433, 532), (96, 554)]):
        shine(
            u,
            v + 6 * sin(t * 0.15 + i),
            [18, 22, 10, 14, 16, 12][i] * (0.89 + 0.14 * sin(t * 0.2 + i)) * pop(t, 5 + 3 * i, 17 + 3 * i),
            0.17 * sin(i + t * 0.09),
        )
    for i in range(18):
        rng = random.Random(i)
        q = lin(t, 13 + rng.randrange(7), 78 + rng.randrange(11))
        if not 0 < q < 1:
            continue
        ex = 270 + (-1) ** i * (100 + 145 * rng.random()) * min(1, 3 * q) + 12 * sin(11 * q)
        ey = 486 + (220 + 35 * rng.random()) * q - 4 * q * (1 - q) * (195 + 280 * rng.random())
        with pose(ex, ey, 6 * q + i, sin(pi * q) ** 0.55):
            if i % 3 == 0:
                dot(0, 0, 5, TEAL)
            else:
                box(-4, -9, 8, 18, 2, [RED, TEAL, YELLOW][i % 3], INK, 1.4)


def draw(scene, t):
    global c
    surf = cairo.ImageSurface(cairo.FORMAT_RGB24, 1080, 1920)
    c = cairo.Context(surf)
    c.scale(2, 2)
    c.set_line_join(cairo.LINE_JOIN_ROUND)
    c.set_line_cap(cairo.LINE_CAP_ROUND)
    paper()
    (puzzled, toss, idea, start, grow, finish)[scene](t)
    surf.flush()
    return surf


def rgb(scene, t):
    surf = draw(scene, t)
    return Image.frombytes("RGB", (1080, 1920), bytes(surf.get_data()), "raw", "BGRX")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new output directory")
    parser.add_argument("--proof", action="store_true", help="render a sheet of 18 still frames only")
    args = parser.parse_args()
    if sys.byteorder != "little":
        parser.error("Cairo RGB24 is expected in little-endian BGRX order")
    out = args.output
    if out.exists():
        parser.error("choose a new directory to avoid replacing existing media")
    out.mkdir(parents=True)
    if args.proof:
        contact = Image.new("RGB", (6 * 216, 3 * 384))
        for i, n in enumerate(LENGTHS):
            for j, t in enumerate([12, STILLS[i], n - 1]):
                contact.paste(rgb(i, t).resize((216, 384), Image.Resampling.LANCZOS), (216 * i, 384 * j))
        contact.save(out / "proof.jpg", quality=92)
    else:
        strip = Image.new("RGB", (900, 300))
        for i, n in enumerate(LENGTHS):
            if i in (0, 2, 5):
                j = [0, 2, 5].index(i)
                still = rgb(i, STILLS[i]).crop((0, 330, 1080, 1410))
                strip.paste(still.resize((300, 300), Image.Resampling.LANCZOS), (300 * j, 0))
            cmd = [
                "ffmpeg",
                "-hide_banner",
                "-loglevel",
                "error",
                "-n",
                "-f",
                "rawvideo",
                "-pixel_format",
                "bgr0",
                "-video_size",
                "1080x1920",
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-an",
                "-vf",
                "format=yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "slow",
                "-threads",
                "6",
                "-crf",
                "17",
                "-movflags",
                "+faststart",
                str(out / f"{i + 1}.mp4"),
            ]
            with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
                for j in range(n):
                    surf = draw(i, j)
                    proc.stdin.write(surf.get_data())
                proc.stdin.close()
                if proc.wait():
                    raise RuntimeError("FFmpeg failed")
            print(i + 1, n, flush=True)
        strip.save(out / "strip.jpg", quality=92)
