"""Prepare the raster figures of the Module 6 code guidebook.

    python prepare_shots.py <drone.jpg> <experiment_out_dir> <plugin_run_dir>

<experiment_out_dir> is the --out folder of a run of the `experiment` binary on <drone.jpg>;
<plugin_run_dir> is the output folder of `main --input payload.yaml` on the same image with
image_bounds, grid_size 4 and two plots. The results are written to shots/ beside this file.
"""

import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).parent
REPO = HERE.parents[3]
SHOTS = HERE / "shots"
BOLD = "/usr/share/fonts/truetype/lato/Lato-Bold.ttf"
LABEL = {"vigorous": "Vigorous", "moderate_stress": "Moderate", "severe_stress": "Severe", "none": "None"}


def main(drone, exp_dir, run_dir):
    SHOTS.mkdir(parents=True, exist_ok=True)
    panel = next(Path(exp_dir).glob("*_module6_analysis.png"))
    Image.open(panel).convert("RGB").save(SHOTS / "panel.jpg", quality=90)

    width = 1500
    base = Image.open(drone).convert("RGB")
    scale = width / base.width
    base = base.resize((width, round(base.height * scale)), Image.LANCZOS)
    run = Path(run_dir)
    cond = Image.open(next(run.glob("*_condition_map.png"))).convert("RGBA").resize(base.size, Image.NEAREST)
    canvas = Image.alpha_composite(base.convert("RGBA"), cond).convert("RGB")

    zon = json.loads(next(run.glob("*_condition_zonation.geojson")).read_text())
    n = max(f["properties"]["row"] for f in zon["features"]) + 1
    d = ImageDraw.Draw(canvas)
    font = ImageFont.truetype(BOLD, 26)
    small = ImageFont.truetype(BOLD, 21)
    w, h = canvas.size
    for i in range(1, n):
        d.line([(w * i / n, 0), (w * i / n, h)], fill="white", width=4)
        d.line([(0, h * i / n), (w, h * i / n)], fill="white", width=4)
    for f in zon["features"]:
        p = f["properties"]
        x0, y0 = w * p["col"] / n, h * p["row"] / n
        text = f'{p["cell_id"]}  {LABEL[p["dominant_condition"]]}'
        sub = f'{p["dominant_pct"]:.0f}% of canopy'
        d.rectangle((x0 + 10, y0 + 10, x0 + 250, y0 + 78), fill=(29, 58, 95))
        d.text((x0 + 20, y0 + 16), text, fill="white", font=font)
        d.text((x0 + 20, y0 + 48), sub, fill=(230, 230, 230), font=small)
    canvas.save(SHOTS / "zonation.jpg", quality=90)
    print("shots written to", SHOTS)


if __name__ == "__main__":
    main(*sys.argv[1:4])
