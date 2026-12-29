"""Pinhole controls for KAI-CE01. Use a new, isolated workspace."""
from pathlib import Path
import argparse
import json
import time

import numpy as np
from PIL import Image

from contact_lab import A, N, SIZE, TERRAIN, project, session


def compare(lab, view):
    then = time.monotonic()
    job = lab.call("world_render", **lab.version, camera_id=lab.views[view],
                   width=SIZE["width"], height=SIZE["height"], samples=32,
                   time=.4, wait_seconds=50)
    while job["status"] in ("queued", "running"):
        job = lab.call("job_status", job_id=job["id"], wait_seconds=50)
    if job["status"] != "succeeded":
        raise RuntimeError(job)
    return dict(seconds=time.monotonic()-then, result=job["result"], warnings=job.get("warnings"))


def measure(root, results):
    for name, trial in results.items():
        stage, view = name.split("-")
        x, y = project(view, np.subtract(A, [0, 0 if stage == "pin" else .03 * N, 0]))
        def pixels(key):
            with Image.open(root / "Probe" / trial["result"][key]) as image:
                return np.asarray(image.convert("RGB"), dtype=np.int16)
        delta = np.abs(pixels("kai_path") - pixels("path"))
        local = delta[y-32:y+32, x-32:x+32]
        trial.update(display_rgb_mae=float(delta.mean()), tip_rgb_mae=float(local.mean()))
        print(name, trial["display_rgb_mae"], trial["tip_rgb_mae"])
    (root / "local.json").write_text(json.dumps(results, indent=2), encoding="utf-8")


def main():
    args = argparse.ArgumentParser()
    args.add_argument("cli", type=Path)
    args.add_argument("output", type=Path)
    args.add_argument("--powder", action="store_true", help="measure the powder variant only")
    opt = args.parse_args()
    root = opt.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    results = {}
    with session(opt.cli.resolve(), root) as lab:
        lab.setup()
        lab.edit(dict(op="set_terrain", terrain=dict(TERRAIN, generator=2)))
        stages = [("powder", .03, 48)] if opt.powder else [("pin", 0., 0), ("dent", .03, 0), ("snow", .03, 48)]
        for stage, depth, count in stages:
            lab.bake(depth, count, "powder" if opt.powder else "snow")
            for view in ("front", "side"):
                results[stage+"-"+view] = compare(lab, view)
                (root/"cycles.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
            lab.undo()
    measure(root, results)


if __name__ == "__main__":
    main()
