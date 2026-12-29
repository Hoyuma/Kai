"""KAI-SM02-C. Create an isolated test strip using the installed MCP server."""
import argparse
import json
from pathlib import Path
import time

from contact_lab import TERRAIN, WEATHER, session

FPS, COUNT = 24, 32


def export(cli, root, preset, depth, wind):
    root.mkdir(parents=True)
    started = time.monotonic()
    transfers = []
    with session(cli, root) as lab:
        lab.setup()
        keys = [dict(time=t, location=[0, y, 0], rotation_deg=[0, 0, 0])
                for t, y in ((0, .25), (.25, 0), (.625, 0), (1, .25))]
        lab.edit(dict(op="set_terrain", terrain=dict(
                     TERRAIN, generator=2, cells=64, relief=dict(kind="flat"))),
                 dict(op="update", node_id=lab.probe, keyframes=keys),
                 dict(WEATHER, wind_m_s=[wind, 0, 0], snowfall=0),
                 dict(op="use_camera", camera_id=lab.views["front"]))
        lab.edit(dict(op="bake_contact", node_id=lab.probe, start=0, end=COUNT/FPS,
                      fps=FPS, plane_y_m=0, slope_x=0, slope_z=0, pin=True,
                      radius_m=.145, depth_m=depth, particles=48, seed=88,
                      wind_m_s=[0, 0, 0], preset=preset))
        state = lab.inspect()
        contact = lab.call("world_contact", **lab.version, node_id=lab.probe, start=0,
                           end=COUNT/FPS, fps=FPS, plane_y_m=0, trace=True)
        print(state["impacts"], flush=True)
        for i in range(COUNT):
            out = lab.call("world_unreal_export", **lab.version, time=i/FPS)
            transfers.append(out["transfer_id"])
        if lab.inspect() != state:
            raise ValueError("World changed during export")
    with (root/"strip.json").open("x", encoding="utf-8") as dst:
        json.dump(dict(transfers=transfers, contact=contact, state=state,
                       elapsed_s=time.monotonic()-started), dst)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("cli", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("preset", choices=["snow", "powder"])
    p.add_argument("--depth", type=float, required=True)
    p.add_argument("--wind", type=float, default=1.6)
    args = p.parse_args()
    export(args.cli.resolve(), args.output.resolve(), args.preset, args.depth, args.wind)
