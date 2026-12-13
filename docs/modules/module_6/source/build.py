"""Build the Module 6 code guidebook.

    python build.py [out_dir]

Needs reportlab and pillow, and the shared kit in docs/technical/source (manual_kit.py,
diagrams.py). The raster figures in shots/ are made by prepare_shots.py.
"""

import sys
from pathlib import Path

HERE = Path(__file__).parent
REPO = HERE.parents[3]
sys.path.insert(0, str(REPO / "docs/technical/source"))

from reportlab.lib.enums import TA_CENTER  # noqa: E402
from reportlab.lib.styles import ParagraphStyle  # noqa: E402

import manual_kit as mk  # noqa: E402

OUT = Path(sys.argv[1] if len(sys.argv) > 1 else HERE.parent)

mk.setup(
    title="Module 6 · Vegetation Condition",
    subtitle="Code Guidebook",
    shots=HERE / "shots",
    cover_image=HERE / "shots/panel.jpg",
    out=OUT / "Module-6-Code-Guidebook.pdf",
    series="Lambdaz",
    tagline=[
        "The RGB Vegetation Condition Analysis plugin, function by function",
        "from canopy isolation to result.yaml",
        "Rust  ·  functional core  ·  Module 4 integration",
    ],
    edition="1.0",
    date="December 2026",
    url="github.com/Lambdasz/Aerial-Analytics-Platform",
    author="Aerial Analytics Platform contributors",
    subject="Code guidebook for Module 6 of the Aerial Analytics Platform",
)
mk.S["formula"] = ParagraphStyle("formula", parent=mk.S["body"], fontName="Serif-Italic",
                                 alignment=TA_CENTER, spaceBefore=2, spaceAfter=9)

import part_a  # noqa: E402
import part_b  # noqa: E402
import part_c  # noqa: E402

story = part_a.front_matter()
story += part_a.chapter_intro()
story += part_a.chapter_architecture()
story += part_a.chapter_models()
story += part_a.chapter_utils()
story += part_b.chapter_canopy()
story += part_b.chapter_greenness()
story += part_b.chapter_condition()
story += part_b.chapter_symptoms()
story += part_b.chapter_georef()
story += part_b.chapter_zones()
story += part_b.chapter_pipeline()
story += part_c.chapter_views()
story += part_c.chapter_controllers()
story += part_c.chapter_testing()
story += part_c.appendices()

mk.build(story)
