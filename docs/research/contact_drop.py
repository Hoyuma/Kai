"""KAI-CE01. One world, two friction settings. No external assets."""
import argparse
import math
from pathlib import Path
import hashlib

import numpy as np

from contact_lab import PLANE, SLOPE, TERRAIN, WEATHER, frames, save, session


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("output", type=Path)
    opt = parser.parse_args()
    root = opt.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    with session(opt.cli.resolve(), root) as lab:
        lab.setup()
        lab.edit(dict(op="set_terrain", terrain=dict(TERRAIN, generator=2)))
        lab.bake(.03, 48)
        trace = lab.contact(30, **PLANE)["trace"]
        save(root, "tip", trace)
        print("Tip at .4s", trace[12])
        # The two scene elements are independent. Keep the pole and its pit off the drop path.
        lab.edit(dict(op="set_environment", environment=dict(sun_elevation_deg=19, sun_azimuth_deg=-68,
                      haze=dict(visibility_km=.12))), dict(WEATHER, wind_m_s=[.45, 0, 0], snowfall=192))
        block = lab.call("mesh_create_primitive", name="Block", primitive=dict(shape="box", size=[.21, .14, .17]),
                         material=dict(base_color=[.65, .052, .012, 1], metallic=.23, roughness=.35))
        tree = lab.call("mesh_create_primitive", name="Pine", primitive=dict(shape="conifer", height=2.4,
                        seed=12, snow=.76))
        camera = dict(op="set_camera", name="Drop", location=[-.18, .68, 2.2], look_at=[-.11, .27, .32],
                      exposure_ev=1.6, focal_length_mm=34)
        trees = [dict(op="place", asset_id=tree["asset_id"], location=[x, x*SLOPE, z], scale=[s]*3)
                 for x, z, s in [(-1.7, -1.8, 1), (-1.05, -2.3, .73), (.48, -2.1, .9), (1.6, -1.7, .89)]]
        body, lab.views["drop"], *plants = lab.edit(
            dict(op="place", asset_id=block["asset_id"], location=[.36, .77, .45],
                 rotation_deg=[0, 0, math.degrees(math.atan(SLOPE))]), camera, *trees)
        lab.edit(*(dict(op="set_usage", node_id=x, role="foliage", partial=False, baked_light=False) for x in plants))
        results = {}
        for friction in [.48, .19]:
            lab.edit(dict(op="simulate_body", node_id=body, seconds=2., mass_kg=1.2, velocity_m_s=[-.1, 0, 0],
                          drag_kg_s=.05, friction=friction, restitution=.32, preset="snow", particles=64, seed=17))
            state = lab.inspect()
            record = state["bodies"][body]
            event = state["impacts"][-1]["event"]
            assert record["first_hit_s"] == event["time_s"] and record["impulse_ns"] > 0
            contacts = lab.call("world_contact", **lab.version, node_id=body, plane_y_m=0, start=0, end=2, fps=60, **PLANE)
            assert contacts["penetrating_frames"] == 0
            path = np.array([key["location"] for key in state["motions"][body]])
            shot = lab.movie("drop", 30)
            decoded = list(frames(lab.project, shot))
            assert len(decoded) == 60
            for i in [0, 11, 12, 45, 59]:
                decoded[i].save(root / f"drop-{friction}-{i}.png")
            results[str(friction)] = dict(shot=shot, body=record, end=path[-1].tolist(), event=event,
                                          contact_frames=contacts["contact_frames"], min_gap_m=contacts["min_gap_m"])
            print(friction, record["first_hit_s"], record["impulse_ns"], path[-1], shot["path"])
            if friction == .48:
                lab.undo()
        assert results["0.19"]["end"][0] < results["0.48"]["end"][0] - .1
        save(root, "results", dict(cli_sha256=hashlib.sha256(opt.cli.read_bytes()).hexdigest(), runs=results))


if __name__ == "__main__":
    main()
