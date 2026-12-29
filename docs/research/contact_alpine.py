"""KAI-CE04. Build an original alpine shot through Kai's stdio MCP."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import time

import numpy as np
import psutil

from contact_lab import WEATHER, frames, rod, save, session


FPS = 24
END = 4
GRADE = .06
SEED = 914
SHOT = dict(width=1280, height=720, quality="high")


def ridges():
    """Sculpt a fan of relief patches, with actual 3D faces, in front of the survey site."""
    rng = np.random.default_rng(SEED)
    nx, nz = 1081, 381
    u, v = np.meshgrid(np.linspace(-1.8, 1.8, nx), np.linspace(0, 1, nz))
    u += rng.uniform(-.0008, .0008, u.shape)
    v += rng.uniform(-.00035, .00035, v.shape)
    d = 39 * np.exp(3.5 * v)

    def noise(x, z):
        # Continuous value noise with a different repeatable table for each octave.
        field = rng.standard_normal((512, 512))
        ix, iz = np.floor(x).astype(int), np.floor(z).astype(int)
        def smooth(t):
            return t * t * (3 - 2 * t)
        a, b = smooth(x-ix), smooth(z-iz)
        def row(n):
            return field[n % 512, ix % 512] * (1-a) + field[n % 512, (ix+1) % 512] * a
        return (1-b)*row(iz) + b*row(iz+1)

    warp = .045 * noise(6*u, 7*v) + .016 * noise(15*u, 25*v)
    g = u + warp + .008 * noise(40*u, 18*v)
    altitude = np.full_like(u, -.5)
    # Ratio X/depth, relative depth, height/depth, two flank slopes.
    for x, z, h, left, right in [
        (-1, .26, .34, .8, .44), (-.54, .15, .09, .46, .65),
        (-.68, .69, .26, .54, .75), (-.23, .36, .072, .42, .5),
        (-.29, .78, .205, .78, .42), (-.06, .84, .18, .6, 1.0),
        (.145, .67, .226, .59, .83), (.26, .61, .286, .88, .51),
        (.37, .59, .22, .82, 1.35), (.64, .35, .156, .65, .73),
        (.52, .83, .235, .54, .7), (.93, .15, .35, .52, .78),
    ]:
        dx = g - x + (v - z) * np.sin(x * 30) * .55
        cross = np.maximum(-left * dx, right * dx)
        section = np.abs(v - z + .023 * noise(11*u, 9*v)) * 2.15
        altitude = np.maximum(altitude, h - np.hypot(cross, section))
    for scale, weight in [(6, .023), (15, .012), (31, .006), (66, .003), (125, .0018)]:
        altitude += weight * (1 - np.abs(noise(g * scale, v * scale * 1.75)))
    # The near edge must end below the foreground, even where a ridge turns toward the camera.
    altitude -= .6 * np.clip(1 - v/.12, 0, 1)**2
    xyz = np.stack((d*u, d*altitude, -d), axis=-1).reshape(-1, 3).astype("<f4")
    start = np.arange(nx*nz).reshape(nz, nx)[:-1, :-1].reshape(-1, 1)
    indices = (start + [0, 1, nx, 1, nx+1, nx]).reshape(-1, 3).astype("<u4")
    p, q, r = xyz[indices.T]
    n = np.cross(q-p, r-p)
    n /= np.linalg.norm(n, axis=1)[:, None]
    # A rough split for accumulated snow and exposed rock, keeping shared shading normals.
    up = n[:, 1] + rng.normal(0, .027, len(n))
    classes = np.searchsorted([.52, .66, .76], up)
    normals = np.zeros_like(xyz)
    for col in indices.T:
        np.add.at(normals, col, n)
    normals /= np.linalg.norm(normals, axis=1)[:, None]
    views, accessors, materials, meshes = [], [], [], []
    binary = bytearray()

    def put(data, component, shape, **args):
        ix = len(views)
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=data.nbytes))
        binary.extend(data.tobytes())
        accessors.append(dict(bufferView=ix, count=len(data), componentType=component, type=shape, **args))
        return ix

    pos = put(xyz, 5126, "VEC3", min=xyz.min(0).tolist(), max=xyz.max(0).tolist())
    normal = put(normals, 5126, "VEC3")
    for i, color in enumerate([[.042, .057, .074], [.139, .16, .19], [.43, .52, .61], [.81, .87, .94]]):
        materials.append(dict(name=f"stratum-{i}", pbrMetallicRoughness=dict(
            baseColorFactor=[*color, 1], roughnessFactor=.88, metallicFactor=0)))
        idx = put(indices[classes == i].ravel(), 5125, "SCALAR")
        meshes.append(dict(attributes=dict(POSITION=pos, NORMAL=normal), indices=idx, material=i))
    spec = dict(asset=dict(version="2.0"), scene=0, scenes=[dict(nodes=[0])],
                nodes=[dict(mesh=0)], meshes=[dict(primitives=meshes)],
                buffers=[dict(byteLength=len(binary))], bufferViews=views,
                accessors=accessors, materials=materials)
    meta = json.dumps(spec).encode()
    meta += b" " * (-len(meta) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(meta) + len(binary), len(meta), b"JSON")
            + meta + struct.pack("<I4s", len(binary), b"BIN") + binary)


def camera():
    poses = [
        (0, [-.31, .39, 1.45], [.08, .45, -.3]),
        (.75, [-.18, .34, 1.16], [.055, .25, -.16]),
        (1.6, [-.06, .255, .91], [.015, .125, 0]),
        (2.8, [.08, .19, .77], [-.01, .105, 0]),
        (4, [.2, .36, 1.14], [.23, .48, -.21]),
    ]
    return dict(op="set_camera", name="Col", location=poses[0][1], look_at=poses[0][2],
                exposure_ev=1.8, focal_length_mm=30, sensor_height_mm=24, near_m=.05,
                keyframes=[dict(time=t, location=p, look_at=a, ease="smooth") for t, p, a in poses])


def setup(lab, preset):
    lab.call("project_create")
    def asset(name, data):
        path = lab.project / "imports" / f"{name}.glb"
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(data)
        return lab.call("asset_import", path="imports/" + path.name, name=name)["asset_id"]
    peak = asset("Spires", ridges())
    pole = asset("Probe", rod())
    rocks = [lab.call("mesh_create_primitive", name=f"rock-{i}", primitive=dict(
        shape="rock", seed=45+i, size=[1, .82, .86], snow=s))["asset_id"] for i, s in enumerate([.3, .62, .84])]
    tree = lab.call("mesh_create_primitive", name="Fir", primitive=dict(
        shape="conifer", height=1.5, seed=6, snow=.73))["asset_id"]
    world = lab.call("world_create", name="Col")
    lab.version = dict(world_id=world["world_id"], base_generation=world["generation"])
    terrain = dict(generator=2, seed=174, size_m=10, cells=256, focus=.075,
                   relief=dict(kind="slope", grade_percent=6, direction_deg=0),
                   surface=dict(snow=1, snow_color=[.82, .89, .98]))
    env = dict(sun_elevation_deg=21, sun_azimuth_deg=-71, sky_intensity=1.4,
               altitude_m=2700, aerosol=.65, haze=dict(visibility_km=2.0, height_m=260))
    cam, mountain, lab.probe, *_ = lab.edit(
        camera(), dict(op="place", asset_id=peak), dict(op="place", asset_id=pole),
        dict(op="set_environment", environment=env), dict(op="set_terrain", terrain=terrain),
        dict(WEATHER, wind_m_s=[1.4, 0, 0], snowfall=190, seed=SEED))
    trees = lab.edit(*(dict(op="place", asset_id=tree, location=[x, GRADE*z-.025, z], scale=[s]*3,
                            rotation_deg=[0, i*135, 0]) for i, (x, z, s) in enumerate([
                            (-2.57, -3.4, .83), (-2.9, -3.85, .75), (-1.95, -3.7, .56),
                            (2.94, -3.95, .83), (3.11, -3.53, 1.14), (2.61, -3.5, .45)])))
    rng = np.random.default_rng(SEED)
    blocks = [(-.78, -.39, .34), (-.9, -.6, .48), (-1.34, -.93, .64),
              (.81, -.63, .37), (1.18, -.66, .68), (1.76, -1, .69), (.7, -.87, .22)]
    for sign in (-1, 1):
        for _ in range(37):
            z = rng.uniform(-1.5, .23)
            x = sign * rng.uniform(.36, .67) * (1-z)
            blocks.append((x, z, rng.uniform(.035, .4)**2 * (1-z)))
    lab.edit(*(dict(op="place", asset_id=rocks[i % 3], location=[x, GRADE*z - s*.23, z],
                    rotation_deg=[0, i*91 % 360, 0], scale=[s]*3) for i, (x, z, s) in enumerate(blocks)))
    keys = [dict(time=t, location=[x, y, z], rotation_deg=[rx, 0, rz], scale=[1.22]*3)
            for t, x, y, z, rx, rz in [
                (0, -.72, .92, .11, -12, 35), (.75, -.38, .55, .08, -6, 24),
                (1.25, -.18, 0, 0, -2, 13), (1.8, -.18, 0, 0, 4, 9),
                (2.83, -.18, 0, 0, -2, 11), (3.12, -.27, .32, 0, 4, 17),
                (3.6, -.75, 1.04, .1, 8, 26)]]
    lab.edit(dict(op="use_camera", camera_id=cam), dict(op="update", node_id=lab.probe, keyframes=keys),
             dict(op="set_usage", node_id=mountain, role="backdrop", partial=True, baked_light=False),
             *(dict(op="set_usage", node_id=tree_id, role="foliage", partial=False, baked_light=False)
               for tree_id in trees))
    lab.edit(dict(op="bake_contact", node_id=lab.probe, start=0, end=END, fps=FPS,
                  plane_y_m=0, slope_x=0, slope_z=GRADE, pin=True, depth_m=.035, radius_m=.16,
                  particles=112, seed=SEED, wind_m_s=[0, 0, 0], preset=preset))
    report = lab.call("world_contact", **lab.version, node_id=lab.probe, start=0, end=END,
                      fps=FPS, plane_y_m=0, slope_z=GRADE, trace=True)
    save(lab.root, "tip", report)
    state = lab.inspect()
    save(lab.root, "state", state)
    print(state["impacts"][0]["event"], report["trace"][30], flush=True)
    return cam


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--mode", choices=["scene", "test", "film"], default="film")
    parser.add_argument("--preset", choices=["snow", "powder"], default="snow")
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    with session(args.cli.resolve(), root) as lab:
        cam = setup(lab, args.preset)
        if args.mode == "scene":
            return
        for i in (0, 24, 32, 49, 74, 95):
            png = lab.call("world_capture", **lab.version, camera_id=cam, time=i/FPS,
                           width=960, height=540, quality="standard")
            (root/f"frame-{i}.png").write_bytes(png)
            print(i, flush=True)
        if args.mode == "test":
            return
        started = time.perf_counter()
        job = lab.call("world_movie", world_id=lab.version["world_id"], camera_id=cam, start=0, end=END,
                       fps=FPS, wait_seconds=50, **SHOT)
        while job["status"] in ("queued", "running"):
            job = lab.call("job_status", job_id=job["id"], wait_seconds=50)
        if job["status"] != "succeeded":
            raise RuntimeError(job)
        shot = job["result"]
        save(root, "shot", dict(shot=shot, wall=time.perf_counter()-started,
                               cli=hashlib.sha256(args.cli.read_bytes()).hexdigest(),
                               peak_wset=psutil.Process(lab.p.pid).memory_info().peak_wset))
        print(shot, flush=True)
        if shot["generation"] != lab.version["base_generation"] or shot["camera_id"] != cam:
            raise ValueError("Unexpected shot")
    for i, image in zip(range(END * FPS), frames(lab.project, shot), strict=True):
        if i in (0, 29, 30, 31, 32, 33, 35, 49, 68, 95):
            image.save(root/f"still-{i}.png")


if __name__ == "__main__":
    main()
