"""KAI-SM02-B. Isolated Kai MCP benchmark. See dawn-lod.md for conditions."""

import argparse
import base64
import hashlib
import json
import math
import struct
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from threading import Event
from time import perf_counter

import numpy as np
import psutil
import win32pdh as pdh
from contact_lab import session

TREE = {"shape": "conifer", "height": 3, "seed": 2, "snow": 0.75}
TERRAIN = {
    "generator": 1,
    "size_m": 650,
    "cells": 128,
    "focus": 0.5,
    "seed": 11,
    "relief": {"kind": "mountains", "height_m": 65, "feature_m": 170, "valley_m": 15, "rolling_m": 4},
    "surface": {"snow": 0.8, "snow_line_m": -5},
}
RULES = {
    "seed": 21,
    "spacing_m": 2.5,
    "size": [580, 580],
    "align": 0.06,
    "clump": 0.16,
    "slope_deg": [0, 35],
    "height_m": [-60, 65],
    "sink_m": 0.08,
}
DAWN = {
    "op": "set_environment",
    "environment": {
        "sun_elevation_deg": 10,
        "sun_azimuth_deg": 69,
        "exposure_ev": 3.4,
        "haze": {"visibility_km": 6},
    },
}


def save(path, data):
    with path.open("x", encoding="utf8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)


def start(lab, name):
    w = lab.call("world_create", name=name)
    lab.version = {"world_id": w["world_id"], "base_generation": w["generation"]}


def capture(lab, file, size, **args):
    call = dict(
        project=lab.project.name, **lab.version, quality="standard", width=size[0], height=size[1], **args
    )
    t = perf_counter()
    result = lab.rpc("tools/call", {"name": "world_capture", "arguments": call})
    spent = 1000 * (perf_counter() - t)
    info = result["structuredContent"]
    if result["isError"] or info["warnings"]:
        raise ValueError(info)
    with file.open("xb") as target:
        target.write(base64.b64decode(result["content"][1]["data"]))
    return dict(wall_ms=spent, **info["stats"])


@contextmanager
def monitor(pid):
    """Windows WDDM reports dedicated bytes for each PID and adapter."""
    q = pdh.OpenQuery()
    try:
        h = pdh.AddEnglishCounter(q, r"\GPU Process Memory(*)\Dedicated Usage")
        stop, samples = Event(), []

        def sample():
            while True:
                pdh.CollectQueryData(q)
                values = pdh.GetFormattedCounterArray(h, pdh.PDH_FMT_LARGE)
                samples.append(sum(v for k, v in values.items() if k.startswith(f"pid_{pid}_")))
                if stop.wait(0.02):
                    return

        with ThreadPoolExecutor(max_workers=1) as pool:
            job = pool.submit(sample)
            try:
                yield samples
            finally:
                stop.set()
                job.result()
        if not any(samples):
            raise RuntimeError("GPU Process Memory unavailable")
    finally:
        pdh.CloseQuery(q)


def project_bytes(path):
    return sum(p.stat().st_size for p in path.rglob("*") if p.is_file())


def run_count(cli, root, n):
    root.mkdir()
    with session(cli, root) as lab:
        lab.call("project_create")
        pine = lab.call("mesh_create_primitive", name="Pine", primitive=TREE)
        start(lab, "Slope")
        lab.edit(
            {"op": "set_terrain", "terrain": TERRAIN},
            DAWN,
            {
                "op": "set_scatter",
                "name": "Pines",
                "asset_id": pine["asset_id"],
                "rules": dict(RULES, max_count=n),
            },
        )
        version = lab.version
        created = lab.inspect()
        assert created["scatters"][0]["placed"] == n
        size = project_bytes(lab.project)
        save(root / "state.json", created)
    with session(cli, root) as lab:
        lab.version = version
        proc = psutil.Process(lab.p.pid)
        before = proc.memory_info().rss
        t = perf_counter()
        reloaded = lab.inspect()
        load_ms = (perf_counter() - t) * 1000
        rss = proc.memory_info().rss
        assert created == reloaded
        with monitor(lab.p.pid) as samples:
            frames = [
                capture(lab, root / f"{i}.png", (960, 540), eye=[0, 96, 344], look_at=[0, 8, 58])
                for i in range(6)
            ]
        peak = proc.memory_info().peak_wset
        assert all(f["instances"] == n + 1 for f in frames)
        report = {
            "count": n,
            "project_bytes": size,
            "before": before,
            "rss": rss,
            "peak": peak,
            "load_ms": load_ms,
            "dedicated": samples,
            "frames": frames,
        }
        save(root / "report.json", report)
        print(
            n,
            size,
            load_ms,
            rss,
            peak,
            max(samples),
            [f["first_frame_ms"] for f in frames],
            frames[-1],
            flush=True,
        )
        # Save real transforms after measurement so export cost is excluded.
        x = lab.call("world_export", world_id=version["world_id"], file="forest.glb")
        glb = (lab.project / x["path"]).read_bytes()
        meta = json.loads(glb[20 : 20 + struct.unpack_from("<I", glb, 12)[0]])
        trees = [a for a in meta["nodes"] if a["name"].startswith("Pines ")]
        assert len(trees) == n and len({a["mesh"] for a in trees}) == 1
        save(
            root / "exchange.json",
            dict(**x, meshes=len(meta["meshes"]), sha256=hashlib.sha256(glb).hexdigest()),
        )
        return trees


def transition(cli, root):
    root.mkdir()
    with session(cli, root) as lab:
        lab.call("project_create")
        pine = lab.call("mesh_create_primitive", name="Fir", primitive=TREE)
        start(lab, "Tree")
        lab.edit({"op": "place", "asset_id": pine["asset_id"]}, DAWN)
        auto = lab.version.copy()
        x = lab.call("world_export", world_id=auto["world_id"], file="one.glb")
        src = lab.project / x["path"]
        glb = src.read_bytes()
        meta = json.loads(glb[20 : 20 + struct.unpack_from("<I", glb, 12)[0]])
        pos = [meta["accessors"][p["attributes"]["POSITION"]] for p in meta["meshes"][0]["primitives"]]
        bounds = np.max([p["max"] for p in pos], 0) - np.min([p["min"] for p in pos], 0)
        radius = np.linalg.norm(bounds) / 2
        # eye/look_at selects 40 degrees vertical. The forward direction is -Z.
        d = radius * 240 / (110 * math.tan(math.radians(20)))
        (lab.project / "imports").mkdir(exist_ok=True)
        with (lab.project / "imports/one.glb").open("xb") as f:
            f.write(glb)
        tree = lab.call("asset_import", name="Reference", path="imports/one.glb")
        start(lab, "Full")
        lab.edit({"op": "place", "asset_id": tree["asset_id"]}, DAWN)
        full = lab.version.copy()
        start(lab, "Sky")
        lab.edit(DAWN)
        sky = lab.version.copy()
        frames = {}
        for key, version in [("auto", auto), ("full", full), ("sky", sky)]:
            lab.version = version
            for i, scale in enumerate([0.45, 0.975, 0.995, 1.005, 1.025, 2, 5]):
                dist = float(d * scale)
                name = f"{key}-{i}"
                frame = capture(lab, root / f"{name}.png", (320, 240), eye=[0, 1.5, dist], look_at=[0, 1.5, 0])
                frames[name] = dict(distance=dist, **frame)
                print(name, dist, frame["triangles"], flush=True)
        save(root / "lod.json", {"radius": radius, "threshold": d, "frames": frames})


def wind_test(cli, root, trees):
    root.mkdir()
    picks = [(i, t) for i, t in enumerate(trees) if math.dist(t["translation"][::2], [58, 252]) < 30]
    with session(cli, root) as lab:
        lab.call("project_create")
        models = [
            lab.call("mesh_create_primitive", name=name, primitive=dict(TREE, snow=snow))
            for name, snow in [("Open", 0.2), ("Sheltered", 0.9)]
        ]
        start(lab, "Wind")
        lab.edit({"op": "set_terrain", "terrain": TERRAIN}, DAWN)
        pts = lab.call(
            "world_probe", world_id=lab.version["world_id"], points=[t["translation"][::2] for _, t in picks]
        )["points"]
        for label, sign in [("east", 1), ("west", -1)]:
            if label == "west":
                lab.undo()
            ops, variants = [], []
            for (idx, t), p in zip(picks, pts, strict=True):
                n = p["normal"]
                score = 0.45 + 0.02 * p["height_m"] - 0.007 * p["slope_deg"] + sign * (n[0] - 0.25 * n[2])
                variant = int(score >= 0.45)
                variants.append({"index": idx, "score": score, "variant": variant, "ground": p})
                q = t["rotation"]
                yaw = math.degrees(2 * math.atan2(q[1], q[3]))
                ops.append(
                    {
                        "op": "place",
                        "name": f"Tree{idx}",
                        "asset_id": models[variant]["asset_id"],
                        "location": t["translation"],
                        "rotation_deg": [0, yaw, 0],
                        "scale": t["scale"],
                    }
                )
            lab.edit(*ops)
            state = lab.inspect()
            assert len(state["nodes"]) == len(picks)
            frames = [
                capture(lab, root / f"{label}-{i}.png", (960, 540), eye=eye, look_at=[58, 4.5, 250])
                for i, eye in enumerate([[58, 6, 284], [40, 10, 256], [58, 44, 360]])
            ]
            save(root / f"{label}.json", {"variants": variants, "state": state, "frames": frames})
            print(label, len(ops), sum(v["variant"] for v in variants), flush=True)


def read_trees(path):
    glb = path.read_bytes()
    meta = json.loads(glb[20 : 20 + struct.unpack_from("<I", glb, 12)[0]])
    return [a for a in meta["nodes"] if a["name"].startswith("Pines ")]


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def analyse(root):
    from PIL import Image

    def pixels(path):
        with Image.open(path) as img:
            return np.asarray(img.convert("RGB"), dtype=np.int16)

    def edge(mask):
        # Outer horizontal envelope, including rows having only one pixel.
        return np.column_stack((np.argmax(mask, 1), mask.shape[1] - 1 - np.argmax(mask[:, ::-1], 1)))

    near = root / "transition"
    stats = read(near / "lod.json")
    measurements = []
    previous = {}
    for i in range(7):
        sky = pixels(near / f"sky-{i}.png")
        images = {k: pixels(near / f"{k}-{i}.png") for k in ("auto", "full")}
        a, b = [np.max(np.abs(im - sky), 2) > 4 for im in images.values()]
        both = a.any(1) & b.any(1)
        gap = np.abs((edge(a) - edge(b))[both])
        assert gap.size and (a | b).any()
        auto, full = images.values()
        rec = {
            "index": i,
            "distance": stats["frames"][f"auto-{i}"]["distance"],
            "area_auto": int(a.sum()),
            "area_full": int(b.sum()),
            "common_rows": int(both.sum()),
            "iou": float((a & b).sum() / (a | b).sum()),
            "p95_px": float(np.percentile(gap, 95)),
            "max_px": int(gap.max()),
            "mae": float(np.abs(auto - full)[a | b].mean()),
        }
        for k, im in images.items():
            if previous:
                rec[k + "_delta"] = int(np.abs(im - previous[k]).sum())
        previous = images
        measurements.append(rec)
    # Signal a change in the approximation separately from an invalid control.
    if measurements[2]["iou"] < 0.99:
        raise ValueError("The imported full mesh no longer matches automatic LOD near the cut")
    bend = []
    for i in range(3):
        diff = np.abs(pixels(root / f"wind/east-{i}.png") - pixels(root / f"wind/west-{i}.png"))
        bend.append({"changed": int((diff.max(2) > 4).sum()), "mae": float(diff.mean())})
    return {"silhouettes": measurements, "wind": bend}


# One model table entry per scatter, 44 bytes per transform with stable ordinal.
PACK = struct.Struct("<I10f")


def tiles(root, out):
    src = root / "forest-10000"
    trees = read_trees(src / "Probe/exports/forest.glb")
    for n in (100, 1000):
        if read_trees(root / f"forest-{n}/Probe/exports/forest.glb") != trees[:n]:
            raise ValueError("The smaller scatter is not a prefix of the largest one")
    ref = read(src / "state.json")["scatters"][0]
    assert len(trees) == ref["placed"]
    cells = {}
    for i, t in enumerate(trees):
        x, _, z = t["translation"]
        key = (math.floor(x / 32), math.floor(z / 32))
        cells.setdefault(key, []).append(PACK.pack(i, *t["translation"], *t["rotation"], *t["scale"]))
    groups = {}
    path = out / "placements.bin"
    with path.open("xb") as f:
        for (x, z), records in sorted(cells.items()):
            block = (x // 4, z // 4)
            blob = b"".join(records)
            groups.setdefault(block, []).append(
                {
                    "tile": [x, z],
                    "offset": f.tell(),
                    "size": len(blob),
                    "hash": hashlib.sha256(blob).hexdigest(),
                }
            )
            f.write(blob)
    index = {
        "scatter": ref,
        "tree": TREE,
        "stride": PACK.size,
        "groups": [{"block": b, "cells": c} for b, c in groups.items()],
    }
    index_path = out / "tiles.json"
    save(index_path, index)
    stored = read(index_path)
    accesses = []
    cache = {}
    for eye in ((58, 6, 284), (74, 6, 284), (90, 6, 284)):

        def distance(key, size, eye=eye):
            x, z = key
            dx = max(size * x - eye[0], 0, eye[0] - size * (x + 1))
            dz = max(size * z - eye[2], 0, eye[2] - size * (z + 1))
            return math.hypot(dx, dz)

        active = {}
        ids = set()
        cost = 0
        leaves = [0] * 9
        fine = 0
        with path.open("rb") as f:
            for group in stored["groups"]:
                if distance(group["block"], 128) > 96:
                    continue
                for tile in group["cells"]:
                    if distance(tile["tile"], 32) > 96:
                        continue
                    offset = tile["offset"]
                    buf = cache.get(offset)
                    if buf is None:
                        f.seek(offset)
                        buf = f.read(tile["size"])
                        assert hashlib.sha256(buf).hexdigest() == tile["hash"]
                        cost += len(buf)
                    active[offset] = buf
                    for row in PACK.iter_unpack(buf):
                        i, x, y, z = row[:4]
                        if math.hypot(x - eye[0], z - eye[2]) > 96:
                            continue
                        assert i not in ids
                        ids.add(i)
                        scale = max(row[-3:])
                        d = max(0.1, math.dist(eye, [x, y, z]) - scale * 3.5)
                        mpp = d * 2 * math.tan(math.radians(20)) / 540
                        # Research budgets, not GPU sampler measurements.
                        fine += int(0.10 * scale > mpp)
                        mip = math.floor(math.log2(256 * mpp / (0.60 * scale)))
                        leaves[min(8, max(0, mip))] += 1
        expected = {i for i, t in enumerate(trees) if math.dist(t["translation"][::2], eye[::2]) <= 96}
        assert ids == expected and sum(leaves) == len(ids)
        accesses.append(
            {
                "eye": eye,
                "loaded_bytes": cost,
                "cache_bytes": sum(map(len, active.values())),
                "tiles": len(active),
                "trees": len(ids),
                "high_detail": fine,
                "mips": leaves,
            }
        )
        cache = active
    return {
        "blocks": len(groups),
        "tiles": len(cells),
        "bytes": path.stat().st_size,
        "index_bytes": index_path.stat().st_size,
        "visits": accesses,
    }


def report(root, out):
    out.mkdir()
    stats = analyse(root)
    stats["stream"] = tiles(root, out)
    stats["runs"] = []
    for n in (100, 1000, 10000):
        base = root / f"forest-{n}"
        r = read(base / "report.json")
        frames = r["frames"]
        stats["runs"].append(
            {
                "n": n,
                "project": r["project_bytes"],
                "glb": read(base / "exchange.json")["bytes"],
                "load_ms": r["load_ms"],
                "rss_mib": r["rss"] / 2**20,
                "peak_mib": r["peak"] / 2**20,
                "dedicated_mib": max(r["dedicated"]) / 2**20,
                "samples": len(r["dedicated"]),
                "cold": frames[0]["first_frame_ms"],
                "median": float(np.median([f["first_frame_ms"] for f in frames[1:]])),
                "wall_ms": float(np.median([f["wall_ms"] for f in frames[1:]])),
                "final": frames[-1],
            }
        )
    save(out / "metrics.json", stats)
    print(json.dumps(stats, indent=2))
    html = [
        '<!doctype html><html lang="ja"><meta charset="utf-8"><meta name="viewport" content="width=device-width">',
        (
            "<title>KAI-SM02-B　針葉樹の輪郭</title><style>body{margin:auto;padding:4%;max-width:1400px;"
            "background:#171f2b;color:#e0e8f0;font:16px/1.5 sans-serif}h1{font-weight:500}"
            "figure{margin:0}img{width:100%}.pair{display:grid;grid-template-columns:1fr 1fr;gap:2%}"
            ".zoom img{image-rendering:pixelated}</style><h1>雪林の輪郭</h1>"
            "<p>KAI-SM02-B　界の合成試験。左が自動 LOD、右が原形。画像を単独で開くと元の大きさで確認できます。</p>"
        ),
    ]
    for i in (2, 3, 5, 6, 0):
        row = stats["silhouettes"][i]
        html.append(
            f"<h2>{row['distance']:.3f} m　輪郭の重なり {row['iou']:.1%}</h2>"
            f'<div class="pair zoom"><img alt="自動" src="../transition/auto-{i}.png">'
            f'<img alt="原形" src="../transition/full-{i}.png"></div>'
        )
    html.append("<h2>風で変わる着雪の仮説</h2><p>左は +X、右は −X を主成分とした風。</p>")
    for i in range(3):
        html.append(
            f'<div class="pair"><img alt="東へ" src="../wind/east-{i}.png">'
            f'<img alt="西へ" src="../wind/west-{i}.png"></div>'
        )
    for row in stats["runs"]:
        html.append(
            f"<h2>{row['n']:,} 本　単発描画の中央値 {row['median']:.0f} ms</h2>"
            f'<img src="../forest-{row["n"]}/5.png" alt="全景">'
        )
    with (out / "index.html").open("x", encoding="utf8") as f:
        f.write("\n".join(html) + "</html>")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("new_directory", type=Path)
    args = parser.parse_args()
    root, cli = args.new_directory.resolve(), args.cli.resolve(strict=True)
    root.mkdir()
    for n in (100, 1000, 10000):
        trees = run_count(cli, root / f"forest-{n}", n)
    transition(cli, root / "transition")
    wind_test(cli, root / "wind", trees)
    report(root, root / "comparison")


if __name__ == "__main__":
    main()
