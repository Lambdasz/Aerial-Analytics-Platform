"""Build the Aerial Analytics Platform technical reference.

    python build.py [out_dir]

Needs manual_kit.py beside this file, reportlab and pillow. The source tree is part of the
repository so the reference can be rebuilt from any checkout.
"""

import sys
from pathlib import Path

from PIL import Image

import manual_kit as mk
import part1
import part2
import part3

HERE = Path(__file__).parent
REPO = HERE.parents[2]
OUT = Path(sys.argv[1] if len(sys.argv) > 1 else REPO / "docs/technical")

shots = HERE / "shots"
shots.mkdir(parents=True, exist_ok=True)
cover = shots / "cover.png"
source = REPO / "docs/images/screenshots/dashboard.webp"
Image.open(source).convert("RGB").save(cover)

mk.setup(
    title="Aerial Analytics Platform",
    subtitle="Technical Reference",
    shots=shots,
    cover_image=cover,
    out=OUT / "Aerial-Analytics-Platform-Technical-Reference.pdf",
    series="Lambdaz",
    tagline=[
        "System architecture, module implementation and verification",
        "for an RGB aerial-imagery analysis platform",
        "Tauri 2  ·  React 19  ·  Rust  ·  SQLite  ·  plugins",
    ],
    edition="1.0",
    date="December 2026",
    url="github.com/Lambdasz/Aerial-Analytics-Platform",
    author="Aerial Analytics Platform contributors",
    subject="Technical reference for the Aerial Analytics Platform",
)

story = part1.front_matter()
story += part1.chapter_intro()
story += part1.chapter_technology()
story += part1.chapter_repository()
story += part1.chapter_data()
story += part1.chapter_plugins()
story += part2.chapter_frontend()
story += part2.chapter_module1()
story += part2.chapter_module2()
story += part2.chapter_module3()
story += part2.chapter_module4()
story += part2.chapter_module5()
story += part2.chapter_module6()
story += part3.chapter_module7()
story += part3.chapter_module8()
story += part3.chapter_module9()
story += part3.chapter_module10()
story += part3.chapter_module11()
story += part3.chapter_flow()
story += part3.chapter_verification()
story += part3.appendices()

mk.build(story)
