"""Draws the README art as SVG pixel grids. Run: python3 make.py

One palette, one 1-unit grid, one wooden frame. All sprites are original.
"""
from pathlib import Path

PAL = dict(
    ink="#3a2116", bark="#5b3420", wood="#8f5530", plank="#a9693a", oak="#c98a4e", gold="#edb866",
    paper="#f5e3b5", fold="#dcc08a", cream="#fff6dc", soil="#6e452c", furrow="#54331f",
    grass="#7fae4a", moss="#578a42", pine="#396b42", hill="#8fc08a", ridge="#a9d2b4",
    sky="#8accdf", haze="#b4dfe0", glow="#dcefd9", sun="#ffdd69", cloud="#fdfaf0",
    red="#c94f3f", wine="#8f3238", pink="#f0a3ae", orange="#e08a3c", blue="#4a8db7", stone="#8d8a86",
    snow="#eef4f3", frost="#c3d8de", lamp="#8fc6d6",
)
NIGHT = dict(
    PAL, wood="#754528", plank="#8a5531", oak="#ab7140", gold="#d79c55", soil="#49303a", furrow="#372430",
    grass="#3f7060", moss="#2f5751", pine="#234344", hill="#34586b", ridge="#3e5f7c", sky="#1f2b52",
    haze="#2d3d69", glow="#445680", sun="#fbeeb8", cloud="#546792", red="#8d3f4b", wine="#642c40",
    fold="#a99584", lamp="#ffd36b",
)
KEY = {c: n for c, n in zip("#bwpogPfcsgmnRWkObSyG", (
    "ink", "bark", "wood", "plank", "oak", "gold", "paper", "fold", "cream", "soil", "grass", "moss",
    "pine", "red", "wine", "pink", "orange", "blue", "stone", "sun", "gold"))}

FONT = {k: v.split() for k, v in {
    "A": "01110 10001 10001 11111 10001 10001 10001", "B": "11110 10001 10001 11110 10001 10001 11110",
    "D": "11100 10010 10001 10001 10001 10010 11100", "E": "11111 10000 10000 11110 10000 10000 11111",
    "G": "01110 10001 10000 10111 10001 10001 01110", "I": "111 010 010 010 010 010 111",
    "K": "10001 10010 10100 11000 10100 10010 10001", "L": "10000 10000 10000 10000 10000 10000 11111",
    "M": "10001 11011 10101 10101 10001 10001 10001", "N": "10001 11001 10101 10101 10011 10001 10001",
    "P": "11110 10001 10001 11110 10000 10000 10000", "Q": "01110 10001 10001 10001 10101 10010 01101",
    "R": "11110 10001 10001 11110 10100 10010 10001", "S": "01111 10000 10000 01110 00001 00001 11110",
    "T": "11111 00100 00100 00100 00100 00100 00100", "U": "10001 10001 10001 10001 10001 10001 01110",
    "W": "10001 10001 10001 10101 10101 11011 10001", "0": "0110 1001 1001 1001 1001 1001 0110",
    "4": "1001 1001 1001 1111 0001 0001 0001", "9": "0110 1001 1001 0111 0001 0001 0110",
    ":": "0 0 1 0 1 0 0",
}.items()}

# 12 x 12 items. The first six belong to the README sections, in order.
ITEMS = {k: v.strip().split("\n") for k, v in {
    "tested": """
...####.....
..#cbbc#....
.#cbbbbb#...
#cbcbbbbb#..
#bcbbbbbb#..
#bbbbbbbb#..
#cbbbbbbc#..
.#bbbbbb#...
..#cbbc##...
...####o##..
........#oo#
.........###""",
    "plan": """
.##......##.
#RR######RR#
#RRRRRRRRRR#
#WWWWWWWWWW#
#cccccccccc#
#cmmcOOccbc#
#cmmcOOcbbc#
#cccccccccc#
#cRRcyyccSc#
#cRRcyycSSc#
#cccccccccc#
############""",
    "build": """
..#######...
.#SSSSSSc##.
#SSSSSSSScS#
#SSSSSSSSSS#
.####oo####.
....#Gw#....
....#ow#....
....#Gw#....
....#ow#....
....#Gw#....
....#ow#....
.....##.....""",
    "run": """
.###....###.
#mgg#..#ggm#
#gggg##gggg#
.#mgg##ggm#.
..##m##m##..
....#gm#....
....#gm#....
..###gm###..
.#oo####oo#.
#ossssssssw#
#sssosssows#
.##########.""",
    "rescue": """
....####....
...#....#...
..########..
.#Goooooow#.
..########..
..#cyyyyO#..
..#yycyyO#..
..#yccyyO#..
..#yycyyO#..
..########..
.#Goooooow#.
.##########.""",
    "credit": """
............
############
#PcccccccfP#
#fPcccccfPf#
#cfPcccfPfc#
#ccfPffPfcc#
#cccfRRfccc#
#ccfcRRcfcc#
#cfcccccccf#
#fccccccccf#
############
............""",
}.items()}
TRAY = [s.split() for s in (
    "...#..... ..##..#.. .###...#. ####.#.#. ####.#.#. .###...#. ..##..#.. ...#.....",
    "..#####.. .#.....#. #..###..# ..#...#.. ....#.... ....#....",
    "......... ########. #mmmm..#. #mmmm..## #mmmm..## #mmmm..#. ########. .........",
)]


class Grid:
    def __init__(self, w, h):
        self.w, self.h, self.px = w, h, {}

    def dot(self, x, y, c):
        if 0 <= x < self.w and 0 <= y < self.h:
            self.px[x, y] = c

    def box(self, x, y, w, h, c):
        for j in range(y, y + h):
            for i in range(x, x + w):
                self.dot(i, j, c)

    def disc(self, cx, cy, r, c, squash=1.0):
        for y in range(-r, r + 1):
            for x in range(-r, r + 1):
                if x * x + (y / squash) ** 2 <= r * r + r * 0.6:
                    self.dot(cx + x, cy + y, c)

    def sprite(self, x, y, rows, only=None):
        for j, row in enumerate(rows):
            for i, ch in enumerate(row):
                if ch not in ".0":
                    self.dot(x + i, y + j, only or KEY[ch])

    def text(self, x, y, s, c):
        for ch in s:
            self.sprite(x, y, FONT[ch], c)
            x += len(FONT[ch][0]) + 1

    def frame(self, x, y, w, h, fill):
        """The one frame: ink outline with cut corners, lit top edge, oak rim, dark inner lip."""
        self.box(x + 1, y, w - 2, h, "ink")
        self.box(x, y + 1, w, h - 2, "ink")
        self.box(x + 1, y + 1, w - 2, h - 2, "oak")
        self.box(x + 1, y + 1, w - 2, 1, "gold")
        self.box(x + 1, y + h - 2, w - 2, 1, "wood")
        self.box(x + 3, y + 3, w - 6, h - 6, "bark")
        self.box(x + 4, y + 4, w - 8, h - 8, fill)

    def slot(self, x, y, item):
        """20 x 20 parchment slot."""
        self.box(x, y, 20, 20, "ink")
        self.box(x + 1, y + 1, 18, 18, "fold")
        self.box(x + 2, y + 2, 17, 17, "paper")
        self.sprite(x + 4, y + 4, ITEMS[item])

    def paths(self, pal):
        """Merge equal pixels into rectangles, one path per colour."""
        left, out = dict(self.px), {}
        for y in range(self.h):
            for x in range(self.w):
                c = left.get((x, y))
                if c is None:
                    continue
                w = h = 1
                while left.get((x + w, y)) == c:
                    w += 1
                while all(left.get((i, y + h)) == c for i in range(x, x + w)):
                    h += 1
                for j in range(y, y + h):
                    for i in range(x, x + w):
                        del left[i, j]
                out.setdefault(c, []).append(f"M{x} {y}h{w}v{h}h-{w}z")
        return "".join(f'<path fill="{pal[c]}" d="{"".join(d)}"/>' for c, d in out.items())


def save(name, title, w, h, body, scale=4, css=""):
    style = f"<style>@media (prefers-reduced-motion:no-preference){{{css}}}</style>" if css else ""
    Path(__file__).with_name(name + ".svg").write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{w * scale}" height="{h * scale}" '
        f'viewBox="0 0 {w} {h}" shape-rendering="crispEdges" role="img"><title>{title}</title>{style}{body}</svg>\n')


def big(word):
    """Double a word's size and fill its diagonals (the EPX rule)."""
    rows = ["0".join(FONT[c][y] for c in word) for y in range(7)]
    at = lambda x, y: 0 <= y < 7 and 0 <= x < len(rows[0]) and rows[y][x] == "1"
    out = [["0"] * (2 * len(rows[0])) for _ in range(14)]
    for y in range(7):
        for x in range(len(rows[0])):
            up, dn, lt, rt = at(x, y - 1), at(x, y + 1), at(x - 1, y), at(x + 1, y)
            quad = [up if up == lt and up != rt and lt != dn else at(x, y),
                    up if up == rt and up != lt and rt != dn else at(x, y),
                    dn if dn == lt and lt != up and dn != rt else at(x, y),
                    dn if dn == rt and dn != lt and rt != up else at(x, y)]
            for k, on in enumerate(quad):
                out[2 * y + k // 2][2 * x + k % 2] = "1" if on or at(x, y) else "0"
    return out


def tree(g, x, y, r, dark="pine", mid="moss", light="grass"):
    g.box(x - 1, y - r, 3, r + 1, "bark")
    g.box(x - 1, y - r, 1, r + 1, "wood")
    for dx, dy, rr in ((-r // 2, 0, r - 2), (r // 2 + 1, 0, r - 2), (0, -r // 2 - 1, r)):
        g.disc(x + dx, y - r - 2 + dy, rr, "ink" if dark == "pine" else dark)
    for c, o, cut in ((dark, 0, 1), (mid, -1, 2), (light, -2, 4)):
        for dx, dy, rr in ((-r // 2, 0, r - 2), (r // 2 + 1, 0, r - 2), (0, -r // 2 - 1, r)):
            g.disc(x + dx + o // 2, y - r - 2 + dy + o, max(rr - cut, 1), c)


def crop(g, x, y, stage, fruit="red"):
    """A plant on the soil at y: 0 seed, 1 sprout, 2 leafy, 3 ripe."""
    if stage == 0:
        return g.box(x + 1, y, 2, 1, "gold")
    g.box(x + 2, y - 2 * stage, 1, 2 * stage + 1, "moss")
    g.sprite(x, y - 2 * stage - 1, ["gg.gg", ".gmg."], None)
    if stage > 1:
        g.sprite(x, y - 2, ["mg.gm", ".mmm."], None)
    if stage > 2:
        for dx, dy in ((0, -4), (3, -3), (1, -7)):
            g.box(x + dx, y + dy, 2, 2, fruit)


def banner(name, pal, night):
    W, H = 220, 100
    back, front = Grid(W, H), Grid(W, H)
    for x in range(W):
        step = (x * 7 // 11 + x // 5) % 3
        back.box(x, 0, 1, H, "glow")
        back.box(x, 0, 1, 44 + step, "haze")
        back.box(x, 0, 1, 24 + step, "sky")
    back.disc(196, 15, 8, "sun")
    stars = ""
    if night:
        back.disc(200, 12, 7, "sky")
        s1, s2 = Grid(W, H), Grid(W, H)
        for i, (x, y) in enumerate(((10, 9), (27, 21), (44, 6), (70, 5), (96, 9), (131, 4), (158, 8), (176, 24), (212, 30), (16, 34), (184, 5))):
            (s1 if i % 2 else s2).dot(x, y, "cream")
        stars = f'<g class="a">{s1.paths(pal)}</g><g class="b">{s2.paths(pal)}</g>'
    clouds = Grid(W, H)
    for x, y in ((8, 14), (150, 10), (180, 30)):
        clouds.box(x + 4, y, 9, 2, "cloud")
        clouds.box(x + 2, y + 2, 17, 2, "cloud")
        clouds.box(x, y + 4, 23, 2, "cloud")

    bump = lambda x, c, w, h: max(0, h - (x - c) ** 2 * h // (w * w))
    for x in range(W):
        y = 60 - max(bump(x, 30, 48, 17), bump(x, 112, 60, 13), bump(x, 190, 52, 20))
        front.box(x, y, 1, H, "ridge")
        y = 67 - max(bump(x, 0, 40, 12), bump(x, 78, 46, 9), bump(x, 150, 50, 10), bump(x, 220, 40, 8))
        front.box(x, y, 1, H, "hill")
        front.box(x, 69 + (x * 5 // 7) % 2, 1, H, "grass")
    # farmhouse
    front.box(177, 49, 30, 23, "ink")
    front.box(178, 49, 28, 22, "cream" if not night else "fold")
    for y in range(53, 71, 4):
        front.box(178, y, 28, 1, "fold" if not night else "stone")
    for i in range(15):
        half = 5 + i
        front.box(192 - half - 1, 35 + i, 2 * half + 2, 1, "ink")
        front.box(192 - half, 35 + i, 2 * half, 1, "wine" if i % 4 == 3 else "red")
    front.box(186, 34, 12, 1, "ink")
    front.box(201, 32, 5, 9, "ink"); front.box(202, 33, 3, 8, "stone")
    front.box(182, 55, 9, 9, "ink"); front.box(183, 56, 7, 7, "lamp")
    front.box(186, 56, 1, 7, "bark"); front.box(183, 59, 7, 1, "bark")
    front.box(195, 56, 8, 16, "ink"); front.box(196, 57, 6, 14, "plank"); front.box(200, 64, 1, 1, "gold")
    # trees and fence
    tree(front, 14, 74, 11)
    tree(front, 37, 72, 8)
    tree(front, 215, 74, 7)
    for x in range(0, W, 12):
        if not 192 < x < 206:
            front.box(x, 73, 3, 8, "ink"); front.box(x, 73, 2, 7, "oak")
    for y in (75, 78):
        front.box(0, y, 194, 1, "oak"); front.box(206, y, 14, 1, "oak")
    # field: the plants ripen from left to right
    front.box(0, 82, W, 18, "furrow")
    for r, y in enumerate((84, 93)):
        front.box(0, y, W, 6, "soil")
        for x in range(0, W, 5):
            front.box(x + (r * 2), y + 4, 3, 1, "furrow")
        for i, x in enumerate(range(4 + r * 5, W - 6, 11)):
            crop(front, x, y + 2, min(3, i * 4 // 19), ("red", "sun", "orange")[i % 3])
    # sign
    for x in (64, 150):
        front.box(x, 8, 7, 76, "ink"); front.box(x + 1, 9, 5, 74, "wood"); front.box(x + 1, 9, 2, 74, "oak")
    front.frame(52, 13, 117, 52, "wood")
    for k in range(3):
        y = 17 + k * 15
        front.box(56, y, 109, 14, "plank"); front.box(56, y + 14, 109, 1, "bark")
        for i in range(6):
            front.box(60 + (i * 37 + k * 13) % 92, y + 2 + (i * 5) % 11, 8 + i, 1, "wood")
        for x in (58, 161):
            front.box(x, y + 6, 2, 2, "ink"); front.dot(x, y + 6, "stone")
    front.box(56, 61, 109, 1, "plank")
    for word, y in (("LIQUID", 21), ("TASKBAR", 40)):
        glyphs = big(word)
        x = 111 - len(glyphs[0]) // 2
        for dx, dy, c in [(a, b, "ink") for a in (-1, 0, 1) for b in (-1, 0, 1, 2)] + [(0, 0, "cream")]:
            front.sprite(x + dx, y + dy, glyphs, c)
        for j in range(10, 14):
            for i, on in enumerate(glyphs[j]):
                if on == "1":
                    front.dot(x + i, y + j, "gold")
    # ivy on the corners of the sign
    for x, y in ((52, 11), (56, 13), (51, 15), (53, 19), (60, 11), (51, 24), (164, 60), (166, 56), (160, 63), (167, 51)):
        front.sprite(x - 1, y - 1, [".#.", "#g#", "#m#", ".#."])
        front.dot(x, y, "grass")
    front.sprite(54, 9, [".##.", "#kk#", "#yk#", ".##."])
    front.sprite(165, 62, [".##.", "#kk#", "#yk#", ".##."])
    css = ".c{animation:d 60s steps(24) infinite alternate}@keyframes d{to{transform:translateX(24px)}}"
    if night:
        css += ".a,.b{animation:t 4s steps(2) infinite}.b{animation-delay:-2s}@keyframes t{50%{opacity:.35}}"
    save(name, "Wooden sign that reads Liquid Taskbar, in front of a small farm", W, H,
         back.paths(pal) + stars + f'<g class="c">{clouds.paths(pal)}</g>' + front.paths(pal), css=css)


def toolbar():
    g = Grid(220, 30)
    g.frame(0, 0, 220, 30, "wood")
    for i, item in enumerate(ITEMS):
        g.slot(5 + i * 21, 5, item)
    g.box(4, 4, 22, 22, "red"); g.slot(5, 5, "tested")
    g.box(133, 6, 1, 18, "bark"); g.box(134, 6, 1, 18, "oak")
    g.box(137, 5, 78, 20, "ink"); g.box(138, 6, 76, 18, "fold"); g.box(139, 7, 75, 17, "paper")
    for i, icon in enumerate(TRAY):
        g.sprite(143 + i * 13, 11, icon)
    g.box(183, 9, 1, 13, "fold")
    g.text(191, 12, "9:40", "ink")
    save("toolbar", "Drawing of a wooden dock with six item slots, status icons and a clock", 220, 30, g.paths(PAL))


def seasons():
    g = Grid(220, 74)
    g.frame(0, 0, 220, 74, "wood")
    looks = (("SPRING", "sky", "grass", "moss", ("wine", "pink", "cream"), 1),
             ("SUMMER", "sky", "grass", "moss", ("pine", "moss", "grass"), 2),
             ("AUTUMN", "glow", "gold", "oak", ("wine", "red", "orange"), 3),
             ("WINTER", "frost", "snow", "frost", ("stone", "frost", "snow"), 0))
    for i, (word, sky, ground, shade, leaves, stage) in enumerate(looks):
        x = 6 + i * 53
        g.box(x, 6, 49, 62, "ink"); g.box(x + 1, 7, 47, 60, "fold"); g.box(x + 1, 7, 46, 59, "paper")
        g.box(x + 4, 10, 41, 40, "ink")
        s = Grid(39, 38)
        s.box(0, 0, 39, 38, sky)
        for c in range(39):
            s.box(c, 22 - max(0, 6 - (c - 28) ** 2 // 40), 1, 20, shade)
            s.box(c, 25 + (c * 5 // 7) % 2, 1, 20, ground)
        if word == "WINTER":
            for a, b in ((3, 3), (12, 8), (22, 4), (31, 10), (36, 3), (27, 15), (6, 16), (17, 2)):
                s.dot(a, b, "cream")
        else:
            s.disc(33, 5, 3, "sun")
        tree(s, 11, 27, 8, *leaves)
        s.box(0, 31, 39, 7, "snow" if word == "WINTER" else "soil")
        s.box(0, 37 if word != "WINTER" else 31, 39, 1, "furrow" if word != "WINTER" else "frost")
        if word == "WINTER":  # a warm house, and a path to it
            s.box(23, 18, 13, 13, "ink"); s.box(24, 19, 11, 11, "plank")
            for r in range(6):
                s.box(29 - r - 2, 11 + r, 2 * r + 5, 1, "ink"); s.box(29 - r - 1, 11 + r, 2 * r + 3, 1, "snow")
            s.box(21, 17, 17, 1, "ink")
            s.box(25, 21, 4, 4, "sun"); s.box(31, 23, 3, 7, "bark")
            s.box(31, 31, 3, 7, "frost")
        else:
            for k in range(4):
                crop(s, 2 + k * 10, 34, stage, "orange")
        for (a, b), c in s.px.items():
            g.dot(x + 5 + a, 11 + b, c)
        width = sum(len(FONT[ch][0]) + 1 for ch in word) - 1
        g.text(x + (49 - width) // 2, 55, word, "ink")
    save("seasons", "Four parchment panels: spring, summer, autumn, winter", 220, 74, g.paths(PAL))


if __name__ == "__main__":
    banner("banner-day", PAL, False)
    banner("banner-night", NIGHT, True)
    toolbar()
    seasons()
    for item in ITEMS:
        g = Grid(20, 20)
        g.slot(0, 0, item)
        save("item-" + item, "Item slot", 20, 20, g.paths(PAL), scale=2)
