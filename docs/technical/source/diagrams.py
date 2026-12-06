"""Generate publication-quality technical diagrams for the reference PDF."""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

import manual_kit as mk

W, NAVY, RUST, PAPER, INK, HAIR = 1500, "#1d3a5f", "#9a4a24", "#fbfaf6", "#1c1c1c", "#c9c4b8"
FONT = "/usr/share/fonts/truetype/lato/Lato-Regular.ttf"
BOLD = "/usr/share/fonts/truetype/lato/Lato-Bold.ttf"


def _font(size, bold=False):
    return ImageFont.truetype(BOLD if bold else FONT, size)


def _wrap(draw, text, font, width):
    lines, line = [], ""
    for word in text.split():
        candidate = f"{line} {word}".strip()
        if draw.textbbox((0, 0), candidate, font=font)[2] <= width:
            line = candidate
        else:
            if line:
                lines.append(line)
            line = word
    if line:
        lines.append(line)
    return lines


def _box(draw, rect, title, body="", fill="#ffffff", radius=18, title_size=29, body_size=23):
    x1, y1, x2, y2 = rect
    draw.rounded_rectangle(rect, radius=radius, fill=fill, outline=NAVY, width=3)
    tf, bf = _font(title_size, True), _font(body_size)
    lines = _wrap(draw, title, tf, x2 - x1 - 34)
    y = y1 + 18
    for line in lines:
        draw.text((x1 + 18, y), line, fill=NAVY, font=tf)
        y += title_size + 5
    if body:
        y += 7
        for line in _wrap(draw, body, bf, x2 - x1 - 34):
            draw.text((x1 + 18, y), line, fill=INK, font=bf)
            y += body_size + 5


def _arrow(draw, a, b, color=RUST, width=5):
    draw.line([a, b], fill=color, width=width)
    import math
    angle = math.atan2(b[1] - a[1], b[0] - a[0])
    tip, spread = 18, 0.55
    p1 = (b[0] - tip * math.cos(angle - spread), b[1] - tip * math.sin(angle - spread))
    p2 = (b[0] - tip * math.cos(angle + spread), b[1] - tip * math.sin(angle + spread))
    draw.polygon([b, p1, p2], fill=color)


def _save(name, height, painter, caption):
    img = Image.new("RGB", (W, height), PAPER)
    painter(ImageDraw.Draw(img))
    path = Path(mk.CFG["shots"]) / name
    img.save(path, quality=95)
    return mk.figure(name, caption, width=1.0)


def plugin_execution_diagram():
    def paint(d):
        d.text((35, 20), "PLUGIN JOB · ISOLATED PROCESS LIFECYCLE", fill=RUST, font=_font(25, True))
        lanes = [(85, "ANALYST / UI"), (205, "TAURI CORE"), (325, "PLUGIN PROCESS"), (445, "STORAGE")]
        for y, label in lanes:
            d.rectangle((30, y, W - 30, y + 104), fill="#f3f0e8", outline=HAIR, width=2)
            d.text((48, y + 12), label, fill=NAVY, font=_font(22, True))
        _box(d, (285, 108, 525, 169), "Select + run", title_size=24)
        _box(d, (565, 228, 840, 289), "Validate request", title_size=24)
        _box(d, (880, 348, 1125, 409), "Execute plugin", title_size=24)
        _box(d, (1155, 348, 1440, 409), "Return progress + result", title_size=22)
        _box(d, (870, 468, 1115, 529), "Publish metrics", title_size=23)
        _box(d, (1150, 468, 1440, 529), "Retain run folder", title_size=23)
        _arrow(d, (525, 146), (565, 266)); _arrow(d, (840, 266), (880, 386))
        _arrow(d, (1125, 386), (1155, 386)); _arrow(d, (1285, 415), (1045, 477))
        _arrow(d, (1115, 506), (1150, 506))
    return _save("plugin-execution.png", 565, paint,
                 "Plugin execution swimlane. The core validates and supervises an isolated process; published metrics enter SQLite while files remain in the run folder.")


def use_case_diagram():
    def paint(d):
        d.text((35, 22), "SYSTEM BOUNDARY · PRINCIPAL ANALYST USE CASES", fill=RUST, font=_font(25, True))
        d.rounded_rectangle((350, 70, 1450, 555), radius=22, outline=NAVY, width=4, fill="#ffffff")
        d.text((380, 82), "Aerial Analytics Platform", fill=NAVY, font=_font(28, True))
        # Analyst actor
        cx, cy = 160, 275
        d.ellipse((cx - 24, cy - 105, cx + 24, cy - 57), outline=INK, width=5)
        d.line((cx, cy - 57, cx, cy + 45), fill=INK, width=5)
        d.line((cx - 55, cy - 15, cx + 55, cy - 15), fill=INK, width=5)
        d.line((cx, cy + 45, cx - 48, cy + 105), fill=INK, width=5)
        d.line((cx, cy + 45, cx + 48, cy + 105), fill=INK, width=5)
        d.text((85, 405), "Analyst", fill=NAVY, font=_font(27, True))
        cases = ["Organise projects, images and sessions", "Explore images, AOIs and plots on the map",
                 "Configure and execute analysis plugins", "Review and publish analysis results",
                 "Compare dates and export dashboard outputs"]
        ys = [150, 230, 310, 390, 470]
        for y, label in zip(ys, cases):
            d.ellipse((550, y, 1330, y + 58), fill="#f3f0e8", outline=NAVY, width=3)
            f = _font(24)
            tw = d.textbbox((0, 0), label, font=f)[2]
            d.text((550 + (780 - tw) / 2, y + 14), label, fill=INK, font=f)
            _arrow(d, (215, cy), (550, y + 29), color=HAIR, width=3)
    return _save("system-use-cases.png", 590, paint,
                 "System use-case overview. The analyst interacts with the desktop application; plugin processes and persistent storage are internal platform components.")


def data_flow_diagram():
    def paint(d):
        d.text((35, 20), "ANALYSIS DATA FLOW · FROM SOURCE IMAGE TO REPORT", fill=RUST, font=_font(25, True))
        labels = [
            ("Imagery", "RGB image + extracted metadata"),
            ("Project context", "Project · session · AOI / plot"),
            ("Plugin job", "Module 2 validates and supervises"),
            ("Published result", "Metrics in SQLite · files by path"),
            ("Analysis views", "Plots · temporal comparison · dashboard"),
        ]
        x0, gap, bw = 30, 25, 270
        y = 110
        for i, (title, body) in enumerate(labels):
            x = x0 + i * (bw + gap)
            _box(d, (x, y, x + bw, y + 132), title, body, fill="#ffffff" if i % 2 == 0 else "#f3f0e8",
                 title_size=28, body_size=23)
            if i < len(labels) - 1:
                _arrow(d, (x + bw, y + 66), (x + bw + gap, y + 66))
        d.rounded_rectangle((190, 340, 660, 465), radius=16, fill="#ffffff", outline=NAVY, width=3)
        d.text((220, 360), "SQLite · structured records", fill=NAVY, font=_font(28, True))
        d.text((220, 405), "projects · sessions · results · indicators", fill=INK, font=_font(23))
        d.rounded_rectangle((820, 340, 1310, 465), radius=16, fill="#ffffff", outline=NAVY, width=3)
        d.text((850, 360), "Run directory · file artifacts", fill=NAVY, font=_font(28, True))
        d.text((850, 405), "masks · previews · GeoJSON · result.yaml", fill=INK, font=_font(23))
        _arrow(d, (900, 242), (430, 340)); _arrow(d, (900, 242), (1065, 340))
        d.text((35, 515), "Published records retain paths to their run files; modules read stored results without recomputing them.",
               fill=RUST, font=_font(22))
    return _save("analysis-data-flow.png", 570, paint,
                 "Data-flow diagram for one analysis. SQLite stores structured facts; masks and other artifacts remain in retained run folders and are referenced by path.")
