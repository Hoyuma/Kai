"""KAI-SM02-C. Visualize measured contact and airborne grains in Kai X/Y (cm)."""
from fractions import Fraction
import hashlib
import json
from pathlib import Path
import statistics
import sys

import av
from PIL import Image, ImageDraw, ImageFont

from dawn_fx import COUNT, FPS, EPS, require, sample


def measurements(path):
    strip = (path/"strip.json").read_bytes()
    result = json.loads((path/"ue.json").read_bytes())
    readback = [row.pop("readback_cm") for row in result["rows"]]
    require(result == json.loads((path/"checked.json").read_bytes()) and max(readback) <= EPS
            and hashlib.sha256(strip).hexdigest() == result["strip_sha256"], "Mismatched UE report")
    source = json.loads(strip)
    _, _, ground, rod = sample(path, source["transfers"][6], 6, source, result["pin"])
    section = sorted(set((x, y) for points, _ in ground for z, x, y in points if z == 0))
    profile = {}
    for points, _ in rod:
        for _, x, y in points:
            profile[y] = max(abs(x), profile.get(y, 0))
    rows = result["rows"]
    all_grains = [p for row in rows for p in row["grains"].values()]
    mean = statistics.mean
    stats = dict(glb_bytes=sum(r["glb_bytes"] for r in rows), elapsed_s=source["elapsed_s"],
                 max_error_cm=max(r["max_cm"] for r in rows), active_samples=len(all_grains),
                 mean_diameter_mm=10*mean(v[3] for v in rows[6]["grains"].values()),
                 mean_life_frames=mean(result["first_absent"].values())-6,
                 max_height_cm=max(v[2] for v in all_grains), moved=rows[6]["moved"],
                 mean_x_frame11_cm=mean(v[1] for v in rows[11]["grains"].values()),
                 last_gap_mm=rows[-1]["gap_mm"], support_gap_mm=max(abs(r["gap_mm"]) for r in rows[6:16]),
                 readback_cm=max(readback))
    print(path.name, stats)
    return rows, section, sorted(profile.items()), stats


WHITE, ICE, GOLD, MUTED = "#edfbff", "#a7ddea", "#ffc178", "#92b2c3"
BODY = ImageFont.truetype("meiryo.ttc", 18)
LABEL = ImageFont.truetype("meiryob.ttc", 21)
TITLE = ImageFont.truetype("meiryob.ttc", 31)


def panel(frame, name, data, i, left, top):
    rows, section, profile, _ = data
    row = rows[i]
    draw = ImageDraw.Draw(frame)
    draw.text((left, top), name, WHITE, font=LABEL)
    draw.text((left+740, top), f"生存 {len(row['grains']):02} / 48", GOLD, anchor="ra", font=LABEL)
    scene = Image.new("RGB", (740, 278), "#163046")
    draw = ImageDraw.Draw(scene)

    def xy(x, y):
        return round(182+8.75*x), round(219-8.75*y)
    for x in range(-20, 61, 10):
        draw.line([xy(x, -7), xy(x, 26)], "#284558")
    for y in (0, 10, 20):
        draw.line([xy(-21, y), xy(64, y)], "#34586b")
        draw.text(xy(-19, y+.5), str(y), MUTED, font=BODY, anchor="lb")
    curve = [xy(x, y if i >= 6 else 0) for x, y in section]
    draw.polygon(curve+[(740, 278), (0, 278)], "#416879")
    draw.line(curve, ICE, width=3)
    tip = row["tip_cm"][2]
    outline = [xy(sign*x, tip+y) for sign in (1, -1) for y, x in (profile if sign > 0 else profile[::-1])]
    draw.polygon(outline, fill="#c5cfd1", outline=WHITE)
    for slot, (_, x, y, d) in row["grains"].items():
        a, b = xy(x, y)
        r = 8.75*d
        draw.ellipse((a-r, b-r, a+r, b+r), GOLD if int(slot) % 2 else WHITE)
    draw.text((723, 246), f"先端と変形後の地表の差   {row['gap_mm']:.1f} mm", WHITE, font=BODY, anchor="ra")
    frame.paste(scene, (left, top+39))


def main(root, dest):
    dest.mkdir()
    layout = [("hard", "A    雪　8 mm   ／   風 1.6 m/s →"),
              ("soft", "B    雪　34 mm   ／   風 1.6 m/s →"),
              ("powder", "C    粉雪　34 mm   ／   風 1.6 m/s →"),
              ("calm", "D    粉雪　34 mm   ／   無風")]
    series = {key: measurements(root/key) for key, _ in layout}
    with (dest/"metrics.json").open("x") as f:
        json.dump({key: data[-1] for key, data in series.items()}, f, indent=2)
    movie = str(dest/"contact.mp4")
    with av.open(movie, "w") as out:
        stream = out.add_stream("libx264", rate=FPS)
        stream.cctx.width, stream.cctx.height, stream.cctx.pix_fmt = 1600, 900, "yuv420p"
        stream.cctx.options = {"crf": "16", "preset": "fast", "threads": "2"}
        for i in range(COUNT):
            frame = Image.new("RGB", (1600, 900), "#0a1c2d")
            d = ImageDraw.Draw(frame)
            d.text((40, 23), "雪面に残る跡と飛散の寿命", WHITE, font=TITLE)
            d.text((1560, 30), f"標本   {i:02} / 31       {i/FPS:.3f} 秒       ¼ 速", GOLD, font=LABEL, anchor="ra")
            d.text((40, 72), "KAI-SM02-C    ／    界の計測図    +X 右・+Y 上    格子 10 cm    粒径のみ 2 倍    沈みは指定値", ICE, font=BODY)
            for j, (key, name) in enumerate(layout):
                panel(frame, name, series[key], i, 40+780*(j % 2), 119+355*(j//2))
            for j in range(COUNT):
                x = 40+47.7*j
                d.rectangle([x, 826, x+42, 836], GOLD if i == j else "#599bae" if 6 <= j < 16 else "#29475c")
            d.text((40, 850), "接近", MUTED, font=BODY)
            d.text((326, 850), "接触・沈み　0.250 秒", ICE, font=BODY)
            d.text((803, 850), "離脱　0.667 秒", MUTED, font=BODY)
            d.text((1557, 850), "24 fps     ／     seed 88", MUTED, font=BODY, anchor="ra")
            if i in (5, 6, 9, 11, 16, 31):
                frame.save(dest/f"frame-{i:02}.png")
            for _ in range(4):
                out.mux(stream.encode(av.VideoFrame.from_image(frame)))
        out.mux(stream.encode())
    with av.open(movie) as src:
        for i, frame in zip(range(COUNT*4), src.decode(video=0), strict=True):
            require(frame.pts*frame.time_base == Fraction(i, FPS), "Playback clock")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
