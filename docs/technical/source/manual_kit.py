"""manual_kit: the "classic printed manual" house style as a small ReportLab library.

Extracted from the Aerial Analytics Platform User Guide (edition 1.3). A build script
imports this module, calls setup(...), appends flowables to a story list and calls build().

    import manual_kit as mk
    mk.setup(title="Acme Desktop", subtitle="User Guide", shots="shots", cover_image="cover.png",
             out="out/Acme-User-Guide.pdf", edition="1.0", date="January 2027", ...)
    story = mk.cover_and_front_matter(imprint=["<b>Acme — User Guide</b><br/>Edition 1.0", "..."])
    story += mk.chapter("1", "Introduction", "Lead sentence.", "Before you begin")
    story += [mk.H2("What it does"), mk.P("Body text with " + mk.ui("Save") + ".")]
    mk.build(story)

Requires: reportlab, pillow; fonts Noto Serif (+ Display), Lato, DejaVu Sans Mono.
"""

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
from reportlab.platypus import (  # noqa: F401  (re-exported for build scripts)
    BaseDocTemplate, CondPageBreak, Flowable, Frame, Image as RLImage, KeepTogether,
    NextPageTemplate, PageBreak, PageTemplate, Paragraph, Spacer, Table, TableStyle,
)
from reportlab.platypus.tableofcontents import TableOfContents

# ---- Fonts --------------------------------------------------------------------------
FONT_DIRS = {
    "noto": "/usr/share/fonts/truetype/noto/",
    "lato": "/usr/share/fonts/truetype/lato/",
    "dejavu": "/usr/share/fonts/truetype/dejavu/",
}
FONTS = {
    "Serif": ("noto", "NotoSerif-Regular.ttf"), "Serif-Bold": ("noto", "NotoSerif-Bold.ttf"),
    "Serif-Italic": ("noto", "NotoSerif-Italic.ttf"), "Serif-BoldItalic": ("noto", "NotoSerif-BoldItalic.ttf"),
    "Display": ("noto", "NotoSerifDisplay-Regular.ttf"), "Display-Italic": ("noto", "NotoSerifDisplay-Italic.ttf"),
    "Display-Bold": ("noto", "NotoSerifDisplay-Bold.ttf"),
    "Sans": ("lato", "Lato-Regular.ttf"), "Sans-Bold": ("lato", "Lato-Bold.ttf"), "Sans-Semi": ("lato", "Lato-Semibold.ttf"),
    "Sans-Italic": ("lato", "Lato-Italic.ttf"), "Sans-Light": ("lato", "Lato-Light.ttf"), "Sans-Black": ("lato", "Lato-Black.ttf"),
    "Mono": ("dejavu", "DejaVuSansMono.ttf"),
}


def _register_fonts():
    missing = [str(Path(FONT_DIRS[d]) / f) for d, f in FONTS.values() if not (Path(FONT_DIRS[d]) / f).exists()]
    if missing:
        raise SystemExit("manual_kit: missing fonts (Debian/Ubuntu: apt install fonts-noto-core fonts-noto-extra "
                         "fonts-lato fonts-dejavu-core, or set manual_kit.FONT_DIRS):\n  " + "\n  ".join(missing))
    for name, (d, f) in FONTS.items():
        pdfmetrics.registerFont(TTFont(name, str(Path(FONT_DIRS[d]) / f)))
    addMapping("Serif", 0, 0, "Serif"); addMapping("Serif", 1, 0, "Serif-Bold")
    addMapping("Serif", 0, 1, "Serif-Italic"); addMapping("Serif", 1, 1, "Serif-BoldItalic")
    addMapping("Sans", 0, 0, "Sans"); addMapping("Sans", 1, 0, "Sans-Bold")
    addMapping("Sans", 0, 1, "Sans-Italic"); addMapping("Sans", 1, 1, "Sans-Bold")


# ---- Palette and page geometry ------------------------------------------------------
ACCENT_HEX, WARM_HEX = "#1d3a5f", "#9a4a24"      # deep navy; muted rust for numbers
ACCENT, WARM = colors.HexColor(ACCENT_HEX), colors.HexColor(WARM_HEX)
INK = colors.HexColor("#1c1c1c")
MUTED = colors.HexColor("#6b6b6b")
HAIR = colors.HexColor("#c9c4b8")                 # hairlines, figure frames
TINT = colors.HexColor("#f3f0e8")                 # warm paper tint behind notes
CODE_BG = colors.HexColor("#f1efea")
PAPER = colors.HexColor("#fbfaf6")                # cover background

PAGE_W, PAGE_H = A4
INNER, OUTER, TOP, BOTTOM = 26 * mm, 22 * mm, 26 * mm, 24 * mm   # mirror margins, binding edge wider
TEXT_W = PAGE_W - INNER - OUTER
COL_W = TEXT_W - 12  # the frame keeps 6 pt padding each side: tables, figures and openers fit inside it

S = {
    "body": ParagraphStyle("body", fontName="Serif", fontSize=10, leading=15, textColor=INK, alignment=TA_JUSTIFY, spaceAfter=7, allowWidows=0),
    # ragged-right body for lists of identifiers, where justification opens wide gaps
    "left": ParagraphStyle("left", fontName="Serif", fontSize=10, leading=15, textColor=INK, alignment=TA_LEFT, spaceAfter=7, allowWidows=0),
    "lead": ParagraphStyle("lead", fontName="Serif-Italic", fontSize=11.5, leading=17, textColor=colors.HexColor("#3a3a3a"), spaceAfter=10),
    "h2": ParagraphStyle("h2", fontName="Sans-Bold", fontSize=13.5, leading=18, textColor=ACCENT, spaceBefore=16, spaceAfter=6, keepWithNext=1),
    "h3": ParagraphStyle("h3", fontName="Sans-Bold", fontSize=10.5, leading=14, textColor=INK, spaceBefore=10, spaceAfter=4, keepWithNext=1),
    "cap": ParagraphStyle("cap", fontName="Sans", fontSize=8.4, leading=11.5, textColor=MUTED, alignment=TA_LEFT, spaceBefore=5, spaceAfter=12),
    "step": ParagraphStyle("step", fontName="Serif", fontSize=10, leading=15, textColor=INK, leftIndent=20, bulletIndent=2, spaceAfter=4, allowWidows=0, bulletFontName="Sans-Bold", bulletColor=WARM),
    "bullet": ParagraphStyle("bullet", fontName="Serif", fontSize=10, leading=15, textColor=INK, leftIndent=14, bulletIndent=3, spaceAfter=3, allowWidows=0, bulletColor=WARM),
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

CFG = {}
STATE = {"ch": 0, "sec": 0, "fig": 0}


def setup(*, title, out, subtitle="User Guide", shots=".", cover_image=None, series="",
          tagline=(), edition="1.0", date="", url="", author="", subject=""):
    """title: product name (cover splits it over two lines at the last space if long).
    series: small letter-spaced line on the cover band, e.g. "TEAM  ·  PBL 2026".
    tagline: up to three short lines under the cover subtitle."""
    _register_fonts()
    out = Path(out)
    CFG.update(title=title, subtitle=subtitle, shots=Path(shots), cover_image=cover_image, series=series,
               tagline=list(tagline), edition=edition, date=date, url=url, author=author,
               subject=subject or f"{subtitle} for {title}", out=out, work=out.parent / "_book_work")
    CFG["work"].mkdir(parents=True, exist_ok=True)


# ---- Inline helpers ---------------------------------------------------------------
def ui(t):
    """An on-screen label, set as in printed manuals: bold sans. Escape & as &amp;."""
    return f'<font name="Sans-Bold" color="#1c1c1c">{t}</font>'


def code_inline(t):
    return f'<font name="Mono" size="8.8">{t}</font>'


# ---- Block helpers ----------------------------------------------------------------
def P(t, s="body"):
    return Paragraph(t, S[s])


def H2(t):
    """Numbered section heading (3.2) in navy with the number in rust; goes into the TOC."""
    STATE["sec"] += 1
    num = f"{STATE['ch']}.{STATE['sec']}" if isinstance(STATE["ch"], int) and STATE["ch"] > 0 else None
    label = f'<font color="{WARM_HEX}">{num}</font>&nbsp;&nbsp;{t}' if num else t
    p = Paragraph(label, S["h2"])
    p._toc_text = f"{num}  {t}" if num else t
    return p


def H3(t):
    return Paragraph(t, S["h3"])


def H2F(title, fig):
    """A section heading glued to the figure that opens the section."""
    return KeepTogether([H2(title), fig])


def steps(items, start=1):
    """Numbered steps (rust numerals). Continue a list interrupted by code with start=N."""
    return [Paragraph(t, S["step"], bulletText=f"{i}.") for i, t in enumerate(items, start)]


def bullets(items):
    return [Paragraph(t, S["bullet"], bulletText="–") for t in items]


def code(lines):
    t = Table([[Paragraph((l.replace("&", "&amp;").replace("<", "&lt;").replace(" ", "&nbsp;") or "&nbsp;"), S["code"])] for l in lines],
              colWidths=[TEXT_W - 20])
    t.setStyle(TableStyle([
        ("BACKGROUND", (0, 0), (-1, -1), CODE_BG),
        ("LINEBEFORE", (0, 0), (0, -1), 1.2, HAIR),
        ("LEFTPADDING", (0, 0), (-1, -1), 10),
        ("TOPPADDING", (0, 0), (-1, -1), 1), ("BOTTOMPADDING", (0, 0), (-1, -1), 1),
        ("TOPPADDING", (0, 0), (-1, 0), 6), ("BOTTOMPADDING", (0, -1), (-1, -1), 6),
    ]))
    return KeepTogether([Spacer(1, 1), t, Spacer(1, 7)])


NOTE_LABELS = {"note": "NOTE", "tip": "TIP", "warn": "IMPORTANT", "caution": "CAUTION"}


def note(kind, text):
    """kind: note | tip | warn (IMPORTANT) | caution. Tinted box with a navy rule on top."""
    t = Table([[Paragraph(NOTE_LABELS[kind], S["notelabel"])], [Paragraph(text, S["note"])]], colWidths=[TEXT_W - 16])
    t.setStyle(TableStyle([
        ("BACKGROUND", (0, 0), (-1, -1), TINT),
        ("LINEABOVE", (0, 0), (-1, 0), 0.8, ACCENT),
        ("LEFTPADDING", (0, 0), (-1, -1), 12), ("RIGHTPADDING", (0, 0), (-1, -1), 12),
        ("TOPPADDING", (0, 0), (-1, 0), 8), ("BOTTOMPADDING", (0, 0), (-1, 0), 1),
        ("TOPPADDING", (0, 1), (-1, 1), 2), ("BOTTOMPADDING", (0, 1), (-1, 1), 9),
    ]))
    return KeepTogether([Spacer(1, 3), t, Spacer(1, 10)])


def table(rows, widths):
    """Book table: first row is the header; widths are relative. Rules only, no vertical lines."""
    data = [[Paragraph(str(c), S["cellh"] if r == 0 else S["cell"]) for c in row] for r, row in enumerate(rows)]
    total = sum(widths)
    t = Table(data, colWidths=[COL_W * w / total for w in widths], repeatRows=1)
    t.setStyle(TableStyle([
        ("LINEABOVE", (0, 0), (-1, 0), 1.0, ACCENT),
        ("LINEBELOW", (0, 0), (-1, 0), 0.6, ACCENT),
        ("LINEBELOW", (0, 1), (-1, -2), 0.3, HAIR),
        ("LINEBELOW", (0, -1), (-1, -1), 1.0, ACCENT),
        ("VALIGN", (0, 0), (-1, -1), "TOP"),
        ("LEFTPADDING", (0, 0), (-1, -1), 4), ("RIGHTPADDING", (0, 0), (-1, -1), 6),
        ("TOPPADDING", (0, 0), (-1, -1), 5), ("BOTTOMPADDING", (0, 0), (-1, -1), 5),
    ]))
    if len(rows) < 12:
        return KeepTogether([t, Spacer(1, 10)])
    t.spaceAfter = 10  # a long table may split across pages, so it cannot carry a Spacer
    return t


class Marker(Flowable):
    """A small numbered navy disc matching the markers drawn on screenshots."""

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
def annotate(name, marks, crop=None):
    """Draws numbered navy discs (white ring) at pixel positions of the source screenshot."""
    font = ImageFont.truetype(str(Path(FONT_DIRS["lato"]) / "Lato-Bold.ttf"), 21)
    img = Image.open(CFG["shots"] / name).convert("RGB")
    if crop:
        img = img.crop(crop)
        marks = [(x - crop[0], y - crop[1]) for x, y in marks]
    d = ImageDraw.Draw(img)
    for i, (x, y) in enumerate(marks, 1):
        r = 15
        d.ellipse((x - r - 2.5, y - r - 2.5, x + r + 2.5, y + r + 2.5), fill="white")
        d.ellipse((x - r, y - r, x + r, y + r), fill=ACCENT_HEX)
        tw = d.textlength(str(i), font=font)
        d.text((x - tw / 2, y - 13), str(i), fill="white", font=font)
    out = CFG["work"] / f"ann_{Path(name).stem}_{abs(hash((tuple(marks), crop))) % 10**6}.png"
    img.save(out)
    return out


def figure(name, caption, marks=None, legend=None, width=1.0, crop=None):
    """Framed screenshot + "Figure 3.2" caption + optional numbered legend.

    marks: [(x, y), ...] in source-pixel coordinates (before crop); legend: one entry per mark.
    width: fraction of the text width. crop: (left, top, right, bottom) in source pixels."""
    path = annotate(name, marks or [], crop) if (marks or crop) else CFG["shots"] / name
    w, h = Image.open(path).size
    fw = COL_W * width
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
    cap = Paragraph(f'<font name="Sans-Bold" color="{ACCENT_HEX}">Figure {num}</font>&nbsp;&nbsp;{caption}', S["cap"])
    holder = Table([[frame], [cap]], colWidths=[fw + 2])
    holder.setStyle(TableStyle([("LEFTPADDING", (0, 0), (-1, -1), 0), ("RIGHTPADDING", (0, 0), (-1, -1), 0),
                                ("TOPPADDING", (0, 0), (-1, -1), 0), ("BOTTOMPADDING", (0, 0), (-1, -1), 0),
                                ("ALIGN", (0, 0), (-1, -1), "CENTER")]))
    parts = [Spacer(1, 4), holder]
    if legend:
        rows = [[Marker(i), Paragraph(t, S["legend"])] for i, t in enumerate(legend, 1)]
        lt = Table(rows, colWidths=[8 * mm, COL_W - 8 * mm])
        lt.setStyle(TableStyle([("VALIGN", (0, 0), (-1, -1), "TOP"), ("TOPPADDING", (0, 0), (-1, -1), 2),
                                ("BOTTOMPADDING", (0, 0), (-1, -1), 2), ("LEFTPADDING", (0, 0), (-1, -1), 0)]))
        parts += [lt, Spacer(1, 10)]
    else:
        parts.append(Spacer(1, 8))  # the caption's spaceAfter is lost inside the holder table
    return KeepTogether(parts)


# ---- Page furniture --------------------------------------------------------------
class Book(BaseDocTemplate):
    def __init__(self, path):
        super().__init__(str(path), pagesize=A4, title=f"{CFG['title']} — {CFG['subtitle']}",
                         author=CFG["author"], subject=CFG["subject"])
        full = Frame(0, 0, PAGE_W, PAGE_H, 0, 0, 0, 0)
        body = Frame(INNER, BOTTOM, TEXT_W, PAGE_H - TOP - BOTTOM, id="body")
        self.addPageTemplates([
            PageTemplate("cover", [full], onPage=draw_cover),
            PageTemplate("plain", [Frame(INNER, BOTTOM, TEXT_W, PAGE_H - TOP - BOTTOM)], onPage=lambda c, d: None),
            PageTemplate("opener", [Frame(INNER, BOTTOM, TEXT_W, PAGE_H - TOP - BOTTOM)], onPageEnd=draw_opener_folio),
            PageTemplate("body", [body], onPage=mirror_frame, onPageEnd=draw_running),
        ])
        self.chapter = ""

    def beforeDocument(self):
        self.chapter = ""

    def afterFlowable(self, f):
        if not isinstance(f, Paragraph) or not hasattr(f, "_toc_text"):
            return
        level = getattr(f, "_toc_level", 1)
        key = f"k{id(f)}"
        self.canv.bookmarkPage(key)
        self.canv.addOutlineEntry(f._toc_text, key, level=level, closed=level > 0)
        self.notify("TOCEntry", (level, f._toc_text, self.page, key))
        if level == 0:
            self.chapter = f._chapter_title


def _spaced(s):
    return "   ".join(" ".join(w) for w in s.split())


def draw_cover(c, doc):
    c.setFillColor(PAPER); c.rect(0, 0, PAGE_W, PAGE_H, stroke=0, fill=1)
    # navy band at the top: series line + product name in display serif
    c.setFillColor(ACCENT); c.rect(0, PAGE_H - 62 * mm, PAGE_W, 62 * mm, stroke=0, fill=1)
    if CFG["series"]:
        c.setFillColor(colors.HexColor("#c9d3df")); c.setFont("Sans-Semi", 9)
        c.drawString(INNER, PAGE_H - 18 * mm, _spaced(CFG["series"]).upper())
    c.setFillColor(colors.white); c.setFont("Display", 34)
    title = CFG["title"]
    if pdfmetrics.stringWidth(title, "Display", 34) > TEXT_W * 0.8 and " " in title:
        a, b = title.rsplit(" ", 1)
        c.drawString(INNER, PAGE_H - 38 * mm, a); c.drawString(INNER, PAGE_H - 51 * mm, b)
    else:
        c.drawString(INNER, PAGE_H - 44 * mm, title)
    # framed cover image
    y = PAGE_H - 62 * mm - 14 * mm
    if CFG["cover_image"]:
        lw = TEXT_W
        img = Image.open(CFG["cover_image"]); lh = min(lw * img.size[1] / img.size[0], 110 * mm)
        y -= lh
        c.drawImage(str(CFG["cover_image"]), INNER, y, lw, lh, preserveAspectRatio=True, anchor="c")
        c.setStrokeColor(HAIR); c.setLineWidth(0.6); c.rect(INNER, y, lw, lh, stroke=1, fill=0)
    # title block
    c.setFillColor(INK); c.setFont("Display-Italic", 26)
    c.drawString(INNER, y - 20 * mm, CFG["subtitle"])
    c.setFillColor(colors.HexColor("#444444")); c.setFont("Serif", 11)
    ty = y - 29 * mm
    for line in CFG["tagline"][:3]:
        c.drawString(INNER, ty, line); ty -= 6 * mm
    c.setStrokeColor(WARM); c.setLineWidth(1.6); c.line(INNER, ty - 1 * mm, INNER + 28 * mm, ty - 1 * mm)
    c.setFillColor(MUTED); c.setFont("Sans", 9)
    c.drawString(INNER, 20 * mm, f"Edition {CFG['edition']}" + (f"  ·  {CFG['date']}" if CFG["date"] else ""))
    if CFG["url"]:
        c.drawRightString(PAGE_W - OUTER, 20 * mm, CFG["url"])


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
    if page % 2:  # recto: chapter title and folio at the right
        c.drawRightString(right, PAGE_H - TOP + 10 * mm, doc.chapter)
        c.drawRightString(right, BOTTOM - 12 * mm, str(page))
    else:         # verso: book title and folio at the left
        c.drawString(left, PAGE_H - TOP + 10 * mm, f"{CFG['title']}  ·  {CFG['subtitle']}")
        c.drawString(left, BOTTOM - 12 * mm, str(page))
    c.restoreState()


def draw_opener_folio(c, doc):
    c.saveState(); c.setFont("Sans", 8); c.setFillColor(MUTED)
    c.drawCentredString(PAGE_W / 2, BOTTOM - 12 * mm, str(doc.page)); c.restoreState()


class ChapterOpener(Flowable):
    """Rust kicker, large pale chapter number at the right, display-serif title, short navy rule."""

    def __init__(self, label, title, kicker):
        super().__init__()
        self.label, self.title, self.kicker = label, title, kicker
        self.width, self.height = COL_W, 78 * mm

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
        lines, line = [], ""
        for w in self.title.split():
            if pdfmetrics.stringWidth((line + " " + w).strip(), "Display", 28) > self.width:
                lines.append(line); line = w
            else:
                line = (line + " " + w).strip()
        lines.append(line)
        for ln in lines:
            c.drawString(0, y, ln); y -= 11 * mm
        c.setStrokeColor(ACCENT); c.setLineWidth(1.2); c.line(0, y + 4 * mm, 30 * mm, y + 4 * mm)


def chapter(label, title, lead, kicker):
    """New chapter on a fresh page. label: "1".."n" or "A" for appendices. lead: one italic sentence.
    kicker: small rust line above the title, e.g. "Module 1 · Image Manager" or "Before you begin"."""
    STATE["ch"] = int(label) if str(label).isdigit() else label
    STATE["sec"] = 0; STATE["fig"] = 0
    marker = Paragraph("", S["body"])  # invisible TOC/outline anchor
    marker._toc_level = 0
    marker._toc_text = f"{label}   {title}" if str(label).isdigit() else title
    marker._chapter_title = title
    return [NextPageTemplate("opener"), PageBreak(), marker, ChapterOpener(str(label), title, kicker),
            P(lead, "lead"), NextPageTemplate("body")]


def cover_and_front_matter(imprint):
    """Cover (drawn by the first page template), half title, imprint page and contents.
    imprint: list of paragraphs (first one usually "<b>Title — User Guide</b><br/>Edition x, Month Year")."""
    story = [NextPageTemplate("plain"), PageBreak()]
    story += [Spacer(1, 70 * mm),
              Paragraph(CFG["title"], ParagraphStyle("ht", fontName="Display", fontSize=24, leading=30, textColor=INK, alignment=TA_CENTER)),
              Spacer(1, 4),
              Paragraph(CFG["subtitle"], ParagraphStyle("ht2", fontName="Display-Italic", fontSize=14, leading=20, textColor=MUTED, alignment=TA_CENTER)),
              PageBreak()]
    story += [Spacer(1, 150 * mm)]
    for i, para in enumerate(imprint):
        if i:
            story.append(Spacer(1, 6))
        story.append(P(para, "imprint"))
    story.append(PageBreak())
    toc = TableOfContents()
    toc.levelStyles = [S["toc1"], S["toc2"]]
    toc.dotsMinLevel = 1
    story += [Paragraph("Contents", ParagraphStyle("ct", fontName="Display", fontSize=26, leading=32, textColor=INK, spaceAfter=18)), toc]
    return story


def _guard_headings(story, room=40 * mm):
    """A section heading needs room for at least a few lines after it; otherwise it starts the next page."""
    out, i = [], 0
    while i < len(story):
        f = story[i]
        if isinstance(f, Paragraph) and f.style.name in ("h2", "h3"):
            out.append(CondPageBreak(room if f.style.name == "h2" else room * 0.75))
            nxt = story[i + 1] if i + 1 < len(story) else None
            # a heading followed by a block that cannot split (table, figure, note) moves with it
            if isinstance(nxt, (KeepTogether, Table)):
                out.append(KeepTogether([f, nxt]))
                i += 2
                continue
        out.append(f)
        i += 1
    return out


def build(story):
    """multiBuild runs twice so the contents page gets real page numbers."""
    Book(CFG["out"]).multiBuild(_guard_headings(story))
    print("wrote", CFG["out"])
