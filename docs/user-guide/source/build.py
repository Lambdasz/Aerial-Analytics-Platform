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
MARK_FONT = ImageFont.truetype(L + "Lato-Bold.ttf", 21)


def annotate(name, marks, crop=None):
    img = Image.open(SHOTS / name).convert("RGB")
    if crop:
        img = img.crop(crop)
        marks = [(x - crop[0], y - crop[1]) for x, y in marks]
    d = ImageDraw.Draw(img)
    for i, (x, y) in enumerate(marks, 1):
        r = 15
        d.ellipse((x - r - 2.5, y - r - 2.5, x + r + 2.5, y + r + 2.5), fill="white")
        d.ellipse((x - r, y - r, x + r, y + r), fill=ACCENT_HEX)
        tw = d.textlength(str(i), font=MARK_FONT)
        d.text((x - tw / 2, y - 13), str(i), fill="white", font=MARK_FONT)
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
    c.drawString(INNER, 20 * mm, "Edition 1.4  ·  December 2026")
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
          P("<b>Aerial Analytics Platform — User Guide</b><br/>Edition 1.4, December 2026", "imprint"),
          Spacer(1, 6),
          P("This edition describes the desktop application as of commit ad31d04, which gives the application an English "
            "interface with Indonesian as an alternative. Edition 1.4 shows the English interface throughout: every "
            "screenshot and screen label has been updated, and section 2.5 explains how to switch to Indonesian. As in "
            "edition 1.3, each of the eleven modules has a chapter of its own.", "imprint"),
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
    "What the Aerial Analytics Platform does, how its eleven modules fit together, and the conventions used in this guide.",
    "Before you begin")
story += [
    H2("What the platform does"),
    P("The Aerial Analytics Platform is a desktop application for processing and analysing RGB aerial imagery taken "
      "with ordinary drones. You collect photographs into <i>projects</i> and <i>flight sessions</i>, run "
      "<i>analysis plugins</i> on them, inspect the results on a map, measure named field <i>plots</i>, compare two "
      "flight dates, and finally export a report. All analysis is provided by plugins, so new methods can be added "
      "without changing the application itself."),
    H2("How this guide is organised"),
    P("The platform is built from eleven modules, and from chapter 3 onwards this guide gives each module a chapter "
      "of its own. Modules 1, 2, 3, 9, 10 and 11 are pages of the application; modules 4 to 8 are analysis plugins "
      "that you run from the Plugin System or the Map Explorer. Read chapters 3 to 5 first; the others can be read "
      "in any order."),
    table([["Module", "Name", "Where you use it", "Chapter"],
           ["1", "Aerial Image &amp; Project Manager", "Image &amp; Project Manager page", "3"],
           ["2", "Plugin System &amp; Extension Manager", "Plugin System page", "4"],
           ["3", "Aerial Image Map Explorer", "Map Explorer page", "5"],
           ["4", "RGB Vegetation Detection", "Plugin", "6"],
           ["5", "Vegetation Coverage Analytics", "Plugin", "7"],
           ["6", "RGB Vegetation Condition Analysis", "Plugin", "8"],
           ["7", "Tree Detection &amp; Counting", "Plugin (needs Python packages)", "9"],
           ["8", "RGB Land-Cover Classification", "Plugin (needs a model file)", "10"],
           ["9", "Area &amp; Plot Analytics", "Map Explorer, Plots tab", "11"],
           ["10", "Simple Temporal Change Analysis", "Temporal Change page", "12"],
           ["11", "Aerial Analytics Dashboard &amp; Reporting", "Dashboard &amp; Reporting page", "13"]],
          [10, 42, 40, 12]),
    H2("A typical project"),
    P("Most work moves through the modules in the same order: import photographs (module 1), run plugins on them "
      "(modules 2 and 4 to 8), look at the results on the map (module 3), measure plots (module 9), compare two "
      "flights (module 10), and export a report (module 11)."),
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
        "For Tree Detection (module 7): Python 3.12 and about 2 GB of disk space for its packages. See chapter 9.",
        "For Land-Cover Classification (module 8): the trained model file. See chapter 10.",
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
    P("Do the same for " + code_inline("vegetation_coverage_analytics") + ", " + code_inline("vegetation_condition_analysis")
      + " and " + code_inline("tree_detection") + ". The land-cover plugin is built differently; see chapter 10. "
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
           marks=[(215, 205), (1063, 70), (780, 32), (215, 622), (930, 175)],
           legend=["<b>Sidebar.</b> One entry per page of the application, from " + ui("Image &amp; Project Manager") + " to " + ui("Dashboard &amp; Reporting") + ".",
                   "<b>Project picker.</b> Every page works on the project chosen here.",
                   "<b>Language picker.</b> Switches the interface between English and Indonesian.",
                   "<b>Background tasks.</b> Long jobs, such as blur scoring of new photographs and exports, report progress here.",
                   "<b>Page actions</b>, here " + ui("New session") + "."])),
    H2("Changing the interface language"),
    *steps(["Click the language picker in the top bar, next to the project picker. It shows the current language, " + ui("English") + ".",
            "Choose " + ui("Bahasa Indonesia") + ". The interface changes at once, without restarting, and keeps the page you were on.",
            "To return to English, choose " + ui("English") + " in the same picker."]),
    figure("lang_picker.png", "The language picker in the top bar.", width=0.62, crop=(700, 0, 1180, 120)),
    P("The application remembers the choice the next time it starts. Dates and numbers follow the chosen language, "
      "for example 4 Dec 2026 and 1,234.5 in English, 4 Des 2026 and 1.234,5 in Indonesian, and the HTML report of "
      "chapter 13 is written in the chosen language."),
    note("note", "Some texts are not translated. Plugin names, parameter names and their descriptions come from each "
         "plugin's own " + code_inline("plugin.yaml") + " and stay in English. Names you enter yourself, such as projects, "
         "sessions, areas and plots, are shown as you typed them. Most error messages from the application are translated, "
         "but an unusual one may appear in English."),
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
    figure("08_new_session.png", "The New session dialog.", width=0.72, crop=(330, 254, 870, 546)),
    H2("Working with session cards"),
    P("Each session appears as a card in the " + ui("Session List") + ". Use the search field, the "
      + ui("Active") + " / " + ui("Archived") + " / " + ui("All") + " filter and the sort menu to find a session."),
    figure("04_session_cards.png", "Session cards show status, dates, the number of images and progress.",
           marks=[(432, 288), (638, 287), (530, 514), (480, 567), (352, 672), (708, 672)],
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
    figure("07_add_images.png", "The import dialog accepts JPEG and DNG files, or whole folders.", width=0.74, crop=(320, 189, 880, 612)),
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
    figure("06_metadata.png", "The metadata of a single photograph.", width=0.6, crop=(340, 46, 860, 754)),
    note("warn", "Photographs without GPS coordinates can still be analysed by most plugins, but they cannot be placed on "
         "the map, no area measurements (square metres, hectares) are produced for them, and Tree Detection refuses them."),
]

# ---- Module 2 ------------------------------------------------------------------------------
story += chapter("4", "The Plugin System",
    "Plugins carry out the actual analysis. This chapter shows how to check that they can run, change their defaults, and run one on a photograph.",
    "Module 2 · Plugin System & Extension Manager")
story += [
    H2F("The Plugin Manager", figure("10_plugin_manager.png", "The Plugin Manager with all five analysis plugins healthy.",
           marks=[(430, 270), (532, 352), (1002, 152), (787, 598), (829, 598), (1013, 500)],
           legend=["Summary: plugins installed and enabled, runtime types, and how many are healthy.",
                   "Search, and filter by category or by status.",
                   ui("Install Plugin") + " adds a plugin from a .zip archive; " + ui("Reload Plugins") + " rescans the plugins folder.",
                   "Run the health check for this plugin.",
                   "Enable or disable the plugin.",
                   ui("Plugin Details") + ": version, runtime, category, tags and actions."])),
    KeepTogether([H2("Available plugins"), table([["Plugin", "Module", "Measures", "Chapter"],
           ["RGB Vegetation Detection", "4", "Vegetation mask and green statistics", "6"],
           ["Vegetation Coverage Analytics", "5", "Coverage percentage, area, coverage classes and grid", "7"],
           ["RGB Vegetation Condition Analysis", "6", "Vigour and stress classes, yellowing and browning", "8"],
           ["Tree Detection &amp; Counting", "7", "Individual trees, tree count and density", "9"],
           ["RGB Land-Cover Classification", "8", "Vegetation, bare soil, water, built-up and other", "10"],
           ["Tree Canopy Density (Demo)", "—", "Fixed sample values; disabled by default", "—"],
           ["Template Analysis Plugin", "—", "Starting point for plugin authors; disabled by default", "—"]], [32, 10, 50, 10])]),
    H2("Checking that a plugin can run"),
    P("Click the pulse icon, or " + ui("Run Healthcheck") + " in the details panel. A plugin reports <i>healthy</i> only "
      "when its default configuration can actually run. If something is missing — the Python packages of Tree Detection, "
      "or the model file of Land-Cover Classification — the panel states what it is and how to provide it."),
    figure("11_plugin_healthy.png", "The details panel after a successful health check, with the actions for the selected plugin.", width=0.85),
    note("note", "Demonstration plugins return sample values rather than real measurements, and therefore start "
         "disabled. Switch one on only to try out the analysis pipeline."),
    H2("Running a plugin on a photograph"),
    *steps(["Select a plugin and click " + ui("Run Plugin") + ".",
            "Choose the project, the session and one image, then click " + ui("Run") + ".",
            "Adjust the parameters — each is explained beneath its field — and click " + ui("Execute Analysis") + ". "
            + ui("Save as Default") + " keeps your values for next time."]),
    figure("13_run_select_image.png", "Choosing the project, session and image.", width=0.7, crop=(320, 210, 880, 590)),
    P("While the plugin runs, a progress bar shows its current stage; " + ui("Abort Job") + " stops it. When the run "
      "finishes, the details panel reports success, the time taken, a " + ui("Metrics Summary")
      + " and the layers that were produced. The results are also published to the Map Explorer and saved for the dashboard."),
    figure("15_run_result.png", "A completed run.", width=0.36, crop=(895, 60, 1135, 720)),
    note("caution", "A value outside a parameter's permitted range, or of the wrong type, is refused before the plugin "
         "starts, and the message names every problem. Correct the value and run the plugin again."),
    H2("Default parameters and the plugin contract"),
    P(ui("Configure Defaults") + " opens the parameter form without running anything; the values you save there are used "
      "for every later run, and " + ui("Reset to Factory Defaults") + " restores the plugin's own values. "
      + ui("Inspect Contract &amp; Schemas") + " shows what the plugin declares about itself in its " + code_inline("plugin.yaml")
      + ": name, version, the inputs it accepts, its parameters and the outputs it produces."),
    figure("contract.png", "The contract viewer for a plugin.", width=0.8, crop=(210, 74, 990, 726)),
]

# ---- Module 3 ------------------------------------------------------------------------------
story += chapter("5", "Exploring Results on the Map",
    "The Map Explorer places photographs and analysis results on an interactive map and lets you outline areas of interest.",
    "Module 3 · Aerial Image Map Explorer")
story += [
    H2F("The map and its layers", figure("16_map_layers.png", "The Map Explorer with published analysis layers over OpenStreetMap.",
           marks=[(450, 192), (535, 326), (365, 372), (1110, 592), (1110, 700), (748, 727), (990, 757)],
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
    figure("17_map_results.png", "Saved analysis results, here from land-cover, temporal-change and vegetation-detection runs.", width=0.85),
    H2("Drawing an area of interest"),
    *steps(["Open the " + ui("AOI") + " tab and click " + ui("Create Area Boundary (AOI)") + ".",
            "Enter an " + ui("Area name") + " and, optionally, an " + ui("Area type") + "; then click " + ui("Draw Polygon on Map") + ".",
            "Click the corners of the area on the map, and click the first corner again to close the shape.",
            "Check the area and perimeter shown under " + ui("Polygon ready to save") + ", then click " + ui("Save AOI") + ". " + ui("Redraw") + " starts the outline again."]),
    figure("20_aoi_ready.png", "A closed outline, ready to be saved, with its area and perimeter.", width=0.7, crop=(360, 185, 840, 616)),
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
      "modules build on this mask: Coverage Analytics (chapter 7) can read it, and Temporal Change (chapter 12) uses "
      "it to find where vegetation was gained or lost."),
    CondPageBreak(75 * mm), H2("Parameters"),
    figure("14_run_parameters.png", "The two parameters of Vegetation Detection.", width=0.7, crop=(320, 240, 880, 560)),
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
    figure("m5_params.png", "The first parameters of Coverage Analytics, opened with Configure Defaults.", width=0.7, crop=(320, 74, 880, 726)),
    CondPageBreak(120 * mm), H2("Parameters"),
    table([["Parameter", "Default", "Meaning"],
           [ui("Vegetation Index Method") + ", " + ui("Detection Threshold"), "ExG, 0.1", "As in Vegetation Detection; used only when the mask source is auto."],
           [ui("Ground Sample Distance"), "0", "Metres per pixel. Leave 0 to work it out from the photograph's altitude and camera; "
            "without either, the square-metre outputs are left out."],
           [ui("Zonation Grid Size"), "4", "The image is divided into this many rows and columns (1 to 32)."],
           [ui("Low Coverage Limit"), "20", "Coverage at or below this percentage is <i>low</i>. Must not exceed the medium limit."],
           [ui("Medium Coverage Limit"), "50", "Coverage at or below this percentage (and above the low limit) is <i>medium</i>; anything higher is <i>high</i>."],
           [ui("Plots (JSON)"), "empty", "Optional plot outlines for per-plot coverage. Plots are easier to analyse from the Plots tab (chapter 11), which fills this in for you."]], [30, 12, 58]),
    CondPageBreak(120 * mm), H2("Reading the result"),
    table([["Output", "What it is"],
           [ui("Vegetation Coverage"), "Share of the evaluated pixels that are vegetation, in percent."],
           [ui("Vegetation Area") + ", " + ui("Evaluated Area"), "The same in square metres, when the pixel size is known."],
           [ui("Coverage Classification"), "Low, medium or high, according to the two limits."],
           [ui("Zonation Cells"), "Number of grid zones; the grid itself is the Coverage Zonation Grid layer, coloured by class."],
           [ui("Plots Analysed") + ", " + ui("Average Plot Coverage") + ", " + ui("Highest / Lowest Coverage Plot"), "Per-plot results, when plots were given."],
           ["Vegetation Mask Used (layer)", "The mask the numbers were computed from."]], [40, 60]),
    P("On the park photograph of figure 6.2, for example, the plugin reports a coverage of 96.4% and classifies it as high."),
]

# ---- Module 6 ------------------------------------------------------------------------------
story += chapter("8", "Vegetation Condition",
    "Grades the visible condition of the canopy from its colour: vigorous, moderately stressed or severely stressed, and where it is yellowing or browning.",
    "Module 6 · RGB Vegetation Condition Analysis")
story += [
    H2("What it does"),
    P("The plugin first isolates the canopy — the vegetated pixels — and then looks at their colour. The VARI index "
      "measures how intensely green each pixel is and sorts the canopy into three condition classes. Separately, pixels "
      "whose hue lies in the yellow range are counted as <i>yellowing</i> (chlorosis), and pixels that are distinctly "
      "red-brown as <i>browning</i> (necrosis or dry foliage). The results are given for the whole image, for a grid of "
      "zones, and for plots."),
    CondPageBreak(75 * mm), H2("Parameters"),
    P("The parameters fall into four groups. The defaults suit typical summer drone photographs; change them only "
      "after comparing the masks with the photograph."),
    table([["Group", "Parameters", "Meaning"],
           ["Canopy", ui("Canopy Mask Source") + " (auto, module4, file), " + ui("ExG Canopy Threshold") + ", "
            + ui("Minimum / Maximum Brightness"), "How the canopy is found. Pixels darker than the minimum are treated as "
            "shadow and brighter than the maximum as glare; the minimum must be below the maximum."],
           ["Condition", ui("Vigorous VARI Threshold") + " (0.25), " + ui("Moderate VARI Threshold") + " (0.05)",
            "Canopy at or above the vigorous value is <i>vigorous</i>; between the two, <i>moderate stress</i>; below the moderate "
            "value, <i>severe stress</i>. The moderate value must not exceed the vigorous value."],
           ["Yellowing", ui("Yellowing Hue Min / Max") + " (50°–75°), " + ui("Yellowing Saturation Min") + " (0.2)",
            "The hue window and minimum colour strength for a pixel to count as yellowing. The minimum hue must not exceed the maximum."],
           ["Browning", ui("Browning RBVI Threshold") + " (0.15), " + ui("Browning R/G Ratio") + " (0.9)",
            "How much redder than blue, and than green, a pixel must be to count as browning."],
           ["Zones and plots", ui("Condition Grid Size") + " (4), " + ui("Plots (JSON)"), "As in Coverage Analytics."]], [16, 38, 46]),
    figure("m6_params2.png", "The yellowing and browning parameters. The help text under each field states its ordering rule.", width=0.7, crop=(320, 112, 880, 726)),
    note("caution", "If two related values are in the wrong order — for example a minimum brightness above the maximum, "
         "or a yellowing hue minimum above its maximum — the run stops with a message that names both parameters. "
         "Correct one of the two values and run again."),
    CondPageBreak(75 * mm), H2("Reading the result"),
    figure("m6_result.png", "Condition classes (green vigorous, ochre moderate stress, red severe stress), yellowing and browning masks for the park photograph.", width=0.95),
    table([["Output", "What it is"],
           [ui("Canopy Coverage"), "Share of the image identified as canopy."],
           [ui("Vigorous / Moderate Stress / Severe Stress Canopy"), "Share of the canopy in each condition class, in percent."],
           [ui("Dominant Condition"), "The class with the largest share."],
           [ui("Yellowing (Chlorosis)") + ", " + ui("Browning (Necrosis)"), "Share of the canopy that is yellowing or browning."],
           [ui("Mean VARI") + ", " + ui("Mean Red / Green / Blue") + ", " + ui("Mean Hue") + ", " + ui("Mean Saturation"), "Colour statistics of the canopy."],
           [ui("Healthiest Plot") + ", " + ui("Most Stressed Plot"), "When plots were given."],
           ["Layers", "Condition Class Map, Yellowing Mask, Browning Mask, Condition Zonation Grid and, with plots, Per-Plot Condition."]], [40, 60]),
    P("For the photograph in figure 8.2 the plugin reports 9.3% vigorous, 84.4% moderately stressed and 6.3% severely "
      "stressed canopy, with 21.2% yellowing and 13.7% browning. Most of the yellowing and browning lies on the mown "
      "meadow and the dry path, not in the tree crowns, which is why the masks should always be read together with the photograph."),
]

# ---- Module 7 ------------------------------------------------------------------------------
story += chapter("9", "Tree Detection and Counting",
    "Finds individual tree crowns with the DeepForest detector, counts them, and places each tree on the map.",
    "Module 7 · Tree Detection & Counting")
story += [
    H2("What it does"),
    P("The plugin passes the photograph to DeepForest, a neural network trained to recognise tree crowns from above. "
      "Each detected crown has a box and a confidence score. Detections below the confidence threshold are dropped, "
      "overlapping boxes are merged, and each remaining tree is converted to a map coordinate. The plugin then reports "
      "the tree count and the tree density, and draws the boxes over the photograph."),
    CondPageBreak(75 * mm), H2("Preparing the plugin"),
    P("The plugin program is written in Rust, but DeepForest itself runs in Python. The Python packages are installed "
      "once, into a folder named " + code_inline(".venv") + " inside the plugin, which the plugin finds automatically."),
    *steps(["Build the plugin as described in chapter 2 (" + code_inline("tree_detection") + ", program " + code_inline("bin/main") + ")."]),
    *steps(start=2, items=["Create the Python environment. Python 3.12 is recommended; very new Python versions may not yet have the packages DeepForest needs."]),
    code(["cd plugins/tree_detection", "python3.12 -m venv .venv"]),
    *steps(start=3, items=["On a computer without an NVIDIA graphics card, install the smaller CPU-only edition of PyTorch first. Then install the plugin's packages:"]),
    code([".venv/bin/pip install torch torchvision --index-url https://download.pytorch.org/whl/cpu",
          ".venv/bin/pip install -r requirements.txt"]),
    P("On Windows, use " + code_inline(".venv\\Scripts\\pip") + " instead of " + code_inline(".venv/bin/pip") + "."),
    *steps(start=4, items=["In the Plugin System, run the health check for " + ui("Tree Detection &amp; Counting") + ". It reports "
           + ui("HEALTHY") + " once Python, numpy, torch and deepforest are all found."]),
    note("note", "The first real run downloads the released DeepForest model from the Hugging Face model "
         "hub, so the computer must be online once. Later runs use the stored copy."),
    CondPageBreak(75 * mm), H2("Parameters"),
    figure("m7_params.png", "The Tree Detection parameters, opened from an area of interest.", width=0.7, crop=(320, 72, 880, 742)),
    table([["Parameter", "Default", "Meaning"],
           [ui("Confidence Threshold"), "0.2", "Detections with a lower confidence are discarded. Raise it to keep only clear crowns; lower it to find more, at the cost of false detections."],
           [ui("Density Unit"), "per_ha", "Trees per hectare or per square metre."],
           [ui("Detection Model"), "deepforest", "Leave on " + ui("deepforest") + ". " + ui("stub") + " returns no trees and only tests the pipeline."],
           [ui("Model Checkpoint"), "empty", "Path to your own fine-tuned DeepForest model (.pt). Leave empty to use the released model."],
           [ui("Duplicate Overlap (IoU)"), "0.35", "Boxes that overlap more than this are treated as the same tree."],
           [ui("Ground Sampling Distance (cm/px)"), "2", "Used only when the photograph's metadata does not give the pixel size. The photograph is rescaled to the 10 cm per pixel resolution the model was trained on."]], [30, 12, 58]),
    note("warn", "Tree Detection needs the photograph's GPS position. Photographs without GPS are refused with the "
         "message that the metadata must contain gps with valid lat and lon."),
    CondPageBreak(75 * mm), H2("Running time"),
    P("DeepForest examines the photograph tile by tile, at several scales and also mirrored, so that crowns of different "
      "sizes are found. This takes time. A supported NVIDIA graphics card speeds it up greatly; on the "
      "processor alone it is slow. On the computer used for this guide, without a graphics card, an "
      "800 × 800 pixel section took 11 minutes, so a full 18-megapixel drone photograph would take several hours."),
    P("The application stops any plugin that runs longer than its time limit, which for Tree Detection is 5 minutes. "
      "On a computer without a graphics card a run therefore ends with " + ui("Execution timed out after 300 seconds") + "."),
    figure("m7_timeout.png", "A run stopped by the time limit.", width=0.7, crop=(320, 72, 880, 250)),
    P("To give the plugin more time, open " + code_inline("plugins/tree_detection/plugin.yaml") + " in a text editor, change "
      "the value under " + code_inline("execution") + ", then click " + ui("Reload Plugins") + " in the Plugin System:"),
    code(["execution:", "  timeout_seconds: 3600     # one hour instead of five minutes"]),
    note("tip", "Running the plugin on an area of interest does not make it faster when the source is a photograph: the "
         "whole photograph is analysed and trees outside the area are only removed afterwards (" + ui("Trees Outside AOI") + "). "
         "To shorten runs on a computer without a graphics card, analyse a smaller copy of the photograph, or use a computer with a graphics card."),
    CondPageBreak(75 * mm), H2("Reading the result"),
    figure("m7_overlay.png", "The detection overlay produced by the plugin: one box per tree, with its confidence. The header gives the count and the average confidence.", width=0.95),
    table([["Output", "What it is"],
           [ui("Tree Count"), "Number of trees kept after filtering."],
           [ui("Average Confidence"), "Mean confidence of the kept detections."],
           [ui("Removed (Low Confidence)"), "Detections dropped by the confidence threshold."],
           [ui("Trees Outside AOI"), "Detections dropped because they lay outside the area of interest."],
           [ui("Analysis Area") + ", " + ui("Tree Density"), "The area analysed and the trees per hectare (or per square metre)."],
           ["Detection Visualization Overlay (layer)", "The photograph with the boxes, as in the figure above."],
           ["Detected Trees (layer)", "One map marker per tree, which can be inspected in the Map Explorer."]], [36, 64]),
    P("In figure 9.3 the plugin found 65 trees. The boxes sit on individual crowns and the open meadow is left empty, but "
      "where crowns merge into a continuous canopy, as at the bottom left, some trees are missed. Treat the count as an "
      "estimate and check it against the overlay."),
]

# ---- Module 8 ------------------------------------------------------------------------------
story += chapter("10", "Land-Cover Classification",
    "Labels every pixel of a photograph as vegetation, bare soil, water, built-up or other, using a trained DeepLabV3+ model.",
    "Module 8 · RGB Land-Cover Classification")
story += [
    H2("What it does"),
    P("The plugin divides the photograph into tiles of 512 pixels, passes each tile through a DeepLabV3+ segmentation "
      "model, and blends the tiles back together into one classified map. Every pixel receives one of five classes — "
      + ui("vegetation") + ", " + ui("bare_soil") + ", " + ui("water") + ", " + ui("built_up") + " and " + ui("other")
      + " — or stays <i>unclassified</i> when the model is not confident enough. The plugin reports the share and area of "
      "each class, and can compare the composition of several plots."),
    CondPageBreak(75 * mm), H2("Preparing the plugin"),
    P("Unlike the other plugins, this one needs a trained model file, and its program must be built with the model "
      "runtime switched on."),
    *steps(["Place the model file " + code_inline("deeplabv3plus_resnet101.onnx") + " in " + code_inline("plugins/rgb-landcover-classification/models/")
            + ". The repository already contains the matching description file " + code_inline("deeplabv3plus_resnet101.onnx.json") + "."]),
    *steps(start=2, items=["Build the plugin with the " + code_inline("onnx") + " feature and copy the program into " + code_inline("bin") + ":"]),
    code(["cargo build --release --features onnx \\", "    --manifest-path plugins/rgb-landcover-classification/Cargo.toml",
          "mkdir -p plugins/rgb-landcover-classification/bin",
          "cp plugins/rgb-landcover-classification/target/release/rgb-landcover-classification \\",
          "   plugins/rgb-landcover-classification/bin/"]),
    *steps(start=3, items=["Run the health check. It reports " + ui("HEALTHY") + " once the model file is found and the model runtime is available."]),
    note("note", "The build downloads the ONNX Runtime library. On Linux this step needs the OpenSSL development files "
         "(package " + code_inline("libssl-dev") + " on Debian and Ubuntu). If they are installed somewhere else, for example "
         "with Homebrew, point the build at them with " + code_inline("OPENSSL_DIR") + ", e.g. "
         + code_inline("OPENSSL_DIR=/home/linuxbrew/.linuxbrew/opt/openssl@3") + "."),
    CondPageBreak(75 * mm), H2("Parameters"),
    figure("m8_params.png", "The first Land-Cover parameters.", width=0.7, crop=(320, 72, 880, 790)),
    table([["Parameter", "Default", "Meaning"],
           [ui("DeepLabV3+ Backbone") + ", " + ui("Model Weights"), "resnet101, models/…onnx", "Which model to use. Leave as they are unless you have trained another model."],
           [ui("Minimum Confidence"), "0.5", "Pixels where the model is less sure than this are left unclassified."],
           [ui("GSD (m/px)"), "0", "Pixel size in metres. 0 works it out from the photograph's altitude; it is needed for the areas in square metres."],
           [ui("Custom Classes (JSON)"), "empty", "Optional names and colours for the five classes, for projects that use other categories."],
           [ui("Comparison Plots (GeoJSON)"), "empty", "Optional plot outlines for a per-plot comparison."],
           [ui("Inference Tile Size") + ", " + ui("Tile Overlap"), "512, 64", "Tile size and overlap. The defaults match the model."],
           [ui("Auto-Grid Rows / Columns"), "0", "Divide the image into a grid of sub-areas when no plots are given."],
           [ui("Per-Pixel Spectral Refinement"), "on", "Corrects the model's output with colour indices, for example to suppress water wrongly detected in shadows."],
           [ui("Image WGS84 Bounds Override"), "empty", "Corner coordinates for an image without GPS, so that the result can be placed on the map."]], [30, 18, 52]),
    CondPageBreak(75 * mm), H2("Running and reading the result"),
    P("Run the plugin from the Plugin System or from an area of interest as usual. On a computer without a graphics card "
      "a full drone photograph takes about a minute; the progress bar shows the current stage."),
    figure("m8_result.png", "Part of the Metrics Summary of a land-cover run.", width=0.36, crop=(910, 196, 1120, 760)),
    table([["Output", "What it is"],
           [ui("Vegetation %") + ", " + ui("Bare Soil %") + ", " + ui("Water %") + ", " + ui("Built-up %") + ", " + ui("Other %"), "Share of the photograph in each class."],
           ["… " + ui("Area"), "The same in square metres, when the pixel size is known."],
           [ui("Unclassified"), "Share of pixels below the minimum confidence."],
           [ui("Pixels Analyzed") + ", " + ui("Ground Sampling Distance"), "Size of the analysis and the pixel size used."],
           ["Land-Cover Mask (layer)", "The classified map, coloured by class: green vegetation, brown bare soil, blue water, dark grey built-up, light grey other, black unclassified."],
           ["Class Boundaries (layer)", "Outlines of the class areas, which can be switched on separately."],
           ["Per-Class and Plot tables", "Detailed statistics, saved with the run and shown on the dashboard."]], [36, 64]),
    figure("m8_mask.png", "The park photograph and its land-cover mask.", width=0.95),
    note("caution", "Check the mask against the photograph before using the numbers. With the model supplied for this "
         "edition, the park photograph — almost entirely grass and trees — came out as 7% vegetation, 16% bare soil, "
         "53% other and 24% unclassified. The model was trained on imagery at a coarser scale than these low-altitude "
         "photographs, so at full resolution it does not recognise the vegetation. Results will improve with a model "
         "trained on photographs like your own, or with images closer to the training scale."),
]

# ---- Module 9 ------------------------------------------------------------------------------
story += chapter("11", "Measuring Plots",
    "Plots are named field boundaries that collect indicators from the plugins, so that areas can be compared side by side.",
    "Module 9 · Area & Plot Analytics")
story += [
    H2F("The Plots tab", figure("23_plots.png", "The Plots tab with three plots and the comparison panel.",
           marks=[(268, 270), (632, 270), (268, 308), (632, 308), (620, 352), (563, 492), (610, 716)],
           legend=[ui("From AOI") + " converts saved areas of interest into plots.",
                   ui("Import GeoJSON") + " loads plot boundaries from a file.",
                   ui("Analyse") + " runs plugins for the selected plots.",
                   ui("On map") + " shows the plots as a map layer.",
                   "Saved areas of interest that are not yet plots; " + ui("Add all") + " converts them in one step.",
                   "Report, rename and delete a plot.",
                   ui("Comparison &amp; Ranking") + ": choose an indicator to see its mean, range and ranking."])),
    H2("Creating and analysing plots"),
    *steps(["Create plots with " + ui("From AOI") + " or " + ui("Import GeoJSON") + ". Each plot shows its area and perimeter.",
            "Select one or more plots and click " + ui("Analyse") + ". Choose the image source and the plugins; each plot is "
            "analysed as its own area, and plots outside the photograph are skipped.",
            "The plot cards then list their latest indicators, and the comparison panel ranks the plots."]),
    P("Every plugin of chapters 6 to 10 can be run for plots. Coverage, condition, tree count and land-cover indicators "
      "then appear side by side, so that, for example, the plot with the most yellowing or the highest tree density is easy to find."),
    note("tip", "Plot indicators are also used by the dashboard's " + ui("Plot comparison") + " chart and table."),
]

# ---- Chapter: Temporal --------------------------------------------------------------------
C = (290, 64, 1172, 800)  # main content area of a 1200x800 screenshot
story += chapter("12", "Comparing Flight Dates",
    "Measure how vegetation changed between two flight sessions of the same project, find where it changed, and keep a record of each comparison.",
    "Module 10 · Simple Temporal Change Analysis")
story += [
    H2("Comparing two sessions"),
    *steps(["Open " + ui("Temporal Change") + ". Under " + ui("Active Project") + ", choose the project.",
            "In " + ui("Before &amp; After Comparison") + ", choose the " + ui("Baseline Session (Before)") + " and the "
            + ui("Target Session (After)") + ".",
            "Choose a " + ui("Significance Threshold") + ", from " + ui("5 pp (Sensitive)") + " to " + ui("25 pp (Major only)")
            + "; " + ui("15 pp (Standard)") + " is the default. A change smaller than the threshold is reported as below it.",
            "Click " + ui("Analyze Change") + "."]),
    figure("25_temporal.png", "The Temporal Change page with a comparison of two sessions.", width=0.85, crop=(292, 88, 1168, 712)),
    P("The page compares the first two sessions as soon as it opens, so a result is usually already shown. The badges at "
      "the top right of the panel give the distance between the two photographs being compared and the number of days "
      "between them. If the photographs are far apart, a " + ui("Spatial Footprint Mismatch") + " warning appears: check "
      "that both sessions cover the same area before trusting the numbers."),
    note("note", "Each session is represented by its latest photograph. When both sessions were flown on the same day, the "
      "span is 0 days and the result shows the difference between two places rather than a change over time."),
    CondPageBreak(75 * mm), H2("Reading the result"),
    P("Four cards summarise the comparison:"),
    *bullets([ui("Vegetation Coverage") + ": the change in percentage points (pp), with the cover before and after. "
              "The source line states whether the cover came from a stored plugin result or from the built-in "
              + ui("ExG Canopy Index") + ".",
              ui("Change Magnitude") + ": the size of the change, graded " + ui("Low") + ", " + ui("Medium") + " or " + ui("High") + ".",
              ui("Land Cover Changes") + ": class transitions, available once Land-Cover Classification (chapter 10) has been run on both photographs.",
              ui("Tree Count Changes") + ": the change in tree count, available once Tree Detection (chapter 9) has been run on both "
              "photographs. Until then the card says which result is missing and links to the Plugin System."]),
    P(ui("Before &amp; After Visual Inspection") + " shows the two photographs. With " + ui("Split Slider") + ", drag the "
      "divider to reveal one over the other; " + ui("Side by Side") + " shows them next to each other."),
    figure("26_temporal_result.png", "Before &amp; After Visual Inspection with the split slider.", width=0.8, crop=(318, 298, 1144, 738)),
    H2("Plots and zones"),
    P(ui("Change Analysis &amp; Zone Breakdown") + " lists the change for the whole footprint and for every plot that has "
      "indicators in both sessions, with the direction, the severity and whether it passes the significance threshold. "
      "Plots measured in only one of the sessions are named in a note beneath the table."),
    figure("26b_temporal_zones.png", "The zone breakdown.", width=0.85, crop=(292, 430, 1168, 744)),
    H2("Finding the affected areas"),
    *steps(["Under " + ui("Affected Areas &amp; Spatial Layer") + ", choose the " + ui("Minimum Polygon Area") + ", from "
            + ui("5 m² (Fine detail)") + " to " + ui("50 m² (Large zones)") + ". Smaller patches are ignored.",
            "Click " + ui("Detect Affected Areas") + ". The two vegetation masks are compared and the areas of gain and loss are outlined."]),
    figure("26c_temporal_areas.png", "Areas of vegetation loss (red) and gain (green) over the satellite basemap.", width=0.8, crop=(292, 64, 1168, 706)),
    P("The cards give the total gain and loss area and the share of the footprint that changed. The result is also "
      "published as a map layer; " + ui("Open in Map Explorer") + " shows it there. The buttons above the map switch "
      "between the before and after photograph, the basemap alone, and satellite or street maps."),
    H2("History and export"),
    P("Every comparison is saved in " + ui("Analysis Results &amp; History") + ", which the Dashboard also reads. "
      + ui("Export Current Report") + ", or the export icon on a row, saves a comparison as a JSON file. "
      + ui("Open Dashboard &amp; Reporting") + " opens the dashboard."),
    figure("26d_temporal_history.png", "The comparison history.", width=0.85, crop=(292, 297, 1168, 698)),
    note("note", "The comparison run automatically when the page opens is saved as well, so the same pair of sessions can appear "
      "more than once in the history."),
    H2("Observation periods"),
    P("Choose a session under " + ui("Session Inspector") + " at the top of the page. " + ui("Observation Periods")
      + " groups its photographs by capture date, with the time, position and size of each. " + ui("Intra-Session Date Span")
      + " compares the dates within that session; a session flown on a single day shows " + ui("Single-date flight session")
      + " instead. When the project has three or more sessions, " + ui("Multi-Date Trajectory") + " shows the change from each session to the next."),
    figure("27_temporal_periods.png", "Observation periods of a single-date session.", width=0.85, crop=(292, 418, 1168, 744)),
]

# ---- Chapter: Dashboard ---------------------------------------------------------------------
story += chapter("13", "Dashboard and Reports",
    "The dashboard summarises a project, and its results can be exported as CSV, GeoJSON, JSON or a printable HTML report.",
    "Module 11 · Dashboard & Reporting")
story += [
    H2F("The analytics summary", figure("28_dashboard.png", "The analytics summary.",
           marks=[(430, 255), (960, 222), (1143, 222), (1005, 288), (655, 378), (1135, 384)],
           legend=["Sessions, images (with the number that carry GPS) and plots (with their total area).",
                   ui("Plugin results") + ", divided into image results and plot runs.",
                   ui("Latest comparison") + ".",
                   "Choose the plots and the indicator to compare.",
                   "Bar chart; the highest value is shown in green.",
                   "All indicators side by side for the selected plots."])),
    H2("Charts"),
    P("Below the summary are charts of the images per session (with and without GPS), the share of geotagged images, "
      "the runs per plugin, the average of each indicator, and the history of temporal comparisons."),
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
story += chapter("14", "Troubleshooting",
    "Messages you may meet, what they mean, and what to do about them.", "Reference")
story += [table([["Message or symptom", "Meaning", "What to do"],
    ["A plugin reports <i>unhealthy</i>", "Its default configuration cannot run: a package, a model file or a build option is missing.", "Follow the instructions in the details panel, then run the health check again."],
    ["Tree Detection is <i>unhealthy</i>", "The Python packages are not installed in the plugin's .venv folder.", "Install them as described in section 9.2."],
    ["Land-Cover Classification is <i>unhealthy</i>", "The model file is missing, or the plugin was built without the onnx feature.", "Place the model and rebuild as described in section 10.2."],
    ["“Execution timed out after 300 seconds”", "The plugin ran longer than its time limit; usual for Tree Detection without a graphics card.", "Raise timeout_seconds in the plugin's plugin.yaml and reload the plugins (section 9.4)."],
    ["Tree Detection: “metadata must contain gps”", "The photograph has no GPS position.", "Use photographs with GPS."],
    ["Building Land-Cover fails at openssl-sys", "The OpenSSL development files are missing.", "Install libssl-dev, or set OPENSSL_DIR (section 10.2)."],
    ["Land-cover percentages look wrong", "The model was trained on imagery unlike yours.", "Check the mask against the photograph; use a model trained on similar photographs."],
    ["“Needs check” in the area menu", "The plugin's last health check failed.", "Check the plugin in the Plugin System."],
    ["A photograph is rejected as damaged", "Its picture data is incomplete, for example after an interrupted copy.", "Copy the original again from the drone's memory card and import it."],
    ["A photograph is skipped as a duplicate", "An identical file is already in the project.", "Nothing; the existing copy is used."],
    ["INVALID_PARAMETERS", "A value is out of range, of the wrong type, or not one of the options.", "Correct the value named in the message."],
    ["UNSUPPORTED_MIME_TYPE", "The plugin does not accept this kind of file.", "Use a JPEG, PNG or TIFF image."],
    ["A result does not appear on the map", "The photograph has no GPS coordinates.", "Use photographs with GPS, or enter corner coordinates when importing an orthomosaic."],
    ["Area measurements are missing", "The ground sample distance could not be determined.", "Enter it in the plugin's GSD parameter, where available."],
    ["A run fails with “must not exceed” or “must be below”", "Two related parameters are in the wrong order, for example a minimum above its maximum.", "Correct one of the two values; the help text under each field states the rule."],
    ["“Single-date flight session”", "The session contains photographs from one date only.", "Compare two sessions, or add photographs from another date."],
    ["“Spatial Footprint Mismatch”", "The two photographs being compared are far apart.", "Choose sessions that cover the same area."],
    ["A demonstration plugin cannot be run", "Demonstration plugins start disabled.", "Switch it on in the Plugin Manager if you wish to try it."]],
    [30, 38, 38])]

# ---- Appendix ------------------------------------------------------------------------------------
story += chapter("A", "Indonesian Screen Labels",
    "This guide shows the English interface. If you switch the application to Indonesian (section 2.5), the main labels used in this guide appear as follows. Plugin forms and plugin names stay in English.",
    "Appendix")
story += [table([["English label", "Indonesian label", "Where it appears"],
      ["Image &amp; Project Manager, Plugin System, Map Explorer", "Manajer Gambar &amp; Proyek, Sistem Plugin, Penjelajah Peta", "Sidebar"],
      ["Temporal Change, Dashboard &amp; Reporting", "Perubahan Temporal, Dasbor &amp; Laporan", "Sidebar"],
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
      ["Plot comparison, Latest comparison", "Perbandingan plot, Perbandingan terakhir", "Dashboard"],
      ["Plugin result explorer", "Penjelajah hasil plugin", "Dashboard"],
      ["Save As..., Download", "Simpan Sebagai..., Unduh", "Export preview"],
      ["Cancel, Close, Save", "Batal, Tutup, Simpan", "Dialogs"],
      ["Refresh, Try again", "Muat ulang, Coba lagi", "Pages"]], [36, 38, 26])]

doc = Book(OUT)
doc.multiBuild(story)
print("wrote", OUT)
