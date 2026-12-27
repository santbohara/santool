#!/usr/bin/env python3
"""Draws the Santool logo and icons. Run from the project folder: python3 data/draw.py"""
import math, os, subprocess
ICONS = "data/icons/scalable/actions"
os.makedirs(ICONS, exist_ok=True)
f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")

def line(x1, y1, x2, y2, w=1.6):
    d = math.hypot(x2 - x1, y2 - y1); nx, ny = -(y2 - y1) / d * w / 2, (x2 - x1) / d * w / 2; r = f(w / 2)
    return f"M{f(x1+nx)} {f(y1+ny)}L{f(x2+nx)} {f(y2+ny)}A{r} {r} 0 0 0 {f(x2-nx)} {f(y2-ny)}L{f(x1-nx)} {f(y1-ny)}A{r} {r} 0 0 0 {f(x1+nx)} {f(y1+ny)}Z"
def path(*p, w=1.6): return "".join(line(*a, *b, w) for a, b in zip(p, p[1:]))
def disc(x, y, r): return f"M{f(x-r)} {f(y)}A{f(r)} {f(r)} 0 1 0 {f(x+r)} {f(y)}A{f(r)} {f(r)} 0 1 0 {f(x-r)} {f(y)}Z"
def hole(x, y, r): return f"M{f(x-r)} {f(y)}A{f(r)} {f(r)} 0 1 1 {f(x+r)} {f(y)}A{f(r)} {f(r)} 0 1 1 {f(x-r)} {f(y)}Z"
def ring(x, y, r, w=1.6): return disc(x, y, r + w / 2) + hole(x, y, r - w / 2)
def box(x, y, w, h): return f"M{f(x)} {f(y)}V{f(y+h)}H{f(x+w)}V{f(y)}Z"
def frame(x, y, w, h, t=1.6): return path((x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y), w=t)
def arc(x, y, r, a, b, w=1.6, n=14):
    p = [(x + r * math.cos(math.radians(a + (b - a) * i / n)), y + r * math.sin(math.radians(a + (b - a) * i / n))) for i in range(n + 1)]
    return path(*p, w=w)
def brace(x, s): return path((x + 2.4 * s, 2.5), (x + s, 3.3), (x + s, 6.6), (x, 8), (x + s, 9.4), (x + s, 12.7), (x + 2.4 * s, 13.5))
left, right = lambda x: path((x + 3, 4.5), (x, 8), (x + 3, 11.5)), lambda x: path((x, 4.5), (x + 3, 8), (x, 11.5))

icons = {
 "json-yaml": path((2, 5), (12.5, 5)) + path((10, 2.3), (13, 5), (10, 7.7)) + path((14, 11), (3.5, 11)) + path((6, 8.3), (3, 11), (6, 13.7)),
 "json-csv": frame(2, 3, 12, 10) + line(2, 6.5, 14, 6.5) + line(6.3, 3, 6.3, 13),
 "timestamp": ring(8, 8, 6) + path((8, 4.6), (8, 8), (10.6, 9.6)),
 "number-base": line(6, 2.5, 4.6, 13.5) + line(11.4, 2.5, 10, 13.5) + line(2.5, 5.7, 13.8, 5.7) + line(2.2, 10.3, 13.5, 10.3),
 "cron": frame(2, 3.4, 12, 10.2) + line(2, 6.8, 14, 6.8) + line(5, 1.8, 5, 4) + line(11, 1.8, 11, 4) + disc(8, 10.2, 1.4),
 "base64": path((5.6, 3), (2.4, 7), (2.4, 11)) + ring(4.4, 10.6, 2) + path((12.4, 13), (12.4, 3), (8.8, 9.4), (14, 9.4)),
 "base64-image": frame(2, 3, 12, 10) + disc(5.4, 6.2, 1.2) + path((2.6, 12), (6.6, 8.6), (8.6, 10.2), (11, 7.6), (13.6, 10.4)),
 "url": arc(5.2, 10.8, 3, 20, 250) + arc(10.8, 5.2, 3, 200, 430) + line(6, 10, 10, 6),
 "html": left(1.6) + right(11.4) + line(9.4, 3.4, 6.6, 12.6),
 "gzip": path((8, 1.6), (8, 5.6)) + path((5.6, 3.6), (8, 6), (10.4, 3.6)) + path((8, 14.4), (8, 10.4)) + path((5.6, 12.4), (8, 10), (10.4, 12.4)) + line(2.4, 8, 13.6, 8),
 "jwt": ring(5, 8, 2.8) + path((7.8, 8), (14, 8), (14, 10.8)) + line(11, 8, 11, 10.2),
 "certificate": path((9, 11), (2, 11), (2, 2.8), (14, 2.8), (14, 6)) + line(4.6, 5.8, 9, 5.8) + ring(11.6, 9.4, 2) + path((10.6, 11.4), (10.6, 14.4), (11.6, 13.6), (12.6, 14.4), (12.6, 11.4), w=1.2),
 "qr": frame(2, 2, 4.4, 4.4) + frame(9.6, 2, 4.4, 4.4) + frame(2, 9.6, 4.4, 4.4) + box(8.8, 8.8, 2, 2) + box(12.8, 8.8, 2, 2) + box(10.8, 10.8, 2, 2) + box(8.8, 12.8, 2, 2) + box(12.8, 12.8, 2, 2),
 "json": brace(1.8, 1.4) + brace(14.2, -1.4) + disc(8, 8, 1.2),
 "sql": "".join(arc(8, y, 1, 0, 0) for y in ()) + path((2.6, 3.8), (2.6, 12.2)) + path((13.4, 3.8), (13.4, 12.2)) + "".join(path(*[(8 + 5.4 * math.cos(math.radians(a)), y + 1.9 * math.sin(math.radians(a))) for a in rng]) for y, rng in ((3.8, range(0, 361, 20)), (8, range(0, 181, 20)), (12.2, range(0, 181, 20)))),
 "xml": left(1.6) + right(11.4) + disc(6.2, 8, 0.95) + disc(9.8, 8, 0.95),
 "uuid": arc(8, 9, 6, 180, 360) + arc(8, 9, 3.2, 180, 360) + line(2, 9, 2, 11.4) + line(4.8, 9, 4.8, 13.2) + line(8, 8.6, 8, 14) + line(11.2, 9, 11.2, 13.2) + line(14, 9, 14, 11.4),
 "password": frame(3, 7.2, 10, 6.4) + arc(8, 5.2, 3, 180, 360) + line(5, 5.2, 5, 7) + line(11, 5.2, 11, 7) + disc(8, 10.4, 1.2),
 "hash": path((8, 1.8), (13.4, 3.8), (13.4, 8), (11.4, 11.8), (8, 14.2), (4.6, 11.8), (2.6, 8), (2.6, 3.8), (8, 1.8)) + path((5.6, 8), (7.4, 9.8), (10.6, 6)),
 "regex": disc(3.6, 12, 1.5) + line(10, 2.2, 10, 10.2) + line(6.5, 4.2, 13.5, 8.2) + line(13.5, 4.2, 6.5, 8.2),
 "jsonpath": disc(3.4, 3.6, 1.6) + path((3.4, 4), (3.4, 12), (9.6, 12)) + line(3.4, 7.8, 9.6, 7.8) + disc(11.6, 7.8, 1.6) + disc(11.6, 12, 1.6),
 "diff": line(2, 5, 7, 5) + line(4.5, 2.5, 4.5, 7.5) + line(9, 11, 14, 11) + line(12.4, 2.4, 3.6, 13.6, 1.2),
 "list-compare": ring(5.8, 8, 4) + ring(10.2, 8, 4),
 "escape": path((2.6, 6.4), (2.6, 3)) + path((5.6, 6.4), (5.6, 3)) + line(6.6, 3, 11.2, 13) + path((13.4, 13), (13.4, 9.6)),
 "text": path((1.8, 12.6), (5.2, 3.4), (8.6, 12.6)) + line(3.2, 9.4, 7.2, 9.4) + ring(11.8, 10.4, 2.1) + line(13.9, 8, 13.9, 12.8),
 "xml-check": left(1.6) + right(11.4) + path((5.8, 8.2), (7.4, 9.8), (10.2, 6)),
 "markdown": frame(1.6, 3.4, 12.8, 9.2, 1.4) + path((3.8, 10.2), (3.8, 5.8), (5.7, 8), (7.6, 5.8), (7.6, 10.2), w=1.4) + path((11.2, 5.8), (11.2, 10), w=1.4) + path((9.6, 8.6), (11.2, 10.2), (12.8, 8.6), w=1.4),
 "nepali-date": frame(2, 3.4, 12, 10.2) + line(2, 6.6, 14, 6.6) + line(5, 1.8, 5, 4) + line(11, 1.8, 11, 4) + path((6, 8.6), (10.4, 10.2), (6, 11.6), (6, 8.6), w=1.2),
 "land-area": path((1.8, 12.8), (5.8, 5.2), (8.4, 9.4), (10.2, 7), (14.2, 12.8), (1.8, 12.8)) + disc(11.4, 3.8, 1.5),
 "units": path((1.8, 10.8), (10.8, 1.8), (14.2, 5.2), (5.2, 14.2), (1.8, 10.8)) + line(5, 7.8, 6.8, 9.6, 1.3) + line(7.6, 5.2, 9.4, 7, 1.3),
 "calculator": frame(3, 2, 10, 12) + line(5.8, 5.2, 10.2, 5.2) + "".join(disc(x, y, 0.95) for x in (5.8, 8, 10.2) for y in (8.4, 11.2)),
 "color-convert": path((8, 2), (4.6, 7), (3.8, 9.6), (4.8, 12.2), (8, 13.9), (11.2, 12.2), (12.2, 9.6), (11.4, 7), (8, 2)) + arc(8, 9.6, 1.9, 90, 180, 1.3),
 "palette": ring(8, 8, 6) + disc(5.2, 7, 1.1) + disc(8, 5, 1.1) + disc(10.8, 7, 1.1) + disc(8.8, 11, 1.5),
 "contrast": ring(8, 8, 6) + "M8 2A6 6 0 0 1 8 14Z",
 "image-palette": frame(2, 2, 12, 7.4) + path((3, 8.6), (6.4, 5.6), (8.4, 7.4), (10.4, 5.4), (13, 8), w=1.4) + box(2, 11.6, 3.2, 3) + box(6.4, 11.6, 3.2, 3) + box(10.8, 11.6, 3.2, 3),
 "pick": path((8.6, 5.2), (2.8, 11), (2.4, 13.6), (5, 13.2), (10.8, 7.4), w=1.4) + line(7.4, 4, 12, 8.6, 1.8) + line(10.2, 5.8, 12.4, 3.6, 3.4),
 "sidebar": frame(2, 3, 12, 10) + line(6.4, 3, 6.4, 13),
 "star": "M8 1.4L10 5.8L14.8 6.3L11.2 9.5L12.2 14.2L8 11.8L3.8 14.2L4.8 9.5L1.2 6.3L6 5.8Z",
}
for n, d in icons.items():
    open(f"{ICONS}/st-{n}-symbolic.svg", "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#222" d="{d}"/></svg>\n')

# The logo: two blue code brackets, < and >, facing outwards around the centre.
def bracket(tip, side, half=38, reach=27, thick=23):
    x = lambda v: tip + side * v
    return f"M{x(0)} 64L{x(reach)} {64-half}H{x(reach+thick)}L{x(thick)} 64L{x(reach+thick)} {64+half}H{x(reach)}Z"
logo = f'''<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">
<defs><linearGradient id="l" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1a8fc6"/><stop offset="1" stop-color="#0a6699"/></linearGradient>
<linearGradient id="r" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#45c6fa"/><stop offset="1" stop-color="#149fe4"/></linearGradient></defs>
<path fill="url(#l)" d="{bracket(4, 1)}"/>
<path fill="url(#r)" d="{bracket(124, -1)}"/>
</svg>
'''
os.makedirs("data/icons/scalable/apps", exist_ok=True)
APP = "data/icons/scalable/apps/local.Santool.svg"
open(APP, "w").write(logo)
for size, out in ((48, "data/tray.png"), (128, "data/local.Santool.png")):
    subprocess.run(["magick", "-background", "none", "-density", str(72 * size / 128 * 4), APP, "-resize", f"{size}x{size}", "-strip", f"PNG32:{out}"], check=True)

files = sorted(os.path.join(r, n) for r, _, ns in os.walk("data/icons") for n in ns if n.endswith(".svg"))
open("data/resources.xml", "w").write('<?xml version="1.0" encoding="UTF-8"?>\n<gresources><gresource prefix="/local/Santool">\n<file>style.css</file>\n<file>modern.css</file>\n<file>window-buttons.css</file>\n'
    + "".join(f"<file>{p[5:]}</file>\n" for p in files) + "</gresource></gresources>\n")
