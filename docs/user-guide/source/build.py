"""Builds the Aerial Analytics Platform user guide as a classic printed manual.

Usage: python build_book.py <shots_dir> <logo.png> <out.pdf>
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from reportlab.lib import colors
from reportlab.lib.enums import TA_CENTER, TA_JUSTIFY, TA_LEFT
from reportlab.lib.fonts import addMapping
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import mm
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import (
    BaseDocTemplate, CondPageBreak, Flowable, Frame, Image as RLImage, KeepTogether,
    NextPageTemplate, PageBreak, PageTemplate, Paragraph, Spacer, Table, TableStyle,
)
from reportlab.platypus.tableofcontents import TableOfContents

SHOTS, LOGO, OUT = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
WORK = OUT.parent / "_book_work"
WORK.mkdir(parents=True, exist_ok=True)

# ---- Typography ----------------------------------------------------------------
N, L, D = "/usr/share/fonts/truetype/noto/", "/usr/share/fonts/truetype/lato/", "/usr/share/fonts/truetype/dejavu/"
for name, path in {
    "Serif": N + "NotoSerif-Regular.ttf", "Serif-Bold": N + "NotoSerif-Bold.ttf",
    "Serif-Italic": N + "NotoSerif-Italic.ttf", "Serif-BoldItalic": N + "NotoSerif-BoldItalic.ttf",
    "Display": N + "NotoSerifDisplay-Regular.ttf", "Display-Italic": N + "NotoSerifDisplay-Italic.ttf",
    "Display-Bold": N + "NotoSerifDisplay-Bold.ttf",
    "Sans": L + "Lato-Regular.ttf", "Sans-Bold": L + "Lato-Bold.ttf", "Sans-Semi": L + "Lato-Semibold.ttf",
    "Sans-Italic": L + "Lato-Italic.ttf", "Sans-Light": L + "Lato-Light.ttf", "Sans-Black": L + "Lato-Black.ttf",
    "Mono": D + "DejaVuSansMono.ttf",
}.items():
    pdfmetrics.registerFont(TTFont(name, path))
addMapping("Serif", 0, 0, "Serif"); addMapping("Serif", 1, 0, "Serif-Bold")
addMapping("Serif", 0, 1, "Serif-Italic"); addMapping("Serif", 1, 1, "Serif-BoldItalic")
addMapping("Sans", 0, 0, "Sans"); addMapping("Sans", 1, 0, "Sans-Bold")
addMapping("Sans", 0, 1, "Sans-Italic"); addMapping("Sans", 1, 1, "Sans-Bold")

ACCENT = colors.HexColor("#1d3a5f")      # deep navy
ACCENT_HEX = "#1d3a5f"
WARM = colors.HexColor("#9a4a24")        # muted rust for numbers
INK = colors.HexColor("#1c1c1c")
MUTED = colors.HexColor("#6b6b6b")
HAIR = colors.HexColor("#c9c4b8")
TINT = colors.HexColor("#f3f0e8")         # warm paper tint for notes
PAPER = colors.HexColor("#fbfaf6")

PAGE_W, PAGE_H = A4
INNER, OUTER, TOP, BOTTOM = 26 * mm, 22 * mm, 26 * mm, 24 * mm
TEXT_W = PAGE_W - INNER - OUTER

S = {
    "body": ParagraphStyle("body", fontName="Serif", fontSize=10, leading=15, textColor=INK, alignment=TA_JUSTIFY, spaceAfter=7),
    "lead": ParagraphStyle("lead", fontName="Serif-Italic", fontSize=11.5, leading=17, textColor=colors.HexColor("#3a3a3a"), spaceAfter=10),
    "h2": ParagraphStyle("h2", fontName="Sans-Bold", fontSize=13.5, leading=18, textColor=ACCENT, spaceBefore=16, spaceAfter=6, keepWithNext=1),
    "h3": ParagraphStyle("h3", fontName="Sans-Bold", fontSize=10.5, leading=14, textColor=INK, spaceBefore=10, spaceAfter=4, keepWithNext=1),
    "cap": ParagraphStyle("cap", fontName="Sans", fontSize=8.4, leading=11.5, textColor=MUTED, alignment=TA_LEFT, spaceBefore=5, spaceAfter=12),
    "step": ParagraphStyle("step", fontName="Serif", fontSize=10, leading=15, textColor=INK, leftIndent=20, bulletIndent=2, spaceAfter=4, bulletFontName="Sans-Bold", bulletColor=WARM),
    "bullet": ParagraphStyle("bullet", fontName="Serif", fontSize=10, leading=15, textColor=INK, leftIndent=14, bulletIndent=3, spaceAfter=3, bulletColor=WARM),
    "code": ParagraphStyle("code", fontName="Mono", fontSize=8.6, leading=12.5, textColor=INK),
    "toc1": ParagraphStyle("toc1", fontName="Sans-Bold", fontSize=10.5, leading=20, textColor=INK, spaceBefore=4),
    "toc2": ParagraphStyle("toc2", fontName="Serif", fontSize=9.6, leading=15, leftIndent=18, textColor=colors.HexColor("#3a3a3a")),
    "cell": ParagraphStyle("cell", fontName="Serif", fontSize=8.9, leading=12.4, textColor=INK),
    "cellh": ParagraphStyle("cellh", fontName="Sans-Bold", fontSize=8.4, leading=11, textColor=ACCENT),
    "legend": ParagraphStyle("legend", fontName="Serif", fontSize=9, leading=13, textColor=INK),
    "note": ParagraphStyle("note", fontName="Serif", fontSize=9.4, leading=14, textColor=INK),
    "notelabel": ParagraphStyle("notelabel", fontName="Sans-Bold", fontSize=8, leading=10, textColor=ACCENT),
    "small": ParagraphStyle("small", fontName="Serif", fontSize=8.6, leading=12.5, textColor=MUTED),
    "imprint": ParagraphStyle("imprint", fontName="Serif", fontSize=8.6, leading=13, textColor=colors.HexColor("#444444")),
}


def ui(t):
    """An on-screen label, set as in printed manuals: bold sans."""
    return f'<font name="Sans-Bold" color="#1c1c1c">{t}</font>'


def code_inline(t):
    return f'<font name="Mono" size="8.8">{t}</font>'


# ---- Numbering state ---------------------------------------------------------------
STATE = {"ch": 0, "sec": 0, "fig": 0}


def P(t, s="body"):
    return Paragraph(t, S[s])


def H2(t):
    STATE["sec"] += 1
    num = f"{STATE['ch']}.{STATE['sec']}" if isinstance(STATE["ch"], int) and STATE["ch"] > 0 else None
    label = f'<font color="#9a4a24">{num}</font>&nbsp;&nbsp;{t}' if num else t
    p = Paragraph(label, S["h2"])
    p._toc_text = f"{num}  {t}" if num else t
    return p


def H2F(title, fig):
    """A section heading glued to the figure that opens the section."""
    return KeepTogether([H2(title), fig])


def steps(items, start=1):
    return [Paragraph(t, S["step"], bulletText=f"{i}.") for i, t in enumerate(items, start)]


def bullets(items):
    return [Paragraph(t, S["bullet"], bulletText="–") for t in items]


def code(lines):
    t = Table([[Paragraph((l.replace(" ", "&nbsp;") or "&nbsp;"), S["code"])] for l in lines], colWidths=[TEXT_W - 20])
    t.setStyle(TableStyle([
        ("BACKGROUND", (0, 0), (-1, -1), colors.HexColor("#f1efea")),
        ("LINEBEFORE", (0, 0), (0, -1), 1.2, HAIR),
        ("LEFTPADDING", (0, 0), (-1, -1), 10),
        ("TOPPADDING", (0, 0), (-1, -1), 1), ("BOTTOMPADDING", (0, 0), (-1, -1), 1),
        ("TOPPADDING", (0, 0), (-1, 0), 6), ("BOTTOMPADDING", (0, -1), (-1, -1), 6),
    ]))
    return KeepTogether([Spacer(1, 1), t, Spacer(1, 7)])


def note(kind, text):
    label = {"note": "NOTE", "tip": "TIP", "warn": "IMPORTANT", "caution": "CAUTION"}[kind]
    t = Table([[Paragraph(label, S["notelabel"])], [Paragraph(text, S["note"])]], colWidths=[TEXT_W - 16])
    t.setStyle(TableStyle([
        ("BACKGROUND", (0, 0), (-1, -1), TINT),
        ("LINEABOVE", (0, 0), (-1, 0), 0.8, ACCENT),
        ("LEFTPADDING", (0, 0), (-1, -1), 12), ("RIGHTPADDING", (0, 0), (-1, -1), 12),
        ("TOPPADDING", (0, 0), (-1, 0), 8), ("BOTTOMPADDING", (0, 0), (-1, 0), 1),
        ("TOPPADDING", (0, 1), (-1, 1), 2), ("BOTTOMPADDING", (0, 1), (-1, 1), 9),
    ]))
    return KeepTogether([Spacer(1, 3), t, Spacer(1, 10)])


def table(rows, widths):
    data = [[Paragraph(str(c), S["cellh"] if r == 0 else S["cell"]) for c in row] for r, row in enumerate(rows)]
    total = sum(widths)
    t = Table(data, colWidths=[TEXT_W * w / total for w in widths], repeatRows=1)
    t.setStyle(TableStyle([
        ("LINEABOVE", (0, 0), (-1, 0), 1.0, ACCENT),
        ("LINEBELOW", (0, 0), (-1, 0), 0.6, ACCENT),
        ("LINEBELOW", (0, 1), (-1, -2), 0.3, HAIR),
        ("LINEBELOW", (0, -1), (-1, -1), 1.0, ACCENT),
        ("VALIGN", (0, 0), (-1, -1), "TOP"),
        ("LEFTPADDING", (0, 0), (-1, -1), 4), ("RIGHTPADDING", (0, 0), (-1, -1), 6),
        ("TOPPADDING", (0, 0), (-1, -1), 5), ("BOTTOMPADDING", (0, 0), (-1, -1), 5),
    ]))
    return KeepTogether([t, Spacer(1, 10)]) if len(rows) < 12 else t


class Marker(Flowable):
    """A small numbered disc matching the markers drawn on screenshots."""

    def __init__(self, n, size=11):
        super().__init__()
        self.n, self.size = n, size
        self.width = self.height = size

    def draw(self):
        r = self.size / 2
        self.canv.setFillColor(ACCENT); self.canv.circle(r, r, r, stroke=0, fill=1)
        self.canv.setFillColor(colors.white); self.canv.setFont("Sans-Bold", self.size * 0.62)
        self.canv.drawCentredString(r, r - self.size * 0.22, str(self.n))


# ---- Screenshots ------------------------------------------------------------------
MARK_FONT = ImageFont.truetype(L + "Lato-Bold.ttf", 27)


def annotate(name, marks, crop=None):
    img = Image.open(SHOTS / name).convert("RGB")
    if crop:
        img = img.crop(crop)
        marks = [(x - crop[0], y - crop[1]) for x, y in marks]
    d = ImageDraw.Draw(img)
    for i, (x, y) in enumerate(marks, 1):
        r = 19
        d.ellipse((x - r - 3, y - r - 3, x + r + 3, y + r + 3), fill="white")
        d.ellipse((x - r, y - r, x + r, y + r), fill=ACCENT_HEX)
        tw = d.textlength(str(i), font=MARK_FONT)
        d.text((x - tw / 2, y - 17), str(i), fill="white", font=MARK_FONT)
    out = WORK / f"ann_{name}"
    img.save(out)
    return out


def figure(name, caption, marks=None, legend=None, width=1.0, crop=None):
    path = annotate(name, marks or [], crop) if (marks or crop) else SHOTS / name
    w, h = Image.open(path).size
    fw = TEXT_W * width
    img = RLImage(str(path), width=fw, height=fw * h / w)
    frame = Table([[img]], colWidths=[fw + 1.2])
    frame.setStyle(TableStyle([
        ("BOX", (0, 0), (-1, -1), 0.5, HAIR),
        ("LEFTPADDING", (0, 0), (-1, -1), 0), ("RIGHTPADDING", (0, 0), (-1, -1), 0),
        ("TOPPADDING", (0, 0), (-1, -1), 0), ("BOTTOMPADDING", (0, 0), (-1, -1), 0),
        ("ALIGN", (0, 0), (-1, -1), "CENTER"),
    ]))
    STATE["fig"] += 1
    num = f"{STATE['ch']}.{STATE['fig']}"
    cap = Paragraph(f'<font name="Sans-Bold" color="#1d3a5f">Figure {num}</font>&nbsp;&nbsp;{caption}', S["cap"])
    holder = Table([[frame], [cap]], colWidths=[fw + 2])
    holder.setStyle(TableStyle([("LEFTPADDING", (0, 0), (-1, -1), 0), ("RIGHTPADDING", (0, 0), (-1, -1), 0),
                                ("TOPPADDING", (0, 0), (-1, -1), 0), ("BOTTOMPADDING", (0, 0), (-1, -1), 0),
                                ("ALIGN", (0, 0), (-1, -1), "CENTER")]))
    parts = [Spacer(1, 4), holder]
    if legend:
        rows = [[Marker(i), Paragraph(t, S["legend"])] for i, t in enumerate(legend, 1)]
        lt = Table(rows, colWidths=[8 * mm, TEXT_W - 8 * mm])
        lt.setStyle(TableStyle([("VALIGN", (0, 0), (-1, -1), "TOP"), ("TOPPADDING", (0, 0), (-1, -1), 2),
                                ("BOTTOMPADDING", (0, 0), (-1, -1), 2), ("LEFTPADDING", (0, 0), (-1, -1), 0)]))
        parts += [lt, Spacer(1, 10)]
    return KeepTogether(parts)


# ---- Page furniture --------------------------------------------------------------
class Book(BaseDocTemplate):
    def __init__(self, path):
        super().__init__(str(path), pagesize=A4, title="Aerial Analytics Platform — User Guide",
                         author="Lambdasz", subject="User guide for the Aerial Analytics Platform desktop app")
        full = Frame(0, 0, PAGE_W, PAGE_H, 0, 0, 0, 0)
        odd = Frame(INNER, BOTTOM, TEXT_W, PAGE_H - TOP - BOTTOM, id="odd")
        self.addPageTemplates([
            PageTemplate("cover", [full], onPage=draw_cover),
            PageTemplate("plain", [Frame(INNER, BOTTOM, TEXT_W, PAGE_H - TOP - BOTTOM)], onPage=lambda c, d: None),
            PageTemplate("opener", [Frame(INNER, BOTTOM, TEXT_W, PAGE_H - TOP - BOTTOM)], onPageEnd=draw_opener_folio),
            PageTemplate("body", [odd], onPage=mirror_frame, onPageEnd=draw_running),
        ])
        self.chapter = ""

    def beforeDocument(self):
        self.chapter = ""

    def afterFlowable(self, f):
        if isinstance(f, Paragraph) and hasattr(f, "_toc_level"):
            text = f._toc_text
            key = f"k{id(f)}"
            self.canv.bookmarkPage(key)
            self.canv.addOutlineEntry(text, key, level=f._toc_level, closed=f._toc_level > 0)
            self.notify("TOCEntry", (f._toc_level, text, self.page, key))
            if f._toc_level == 0:
                self.chapter = f._chapter_title
        elif isinstance(f, Paragraph) and hasattr(f, "_toc_text"):
            key = f"k{id(f)}"
            self.canv.bookmarkPage(key)
            self.canv.addOutlineEntry(f._toc_text, key, level=1, closed=True)
            self.notify("TOCEntry", (1, f._toc_text, self.page, key))


def draw_cover(c, doc):
    c.setFillColor(PAPER); c.rect(0, 0, PAGE_W, PAGE_H, stroke=0, fill=1)
    # navy band at the top with the series line
    c.setFillColor(ACCENT); c.rect(0, PAGE_H - 62 * mm, PAGE_W, 62 * mm, stroke=0, fill=1)
    c.setFillColor(colors.HexColor("#c9d3df")); c.setFont("Sans-Semi", 9)
    c.drawString(INNER, PAGE_H - 18 * mm, "L A M B D A S Z")
    c.setFillColor(colors.white); c.setFont("Display", 34)
    c.drawString(INNER, PAGE_H - 38 * mm, "Aerial Analytics")
    c.drawString(INNER, PAGE_H - 51 * mm, "Platform")
    # framed photo
    lw = PAGE_W - INNER - OUTER
    img = Image.open(LOGO); lh = lw * img.size[1] / img.size[0]
    y = PAGE_H - 62 * mm - 14 * mm - lh
    c.drawImage(str(LOGO), INNER, y, lw, lh)
    c.setStrokeColor(HAIR); c.setLineWidth(0.6); c.rect(INNER, y, lw, lh, stroke=1, fill=0)
    # title block
    c.setFillColor(INK); c.setFont("Display-Italic", 26)
    c.drawString(INNER, y - 20 * mm, "User Guide")
    c.setFillColor(colors.HexColor("#444444")); c.setFont("Serif", 11)
    c.drawString(INNER, y - 29 * mm, "Processing and analysing RGB drone imagery")
    c.drawString(INNER, y - 35 * mm, "with a plugin-based desktop application")
    c.setStrokeColor(WARM); c.setLineWidth(1.6); c.line(INNER, y - 42 * mm, INNER + 28 * mm, y - 42 * mm)
    c.setFillColor(MUTED); c.setFont("Sans", 9)
    c.drawString(INNER, 20 * mm, "Edition 1.5  ·  December 2026")
    c.drawRightString(PAGE_W - OUTER, 20 * mm, "github.com/Lambdasz/Aerial-Analytics-Platform")


def mirror_frame(c, doc):
    """Mirror margins: the wider inner margin sits at the binding edge."""
    f = doc.pageTemplate.frames[0]
    f._x1 = INNER if doc.page % 2 else OUTER
    f._reset()


def draw_running(c, doc):
    page = doc.page
    left = INNER if page % 2 else OUTER
    right = left + TEXT_W
    c.saveState()
    c.setStrokeColor(HAIR); c.setLineWidth(0.4)
    c.line(left, PAGE_H - TOP + 8 * mm, right, PAGE_H - TOP + 8 * mm)
    c.setFont("Sans", 8); c.setFillColor(MUTED)
    if page % 2:  # odd (recto): chapter title at right, folio at right
        c.drawRightString(right, PAGE_H - TOP + 10 * mm, doc.chapter)
        c.drawRightString(right, BOTTOM - 12 * mm, str(page))
    else:         # even (verso): book title at left, folio at left
        c.drawString(left, PAGE_H - TOP + 10 * mm, "Aerial Analytics Platform  ·  User Guide")
        c.drawString(left, BOTTOM - 12 * mm, str(page))
    c.restoreState()


def draw_opener_folio(c, doc):
    c.saveState(); c.setFont("Sans", 8); c.setFillColor(MUTED)
    c.drawCentredString(PAGE_W / 2, BOTTOM - 12 * mm, str(doc.page)); c.restoreState()


class ChapterOpener(Flowable):
    """Large chapter number, title, and a rule; registers the TOC entry."""

    def __init__(self, label, title, kicker):
        super().__init__()
        self.label, self.title, self.kicker = label, title, kicker
        self.width, self.height = TEXT_W, 78 * mm

    def wrap(self, *_):
        return self.width, self.height

    def draw(self):
        c = self.canv
        c.setFillColor(WARM); c.setFont("Sans-Semi", 9.5)
        c.drawString(0, self.height - 26 * mm, self.kicker.upper())
        c.setFillColor(HAIR); c.setFont("Display", 72)
        c.drawRightString(self.width, self.height - 34 * mm, self.label)
        c.setFillColor(INK); c.setFont("Display", 28)
        y = self.height - 46 * mm
        words, line = self.title.split(), ""
        lines = []
        for w in words:
            if pdfmetrics.stringWidth((line + " " + w).strip(), "Display", 28) > self.width:
                lines.append(line); line = w
            else:
                line = (line + " " + w).strip()
        lines.append(line)
        for ln in lines:
            c.drawString(0, y, ln); y -= 11 * mm
        c.setStrokeColor(ACCENT); c.setLineWidth(1.2); c.line(0, y + 4 * mm, 30 * mm, y + 4 * mm)


def chapter(label, title, lead, kicker):
    STATE["ch"] = label if not str(label).isdigit() else int(label)
    STATE["sec"] = 0; STATE["fig"] = 0
    marker = Paragraph("", S["body"])  # invisible TOC/outline anchor
    marker._toc_level = 0
    marker._toc_text = f"{label}   {title}" if str(label).isdigit() else title
    marker._chapter_title = title
    return [NextPageTemplate("opener"), PageBreak(), marker, ChapterOpener(str(label), title, kicker),
            P(lead, "lead"), NextPageTemplate("body")]


# ---- Front matter -------------------------------------------------------------------
story = [NextPageTemplate("plain"), PageBreak()]
# half title
story += [Spacer(1, 70 * mm), Paragraph("Aerial Analytics Platform", ParagraphStyle("ht", fontName="Display", fontSize=24, leading=30, textColor=INK, alignment=TA_CENTER)),
          Spacer(1, 4), Paragraph("User Guide", ParagraphStyle("ht2", fontName="Display-Italic", fontSize=14, leading=20, textColor=MUTED, alignment=TA_CENTER)),
          PageBreak()]
# imprint
story += [Spacer(1, 150 * mm),
          P("<b>Aerial Analytics Platform — User Guide</b><br/>Edition 1.5, December 2026", "imprint"),
          Spacer(1, 6),
          P("This edition describes the desktop application as of version 2.12.11, which has an English interface with "
            "Indonesian as an alternative, and a light and a dark colour theme. Edition 1.5 retakes every screenshot at "
            "1536 × 960 in the new colour scheme, and section 2.6 explains the theme picker. Each module in the release "
            "has a chapter of its own.", "imprint"),
          Spacer(1, 6),
          P("Screenshots were taken from the running application using six photographs of Aukerman Park, Ohio, from the "
            "public OpenDroneMap <i>odm_data_aukerman</i> dataset (Sony DSC-WX220). Map data © OpenStreetMap contributors.", "imprint"),
          Spacer(1, 6),
          P("The software is released under the GNU General Public License v3.0 or later. Produced by the "
            "Lambdasz team.", "imprint"),
          PageBreak()]
# contents
toc = TableOfContents()
toc.levelStyles = [S["toc1"], S["toc2"]]
toc.dotsMinLevel = 1
story += [Paragraph("Contents", ParagraphStyle("ct", fontName="Display", fontSize=26, leading=32, textColor=INK, spaceAfter=18)), toc]


# ---- Chapter: Introduction ---------------------------------------------------------
story += chapter("1", "Introduction",
    "What the Aerial Analytics Platform does, how its modules fit together, and the conventions used in this guide.",
    "Before you begin")
story += [
    H2("What the platform does"),
    P("The Aerial Analytics Platform is a desktop application for processing and analysing RGB aerial imagery taken "
      "with ordinary drones. You collect photographs into <i>projects</i> and <i>flight sessions</i>, run "
      "<i>analysis plugins</i> on them, inspect the results on a map, measure named field <i>plots</i>, "
      "and finally export a report. All analysis is provided by plugins, so new methods can be added "
      "without changing the application itself."),
    H2("How this guide is organised"),
    P("The release contains seven modules, and from chapter 3 onwards this guide gives each module a chapter "
      "of its own. Modules 1, 2, 3, 9 and 11 are pages of the application; modules 4 and 5 are analysis plugins "
      "that you run from the Plugin System or the Map Explorer. Read chapters 3 to 5 first; the others can be read "
      "in any order."),
    table([["Module", "Name", "Where you use it", "Chapter"],
           ["1", "Aerial Image &amp; Project Manager", "Image &amp; Project Manager page", "3"],
           ["2", "Plugin System &amp; Extension Manager", "Plugin System page", "4"],
           ["3", "Aerial Image Map Explorer", "Map Explorer page", "5"],
           ["4", "RGB Vegetation Detection", "Plugin", "6"],
           ["5", "Vegetation Coverage Analytics", "Plugin", "7"],
           ["9", "Area &amp; Plot Analytics", "Map Explorer, Plots tab", "8"],
           ["11", "Aerial Analytics Dashboard &amp; Reporting", "Dashboard &amp; Reporting page", "9"]],
          [10, 42, 40, 12]),
    H2("A typical project"),
    P("Most work moves through the modules in the same order: import photographs (module 1), run plugins on them "
      "(modules 2, 4 and 5), look at the results on the map (module 3), measure plots (module 9), and export a "
      "report (module 11)."),
    H2("Conventions"),
    P("The application starts in English and can be switched to Indonesian (section 2.5). This guide shows the English "
      "interface, and every label you see on screen is printed in a bold sans-serif face, for example "
      + ui("New session") + ". If you use the Indonesian interface, the appendix gives the Indonesian form of the main labels."),
    *bullets([
        "Numbered steps are to be carried out in order.",
        "Numbered markers on a screenshot correspond to the numbered list beneath it.",
        "Notes give useful background; items marked <i>Important</i> or <i>Caution</i> prevent lost time or wrong results.",
        "Commands to be typed in a terminal are set in " + code_inline("monospace") + ".",
    ]),
]

# ---- Chapter: Getting started ---------------------------------------------------------
story += chapter("2", "Getting Started",
    "Install the application and its plugins, start it for the first time, and learn your way around the main window.",
    "Installation and orientation")
story += [
    H2("Requirements"),
    *bullets([
        "The system libraries required by Tauri 2 for your operating system (see the Tauri prerequisites guide).",
        "Rust with its package manager, cargo, and Node.js version 24 or later with npm.",
    ]),
    H2("Installing from source"),
    *steps(["Clone the repository and change into its folder:"]),
    code(["git clone https://github.com/Lambdasz/Aerial-Analytics-Platform.git", "cd Aerial-Analytics-Platform"]),
    *steps(start=2, items=["Install the locked dependencies. Use " + code_inline("npm ci") + ", not " + code_inline("npm install") + ":"]),
    code(["npm ci"]),
    *steps(start=3, items=["Build each analysis plugin and copy its program into the plugin's " + code_inline("bin")
           + " folder. For example, for Vegetation Detection:"]),
    code(["cargo build --release --manifest-path plugins/rgb-vegetation-detection/Cargo.toml",
          "mkdir -p plugins/rgb-vegetation-detection/bin",
          "cp plugins/rgb-vegetation-detection/target/release/main plugins/rgb-vegetation-detection/bin/main"]),
    P("Do the same for " + code_inline("vegetation_coverage_analytics") + ". "
      "The file name each plugin expects is given as " + code_inline("entrypoint") + " in its " + code_inline("plugin.yaml") + "."),
    *steps(start=4, items=["Start the application. On the first run cargo downloads and compiles the Rust packages, which can take several minutes:"]),
    code(["npm run tauri dev"]),
    P("To produce an installable application instead, run " + code_inline("npm run tauri build") + "."),
    note("tip", code_inline("npm run dev") + " starts only the web interface without the Rust back end. Pages open, but "
         "nothing can be loaded or saved; use " + code_inline("npm run tauri dev") + " for real work."),
    H2("Where your data is stored"),
    P("The application keeps everything in the operating system's application-data folder, never inside the "
      "repository. Imported photographs are <i>copied</i> into the application's library, so moving or deleting the "
      "originals afterwards does not affect a project."),
    table([["Data", "Default location", "Override variable"],
           ["Database", "&lt;app-data&gt;/aerial.db", "AAP_DB_PATH"],
           ["Imported photographs (copies)", "&lt;app-data&gt;/library/", "AAP_LIBRARY_ROOT"],
           ["Map files (orthomosaics, overlays)", "&lt;app-data&gt;/map_storage/", "AAP_STORAGE_DIR"],
           ["Plugin run outputs", "&lt;app-data&gt;/plugin_runs/", "—"]], [40, 40, 26]),
    P("On Linux, &lt;app-data&gt; is " + code_inline("~/.local/share/com.lambdasz.aerial-analytics-platform") + ". Plugin run "
      "folders that no saved result refers to are removed automatically after seven days.", "small"),
    H2F("The main window", figure("03_project_overview.png", "The main window with a project selected.",
           marks=[(225, 204), (1422, 72), (1222, 72), (1115, 72), (190, 620), (1398, 128)],
           legend=["<b>Sidebar.</b> One entry per page of the application, from " + ui("Image &amp; Project Manager") + " to " + ui("Dashboard &amp; Reporting") + ".",
                   "<b>Project picker.</b> Every page works on the project chosen here.",
                   "<b>Language picker.</b> Switches the interface between English and Indonesian.",
                   "<b>Theme picker.</b> Light, dark, or following the system setting.",
                   "<b>Background tasks.</b> Long jobs, such as blur scoring of new photographs and exports, report progress here.",
                   "<b>Page actions</b>, here " + ui("New session") + "."])),
    H2("Changing the interface language"),
    *steps(["Click the language picker in the top bar, next to the project picker. It shows the current language, " + ui("English") + ".",
            "Choose " + ui("Bahasa Indonesia") + ". The interface changes at once, without restarting, and keeps the page you were on.",
            "To return to English, choose " + ui("English") + " in the same picker."]),
    figure("lang_picker.png", "The language picker in the top bar.", width=0.62, crop=(1040, 0, 1520, 120)),
    P("The application remembers the choice the next time it starts. Dates and numbers follow the chosen language, "
      "for example 4 Dec 2026 and 1,234.5 in English, 4 Des 2026 and 1.234,5 in Indonesian, and the HTML report of "
      "chapter 9 is written in the chosen language."),
    note("note", "Some texts are not translated. Plugin names, parameter names and their descriptions come from each "
         "plugin's own " + code_inline("plugin.yaml") + " and stay in English. Names you enter yourself, such as projects, "
         "sessions, areas and plots, are shown as you typed them. Most error messages from the application are translated, "
         "but an unusual one may appear in English."),
    H2("Light and dark mode"),
    *steps(["Click the theme picker in the top bar, to the left of the language picker. It shows the current choice, " + ui("System") + ".",
            "Choose " + ui("Light") + " or " + ui("Dark") + ". The colours change at once. " + ui("System") + " follows the light or dark setting of your desktop and changes with it."]),
    figure("theme_picker.png", "The theme picker in the top bar.", width=0.62, crop=(1040, 0, 1520, 130)),
    figure("dark_mode.png", "The Flight Sessions page in dark mode.", width=0.85),
    P("The application remembers the choice the next time it starts. The screenshots in this guide use the light theme. "
      "Map layers, photographs and the colours of analysis results look the same in both themes."),
]

# ---- Module 1 ------------------------------------------------------------------------------
story += chapter("3", "Projects and Flight Sessions",
    "A project groups the flights over one site; each flight session holds the photographs taken during one flight.",
    "Module 1 · Aerial Image & Project Manager")
story += [
    H2("Creating or choosing a project"),
    *steps(["Click the project picker in the top-right corner. It shows the current project, or " + ui("Choose project") + " when none is selected.",
            "Choose a project from the list, or click " + ui("New project") + ".",
            "For a new project, enter a " + ui("Project name") + " and, optionally, a " + ui("Description")
            + ", then click " + ui("Create project") + "."]),
    figure("02_project_picker.png", "The project picker lists recent projects; the search field filters by name or ID.", width=0.88),
    P("Once a project is selected, the " + ui("Flight Sessions") + " page summarises it: the number of "
      "sessions and images, the date range covered by the photographs, the most recent activity and the creation date."),
    H2("Creating a flight session"),
    *steps(["Click " + ui("New session") + ".",
            "Enter a name in " + ui("Flight session name") + ", such as “Block A, morning flight”. If you leave the field "
            "empty, the session is named after the current date and time.",
            "Click " + ui("Create session") + "."]),
    figure("08_new_session.png", "The New session dialog.", width=0.72, crop=(488, 324, 1048, 636)),
    H2("Working with session cards"),
    P("Each session appears as a card in the " + ui("Session List") + ". Use the search field, the "
      + ui("Active") + " / " + ui("Archived") + " / " + ui("All") + " filter and the sort menu to find a session."),
    figure("04_session_cards.png", "Session cards show status, dates, the number of images and progress.",
           marks=[(440, 356), (610, 356), (560, 584), (540, 635), (350, 768), (690, 768)],
           legend=["Status: active or archived.",
                   "Menu with " + ui("Rename") + ", " + ui("Archive") + " and " + ui("Delete session") + ".",
                   "Number of photographs in the session.",
                   ui("Session stage") + ": " + ui("Session created") + ", " + ui("Images added") + " and " + ui("Finished &amp; archived") + ".",
                   ui("View details") + " opens the session.",
                   ui("Add images") + " opens the import dialog."]),
    H2("Adding photographs"),
    *steps(["Click " + ui("Add images") + " on a session card or on the session page.",
            "Drop files onto the area marked " + ui("Upload images / folder") + ", click it to select files, or choose "
            + ui("or choose a folder") + ". Folders are searched including their subfolders.",
            "Click " + ui("Add images") + " at the bottom of the dialog. The photographs are copied into the library and their metadata is read."]),
    figure("07_add_images.png", "The import dialog accepts JPEG and DNG files, or whole folders.", width=0.74, crop=(468, 249, 1068, 712)),
    P("Keep the following in mind when importing:"),
    *bullets([
        "JPEG (.jpg, .jpeg) and DNG files are supported. A DNG file is paired with the JPEG of the same name, and analysis uses the JPEG.",
        "Photographs already present in the project (identical content) are skipped and listed as duplicates.",
        "Damaged files are refused. A JPEG whose picture data is incomplete, for example after an interrupted copy, "
        "is rejected so that it cannot produce wrong measurements later.",
        "After import every photograph is scored for blur in the background; progress appears under " + ui("Background Tasks") + ".",
    ]),
    H2("Inspecting a session"),
    P("Opening a session shows its stage, general information and the list " + ui("Images &amp; telemetry")
      + ": image size, camera, capture time, GPS position and altitude for each photograph. "
      "Click " + ui("Archive session") + " to archive a finished session."),
    figure("05_session_detail.png", "A session with its photographs and their telemetry.", width=0.92),
    P("Click a file name to see all of its metadata. The green banner confirms that the required fields — size, "
      "format, time, GPS and camera — are present; maps and area measurements depend on them."),
    figure("06_metadata.png", "The metadata of a single photograph.", width=0.6, crop=(488, 50, 1048, 910)),
    note("warn", "Photographs without GPS coordinates can still be analysed by most plugins, but they cannot be placed on "
         "the map, and no area measurements (square metres, hectares) are produced for them."),
]

# ---- Module 2 ------------------------------------------------------------------------------
story += chapter("4", "The Plugin System",
    "Plugins carry out the actual analysis. This chapter shows how to check that they can run, change their defaults, and run one on a photograph.",
    "Module 2 · Plugin System & Extension Manager")
story += [
    H2F("The Plugin Manager", figure("10_plugin_manager.png", "The Plugin Manager with the analysis plugins healthy.",
           marks=[(605, 228), (305, 299), (1212, 104), (1024, 470), (1062, 470), (1420, 350)],
           legend=["Summary: plugins installed and enabled, runtime types, and how many are healthy.",
                   "Search, and filter by category or by status.",
                   ui("Install Plugin") + " adds a plugin from a .zip archive; " + ui("Reload Plugins") + " rescans the plugins folder.",
                   "Run the health check for this plugin.",
                   "Enable or disable the plugin.",
                   ui("Plugin Details") + ": version, runtime, category, tags and actions."])),
    KeepTogether([H2("Available plugins"), table([["Plugin", "Module", "Measures", "Chapter"],
           ["RGB Vegetation Detection", "4", "Vegetation mask and green statistics", "6"],
           ["Vegetation Coverage Analytics", "5", "Coverage percentage, area, coverage classes and grid", "7"],
           ["Template Analysis Plugin", "—", "Starting point for plugin authors; disabled by default", "—"]], [32, 10, 50, 10])]),
    H2("Checking that a plugin can run"),
    P("Click the pulse icon, or " + ui("Run Healthcheck") + " in the details panel. A plugin reports <i>healthy</i> only "
      "when its default configuration can actually run. If something is missing, the panel states what it is and how "
      "to provide it."),
    figure("11_plugin_healthy.png", "The details panel after a successful health check, with the actions for the selected plugin.", width=0.85),
    note("note", "Demonstration plugins return sample values rather than real measurements, and therefore start "
         "disabled. Switch one on only to try out the analysis pipeline."),
    H2("Running a plugin on a photograph"),
    *steps(["Click " + ui("Run Plugin") + ". The dialog lists the enabled plugins; tick the ones to run. They run in the "
            "order shown, and a plugin that needs another one's output, such as Coverage Analytics with the vegetation mask, runs after it.",
            "Choose the " + ui("Analysis Scope") + " — " + ui("Entire Project") + ", " + ui("Single Session") + " or "
            + ui("Single Image") + " — and then the project, the session and, for a single image, the photograph.",
            "Click " + ui("Run Analysis") + ". The runs continue in the background, with their progress under " + ui("Background Tasks") + "."]),
    figure("13_run_select_image.png", "Choosing the plugins, the scope and the image.", width=0.7, crop=(448, 48, 1088, 912)),
    P("When the runs finish, the task under " + ui("Background Tasks") + " reports how many analyses finished and how long "
      "they took. The results are published to the Map Explorer and saved for the dashboard."),
    figure("15_run_result.png", "A finished batch under Background Tasks.", width=0.36, crop=(0, 600, 260, 900)),
    P("To change the parameters of a single run, tick one plugin, choose " + ui("Single Image") + " and click "
      + ui("Configure Parameters &amp; Run...") + ". Adjust the parameters — each is explained beneath its field — and click "
      + ui("Execute Analysis") + ". A progress bar shows the current stage, and " + ui("Abort Job") + " stops it; afterwards the "
      "details panel reports the time taken, a " + ui("Metrics Summary") + " and the layers that were produced."),
    note("caution", "A value outside a parameter's permitted range, or of the wrong type, is refused before the plugin "
         "starts, and the message names every problem. Correct the value and run the plugin again."),
    H2("Default parameters and the plugin contract"),
    P(ui("Configure Defaults") + " opens the parameter form without running anything; the values you save there are used "
      "for every later run, and " + ui("Reset to Factory Defaults") + " restores the plugin's own values. "
      + ui("Inspect Contract &amp; Schemas") + " shows what the plugin declares about itself in its " + code_inline("plugin.yaml")
      + ": name, version, the inputs it accepts, its parameters and the outputs it produces."),
    figure("contract.png", "The contract viewer for a plugin.", width=0.8, crop=(364, 140, 1180, 830)),
]

# ---- Module 3 ------------------------------------------------------------------------------
story += chapter("5", "Exploring Results on the Map",
    "The Map Explorer places photographs and analysis results on an interactive map and lets you outline areas of interest.",
    "Module 3 · Aerial Image Map Explorer")
story += [
    H2F("The map and its layers", figure("16_map_layers.png", "The Map Explorer with published analysis layers over OpenStreetMap.",
           marks=[(450, 190), (587, 630), (530, 678), (1450, 752), (1450, 860), (750, 890), (1330, 916)],
           legend=["Tabs: " + ui("Layers") + ", " + ui("AOI") + ", " + ui("Analysis Results") + ", " + ui("Plots") + " and " + ui("Gallery") + ".",
                   "Show or hide a layer.",
                   "Layer opacity.",
                   "Zoom controls; the figure shows the current zoom level.",
                   "Tools: measurement, fit to project, re-centre and full screen.",
                   "Switch between street map and satellite imagery.",
                   ui("Legend") + " for the visible result layers."])),
    P("The " + ui("Layers") + " tab lists the flight photographs and every published result, and can be filtered by imagery, "
      "raster and vector layers. With many results published, switch off the layers you do not need, so that the one "
      "you are reading is not hidden underneath. The " + ui("Analysis Results") + " tab lists the saved results with a thumbnail: the target "
      "icon flies the map to a result, the pencil renames it or edits its fields, and the bin deletes it."),
    figure("17_map_results.png", "Saved analysis results, here from vegetation-detection and coverage runs.", width=0.85),
    H2("Drawing an area of interest"),
    *steps(["Open the " + ui("AOI") + " tab and click " + ui("Create Area Boundary (AOI)") + ".",
            "Enter an " + ui("Area name") + " and, optionally, an " + ui("Area type") + "; then click " + ui("Draw Polygon on Map") + ".",
            "Click the corners of the area on the map, and click the first corner again to close the shape.",
            "Check the area and perimeter shown under " + ui("Polygon ready to save") + ", then click " + ui("Save AOI") + ". " + ui("Redraw") + " starts the outline again."]),
    figure("20_aoi_ready.png", "A closed outline, ready to be saved, with its area and perimeter.", width=0.7, crop=(508, 245, 1028, 716)),
    figure("21_aoi_saved.png", "The saved areas of interest in the list, each with its area and perimeter, and on the map.", width=0.85),
    H2("Analysing an area of interest"),
    P("Click " + ui("Analyze") + " on a saved area. The menu suggests the photograph or orthomosaic that covers the area "
      "best, under " + ui("Target image source") + ", and lists the plugins that can be run. An "
      "orthomosaic is clipped to the area before analysis; a photograph is analysed whole and the plugin keeps only "
      "the results inside the area. Either way the results carry the area's name. Plugins whose last health check "
      "failed are marked " + ui("Needs check") + "."),
    figure("22_aoi_run_menu.png", "Running a plugin on an area of interest.", width=0.85),
    H2("Gallery and imported imagery"),
    P("The " + ui("Gallery") + " tab lists the project's photographs and orthomosaics, and " + ui("Focus on photo point")
      + " moves the map to a photograph. " + ui("Import") + " adds a georeferenced orthomosaic (GeoTIFF), or a JPEG or PNG "
      "image whose corner coordinates you enter yourself."),
    figure("24_gallery.png", "The project gallery.", width=0.85),
]

# ---- Module 4 ------------------------------------------------------------------------------
story += chapter("6", "Vegetation Detection",
    "Separates vegetation from everything else in a photograph, using an RGB vegetation index and a threshold.",
    "Module 4 · RGB Vegetation Detection")
story += [
    H2("What it does"),
    P("For every pixel the plugin computes a vegetation index from the red, green and blue values, and marks the pixel as "
      "vegetation when the index is above the threshold you choose. The result is a black-and-white "
      "<i>vegetation mask</i>, a coloured overlay, and statistics about the green colour of the vegetated pixels. Other "
      "modules build on this mask: Coverage Analytics (chapter 7) can read it."),
    CondPageBreak(75 * mm), H2("Parameters"),
    figure("14_run_parameters.png", "The two parameters of Vegetation Detection.", width=0.7, crop=(468, 255, 1068, 705)),
    table([["Parameter", "Default", "Meaning"],
           [ui("Vegetation Index Method"), "ExG", "<b>ExG</b> (Excess Green, 2G − R − B) suits most drone photographs. <b>ExR</b> "
            "(green minus 1.4 × red) separates plants from reddish soil. <b>VARI</b> is less sensitive to haze and lighting."],
           [ui("Detection Threshold"), "0.1", "Pixels whose index is above this value count as vegetation (0 to 1). "
            "Recommended starting points: ExG 0.10, ExR 0.00, VARI 0.03. Raise it if bare ground is marked as vegetation; "
            "lower it if pale or shaded plants are missed."]], [26, 12, 62]),
    CondPageBreak(75 * mm), H2("Reading the result"),
    figure("m4_result.png", "A photograph of the park and the vegetation mask produced with ExG and threshold 0.10.", width=0.95),
    table([["Output", "What it is"],
           [ui("Green Pixel Count"), "Number of pixels marked as vegetation."],
           [ui("Mean / Max Green Value") + ", " + ui("Green Value Std Dev"), "Statistics of the green channel over the vegetated pixels: how green, and how evenly green, the vegetation is."],
           [ui("Vegetation Index Method Used") + ", " + ui("Threshold Value Used"), "The settings of this run, kept with the result."],
           ["Vegetation Binary Mask (layer)", "White where vegetation was found, black elsewhere."],
           ["Detection Visualization Overlay (layer)", "The photograph with the detected vegetation highlighted."]], [38, 62]),
    note("tip", "Run the plugin once with the default settings, switch the mask layer on in the Map Explorer at about 60% "
         "opacity, and compare it with the photograph underneath. Adjust the threshold in small steps of 0.02."),
]

# ---- Module 5 ------------------------------------------------------------------------------
story += chapter("7", "Vegetation Coverage",
    "Turns a vegetation mask into numbers: the share of the area covered, the vegetated area in square metres, a coverage class, and a coverage grid.",
    "Module 5 · Vegetation Coverage Analytics")
story += [
    H2("What it does"),
    P("Coverage Analytics counts the vegetated pixels of a mask and expresses them as a percentage of the photograph or "
      "area. When the ground size of a pixel is known, it also gives the vegetated and evaluated areas in square metres. "
      "The coverage is then graded <i>low</i>, <i>medium</i> or <i>high</i>, the image is divided into a grid of zones "
      "with the coverage of each, and, if plots are supplied, each plot's coverage is reported and ranked."),
    CondPageBreak(75 * mm), H2("Where the mask comes from"),
    *bullets([ui("Vegetation Mask Source") + " " + ui("auto") + " (default): the plugin makes its own mask from the photograph, "
              "with the same index and threshold options as Vegetation Detection.",
              ui("file") + ": the plugin reads a mask made earlier by Vegetation Detection. Enter the full path of that "
              "mask (the file " + code_inline("…_vegetation_mask.png") + " in the run's folder) in " + ui("Vegetation Mask File") + "."]),
    figure("m5_params.png", "The first parameters of Coverage Analytics, opened with Configure Defaults.", width=0.7, crop=(466, 140, 1064, 830)),
    CondPageBreak(120 * mm), H2("Parameters"),
    table([["Parameter", "Default", "Meaning"],
           [ui("Vegetation Index Method") + ", " + ui("Detection Threshold"), "ExG, 0.1", "As in Vegetation Detection; used only when the mask source is auto."],
           [ui("Ground Sample Distance"), "0", "Metres per pixel. Leave 0 to work it out from the photograph's altitude and camera; "
            "without either, the square-metre outputs are left out."],
           [ui("Zonation Grid Size"), "4", "The image is divided into this many rows and columns (1 to 32)."],
           [ui("Low Coverage Limit"), "20", "Coverage at or below this percentage is <i>low</i>. Must not exceed the medium limit."],
           [ui("Medium Coverage Limit"), "50", "Coverage at or below this percentage (and above the low limit) is <i>medium</i>; anything higher is <i>high</i>."],
           [ui("Plots (JSON)"), "empty", "Optional plot outlines for per-plot coverage. Plots are easier to analyse from the Plots tab (chapter 8), which fills this in for you."]], [30, 12, 58]),
    CondPageBreak(120 * mm), H2("Reading the result"),
    table([["Output", "What it is"],
           [ui("Vegetation Coverage"), "Share of the evaluated pixels that are vegetation, in percent."],
           [ui("Vegetation Area") + ", " + ui("Evaluated Area"), "The same in square metres, when the pixel size is known."],
           [ui("Coverage Classification"), "Low, medium or high, according to the two limits."],
           [ui("Zonation Cells"), "Number of grid zones; the grid itself is the Coverage Zonation Grid layer, coloured by class."],
           [ui("Plots Analysed") + ", " + ui("Average Plot Coverage") + ", " + ui("Highest / Lowest Coverage Plot"), "Per-plot results, when plots were given."],
           ["Vegetation Mask Used (layer)", "The mask the numbers were computed from."]], [40, 60]),
    P("On the park photograph of figure 6.2, for example, the plugin reports a coverage of 81.9% and classifies it as high."),
]

# ---- Module 9 ------------------------------------------------------------------------------
story += chapter("8", "Measuring Plots",
    "Plots are named field boundaries that collect indicators from the plugins, so that areas can be compared side by side.",
    "Module 9 · Area & Plot Analytics")
story += [
    H2F("The Plots tab", figure("23_plots.png", "The Plots tab with three plots and the comparison panel.",
           marks=[(270, 269), (628, 269), (270, 308), (628, 308), (564, 356), (600, 680)],
           legend=[ui("From AOI") + " converts saved areas of interest into plots.",
                   ui("Import GeoJSON") + " loads plot boundaries from a file.",
                   ui("Analyse") + " runs plugins for the selected plots.",
                   ui("On map") + " shows the plots as a map layer.",
                   "Report, rename and delete a plot.",
                   ui("Comparison &amp; Ranking") + ": choose an indicator to see its mean, range and ranking."])),
    H2("Creating and analysing plots"),
    *steps(["Create plots with " + ui("From AOI") + " or " + ui("Import GeoJSON") + ". Each plot shows its area and perimeter.",
            "Select one or more plots and click " + ui("Analyse") + ". Choose the image source and the plugins; each plot is "
            "analysed as its own area, and plots outside the photograph are skipped.",
            "The plot cards then list their latest indicators, and the comparison panel ranks the plots."]),
    P("Both plugins of chapters 6 and 7 can be run for plots. Their indicators then appear side by side, so that, "
      "for example, the plot with the lowest vegetation coverage is easy to find."),
    note("tip", "Plot indicators are also used by the dashboard's " + ui("Plot comparison") + " chart and table."),
]

# ---- Chapter: Dashboard ---------------------------------------------------------------------
story += chapter("9", "Dashboard and Reports",
    "The dashboard summarises a project, and its results can be exported as CSV, GeoJSON, JSON or a printable HTML report.",
    "Module 11 · Dashboard & Reporting")
story += [
    H2F("The analytics summary", figure("28_dashboard.png", "The analytics summary.",
           marks=[(529, 166), (1021, 166), (1122, 313), (790, 380), (1460, 356)],
           legend=["Sessions, images (with the number that carry GPS) and plots (with their total area).",
                   ui("Plugin results") + ", divided into image results and plot runs.",
                   "Choose the plots and the indicator to compare.",
                   "Bar chart; the highest value is shown in green.",
                   "All indicators side by side for the selected plots."])),
    H2("Charts"),
    P("Below the summary are charts of the images per session (with and without GPS), the share of geotagged images, "
      "the runs per plugin and the average of each indicator."),
    figure("29_dashboard_charts.png", "Dashboard charts.", width=0.85),
    H2("The result explorer"),
    P("The " + ui("Plugin result explorer") + " lists every stored measurement for every image and plot, "
      "and can be searched, filtered by plugin, target and date, and sorted."),
    figure("31_result_explorer.png", "The result explorer.", width=0.85),
    CondPageBreak(110 * mm), H2("Exporting results"),
    *steps(["Click " + ui("Export") + " in the result explorer. The " + ui("Export preview") + " opens.",
            "Choose a format: " + ui("CSV") + " (all plugin results), " + ui("GeoJSON") + " (plots), " + ui("JSON")
            + " (dashboard summary) or " + ui("HTML") + " (printable report).",
            "Click " + ui("Save As...") + " to choose a location, or " + ui("Download") + " to save to your Downloads folder."]),
    figure("33_export_formats.png", "The export preview and the four formats.", width=0.8),
    note("note", "Each export runs as a background task and appears under " + ui("Background Tasks") + " until it has finished."),
    figure("34_report_preview.png", "The HTML report: summary, plot map, indicator tables and plugin usage, ready to print. It is written in the interface language.", width=0.8),
]

# ---- Chapter: Troubleshooting ----------------------------------------------------------------
story += chapter("10", "Troubleshooting",
    "Messages you may meet, what they mean, and what to do about them.", "Reference")
story += [table([["Message or symptom", "Meaning", "What to do"],
    ["A plugin reports <i>unhealthy</i>", "Its default configuration cannot run: a package, a model file or a build option is missing.", "Follow the instructions in the details panel, then run the health check again."],
    ["“Needs check” in the area menu", "The plugin's last health check failed.", "Check the plugin in the Plugin System."],
    ["A photograph is rejected as damaged", "Its picture data is incomplete, for example after an interrupted copy.", "Copy the original again from the drone's memory card and import it."],
    ["A photograph is skipped as a duplicate", "An identical file is already in the project.", "Nothing; the existing copy is used."],
    ["INVALID_PARAMETERS", "A value is out of range, of the wrong type, or not one of the options.", "Correct the value named in the message."],
    ["UNSUPPORTED_MIME_TYPE", "The plugin does not accept this kind of file.", "Use a JPEG, PNG or TIFF image."],
    ["A result does not appear on the map", "The photograph has no GPS coordinates.", "Use photographs with GPS, or enter corner coordinates when importing an orthomosaic."],
    ["Area measurements are missing", "The ground sample distance could not be determined.", "Enter it in the plugin's GSD parameter, where available."],
    ["A run fails with “must not exceed” or “must be below”", "Two related parameters are in the wrong order, for example a minimum above its maximum.", "Correct one of the two values; the help text under each field states the rule."],
    ["A demonstration plugin cannot be run", "Demonstration plugins start disabled.", "Switch it on in the Plugin Manager if you wish to try it."]],
    [30, 38, 38])]

# ---- Appendix ------------------------------------------------------------------------------------
story += chapter("A", "Indonesian Screen Labels",
    "This guide shows the English interface. If you switch the application to Indonesian (section 2.5), the main labels used in this guide appear as follows. Plugin forms and plugin names stay in English.",
    "Appendix")
story += [table([["English label", "Indonesian label", "Where it appears"],
      ["Image &amp; Project Manager, Plugin System, Map Explorer", "Manajer Gambar &amp; Proyek, Sistem Plugin, Penjelajah Peta", "Sidebar"],
      ["Dashboard &amp; Reporting", "Dasbor &amp; Laporan", "Sidebar"],
      ["Language, English", "Bahasa, Bahasa Indonesia", "Top bar"],
      ["Choose project, New project", "Pilih proyek, Proyek baru", "Top bar"],
      ["Background Tasks", "Tugas Latar Belakang", "Sidebar"],
      ["Flight Sessions, New session", "Sesi Penerbangan, Sesi baru", "Image &amp; Project Manager"],
      ["Session List", "Daftar Sesi", "Image &amp; Project Manager"],
      ["Active, Archived, All", "Aktif, Diarsipkan, Semua", "Filters"],
      ["Rename, Archive, Delete session", "Ganti nama, Arsipkan, Hapus sesi", "Session menu"],
      ["View details, Add images", "Lihat detail, Tambah citra", "Session card"],
      ["Session stage", "Tahap sesi", "Session card"],
      ["Analysis Results, Legend", "Hasil Analisis, Legenda", "Map Explorer"],
      ["Create Area Boundary (AOI), Save AOI", "Buat Batas Area (AOI), Simpan AOI", "Map Explorer"],
      ["Draw Polygon on Map, Analyze", "Gambar Poligon di Peta, Analisis", "Map Explorer"],
      ["Needs check", "Perlu Cek", "Area analysis menu"],
      ["Analytics summary, Plugin results", "Ringkasan analitik, Hasil plugin", "Dashboard"],
      ["Plot comparison", "Perbandingan plot", "Dashboard"],
      ["Plugin result explorer", "Penjelajah hasil plugin", "Dashboard"],
      ["Save As..., Download", "Simpan Sebagai..., Unduh", "Export preview"],
      ["Cancel, Close, Save", "Batal, Tutup, Simpan", "Dialogs"],
      ["Refresh, Try again", "Muat ulang, Coba lagi", "Pages"]], [36, 38, 26])]

doc = Book(OUT)
doc.multiBuild(story)
print("wrote", OUT)
