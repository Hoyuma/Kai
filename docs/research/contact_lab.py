"""Two-view contact experiment. See contact-lab.md. No input assets."""
import argparse
import base64
from contextlib import contextmanager
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess

import av
import numpy as np
from PIL import Image, ImageDraw, ImageFont
import psutil


SLOPE = .25
N = math.hypot(1, SLOPE)
A, B = [-.09, -.0225, -.06], [.09, .0225, .06]
KEYS = [
    dict(time=i / 3, location=p, rotation_deg=[rx, 0, rz])
    for i, p, rx, rz in (
        (0, [-.14, .13, -.085], 11, 14),
        (1, A, 6, 8),
        (3, B, -5, -6),
        (4, [B[0], B[1] - .03 * N, B[2]], -7, -9),
        (5, B, -5, -7),
        (6, [.14, .19, .095], 1, 6),
    )
]
EYES = {"front": [0, 1., 1.34], "side": [-1.34, .74, 0]}
LOOK = [0, .25, 0]
LENS = dict(focal_length_mm=43, sensor_height_mm=24, exposure_ev=2)
LIGHT = dict(sun_azimuth_deg=-55, sun_elevation_deg=48)
SIZE = dict(width=640, height=432, quality="standard")
TERRAIN = dict(generator=1, size_m=10, cells=128, focus=.08, seed=0,
               relief=dict(kind="slope", grade_percent=25, direction_deg=90), surface=dict(snow=1))
PLANE = dict(slope_x=SLOPE, slope_z=0, trace=True)
WEATHER = dict(op="set_weather", wind_m_s=[1, 0, 0], gravity_m_s2=9.81,
               temperature_c=-5, snowfall=100, seed=123)


def rod():
    """Lathe profile in mm. One GLB mesh, four material groups."""
    materials = [
        ("steel", [.32, .35, .4], .86, .25),
        ("shaft", [.022, .03, .04], .3, .4),
        ("paint", [.92, .115, .018], .12, .34),
        ("grip", [.025, .025, .025], .0, .8),
    ]
    profile = [
        (0, 0, 0), (40, 11, 0), (45, 16, 0), (56, 16, 1),
        (59, 13, 0), (66, 13, 2), (68, 15, 1), (80, 15, 2),
        (85, 15, 1), (242, 15, 1), (250, 15, 2), (253, 15, 1),
        (293, 15, 2), (298, 20, 0), (320, 20, 1), (325, 19, 2),
        (331, 22, 3), (427, 22, 3), (432, 21, 2), (436, 17, 1), (436, 0, 1),
    ]
    triangles = [[] for _ in materials]
    for (h, r, _), (y, s, m) in zip(profile, profile[1:]):
        for i in range(40):
            def point(t, radius, height):
                a = t * math.tau / 40
                return [radius * math.cos(a), height, radius * math.sin(a)]
            a, b = point(i, r, h), point(i + 1, r, h)
            c, d = point(i, s, y), point(i + 1, s, y)
            if r:
                triangles[m].extend([a, c, b])
            if s:
                triangles[m].extend([c, d, b])
    binary = bytearray()
    views, accessors, primitives, pbr = [], [], [], []
    for i, (name, rgb, metal, rough) in enumerate(materials):
        xyz = np.asarray(triangles[i], dtype="<f4") / 1000
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=xyz.nbytes))
        binary.extend(xyz.tobytes())
        accessors.append(dict(bufferView=i, componentType=5126, count=len(xyz),
                              type="VEC3", min=xyz.min(0).tolist(), max=xyz.max(0).tolist()))
        primitives.append(dict(attributes=dict(POSITION=i), material=i))
        pbr.append(dict(name=name, pbrMetallicRoughness=dict(
            baseColorFactor=[*rgb, 1], metallicFactor=metal, roughnessFactor=rough)))
    spec = dict(asset=dict(version="2.0"), scene=0, scenes=[dict(nodes=[0])],
                nodes=[dict(mesh=0)], meshes=[dict(primitives=primitives)],
                buffers=[dict(byteLength=len(binary))], bufferViews=views,
                accessors=accessors, materials=pbr)
    meta = json.dumps(spec).encode()
    meta += b" " * (-len(meta) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(meta) + len(binary), len(meta), b"JSON")
            + meta + struct.pack("<I4s", len(binary), b"BIN") + binary)


class Lab:
    def __init__(self, process, root):
        self.p, self.root = process, root
        self.project = root / "Probe"
        self.seq = 0
        self.info = self.rpc("initialize", dict(protocolVersion="2025-11-25",
                             capabilities={}, clientInfo=dict(name="probe", version="1")))
        self.p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')

    def rpc(self, method, params):
        self.seq += 1
        request = dict(jsonrpc="2.0", method=method, id=self.seq, params=params)
        self.p.stdin.write(json.dumps(request) + "\n")
        self.p.stdin.flush()
        reply = json.loads(self.p.stdout.readline())
        if reply.get("id") != self.seq or "error" in reply:
            raise RuntimeError(reply)
        return reply["result"]

    def call(self, tool, **args):
        result = self.rpc("tools/call", dict(name=tool, arguments=dict(project=self.project.name, **args)))
        if result["isError"]:
            raise RuntimeError(tool, result["structuredContent"])
        if tool == "world_capture":
            return base64.b64decode(result["content"][1]["data"])
        return result["structuredContent"]

    def edit(self, *ops):
        done = self.call("world_edit", **self.version, operations=ops)
        self.version["base_generation"] = done["generation"]
        return done["ids"]

    def setup(self):
        self.call("project_create")
        path = self.project / "imports" / "rod.glb"
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(rod())
        probe = self.call("asset_import", path="imports/rod.glb", name="Rod")
        world = self.call("world_create", name="Contact")
        self.version = dict(world_id=world["world_id"], base_generation=world["generation"])
        ids = self.edit(dict(op="place", asset_id=probe["asset_id"]),
                        dict(op="set_terrain", terrain=TERRAIN),
                        *(dict(op="set_camera", location=eye, name=name, look_at=LOOK, **LENS)
                          for name, eye in EYES.items()),
                        dict(op="set_environment", environment=LIGHT))
        self.probe = ids[0]
        self.views = dict(zip(EYES, ids[2:4], strict=True))
        self.edit(dict(op="update", node_id=self.probe, keyframes=KEYS))

    def contact(self, fps, **extra):
        return self.call("world_contact", **self.version, node_id=self.probe,
                         plane_y_m=0, start=0, end=2, fps=fps, **extra)

    def undo(self):
        self.version["base_generation"] = self.call("world_undo", **self.version)["generation"]

    def inspect(self):
        return self.call("world_inspect", world_id=self.version["world_id"], include_keyframes=True)

    def still(self, label, view, t):
        png = self.call("world_capture", **self.version, camera_id=self.views[view], time=t, **SIZE)
        (self.root / f"{label}-{view}.png").write_bytes(png)
        return hashlib.sha256(png).hexdigest()

    def movie(self, view, fps):
        cam, world = self.views[view], self.version["world_id"]
        job = self.call("world_movie", world_id=world, camera_id=cam, fps=fps, start=0, end=2,
                        wait_seconds=50, **SIZE)
        while job["status"] in ("queued", "running"):
            job = self.call("job_status", job_id=job["id"], wait_seconds=50)
        if job["status"] != "succeeded":
            raise RuntimeError(job)
        result = job["result"]
        expected = dict(world_id=world, generation=self.version["base_generation"], fps=fps,
                        start=0, frames=2 * fps, camera_id=cam, seconds=2, **SIZE)
        if any(result[k] != v for k, v in expected.items()):
            raise RuntimeError("Unexpected shot", expected, result)
        print(view, result["render_ms"], result["encode_ms"], flush=True)
        return result

    def bake(self, depth, particles, preset="snow"):
        self.edit(dict(op="bake_contact", node_id=self.probe, start=0, end=2, fps=30,
                       plane_y_m=0, slope_x=SLOPE, slope_z=0, pin=True, depth_m=depth,
                       radius_m=.14, particles=particles, seed=123, wind_m_s=[1, 0, 0], preset=preset))

    def dusk(self):
        """Second shot on the same terrain. The rescue case has authored motion."""
        def primitive(name, shape, **args):
            return self.call("mesh_create_primitive", name=name, primitive=shape, **args)["asset_id"]
        tree = primitive("Fir", dict(shape="conifer", height=1.9, seed=3, snow=.76))
        box = dict(shape="box", size=[1, 1, 1])
        body = primitive("Case", box, material=dict(base_color=[.9, .154, .013, 1], roughness=.42))
        trim = primitive("Trim", box, material=dict(base_color=[.016, .024, .032, 1], roughness=.55))
        evening = dict(sun_elevation_deg=9, sun_azimuth_deg=-65, haze=dict(visibility_km=.065))
        scene = [dict(op="place", asset_id=tree, location=[x, x * SLOPE, z], scale=[s] * 3)
                 for x, z, s in [(-1.5, -2, .9), (-.7, -3, 1), (.45, -2.4, .78), (1.5, -1.6, .63)]]
        cam = dict(op="set_camera", name="Dusk", location=[.45, .52, 1.8],
                   look_at=[0, .2, 0], focal_length_mm=38, exposure_ev=2.6,
                   keyframes=[dict(time=t, location=[.35 + x, .49 + x * SLOPE, 1.8],
                                   look_at=[x, .2 + x * SLOPE, 0]) for t, x in [(0, .12), (2, -.16)]])
        case, self.views["dusk"], _, _, *trees = self.edit(
            dict(op="group", name="Cargo"), cam, dict(op="set_environment", environment=evening),
            WEATHER, *scene)
        keys = [dict(time=t, location=[x, x * SLOPE, .19],
                     rotation_deg=[0, 0, math.degrees(math.atan(SLOPE))])
                for t, x in [(0, .46), (2, -.54)]]
        parts = [(body, [0, .081, 0], [.32, .16, .22]), (trim, [0, .116, 0], [.324, .01, .225]),
                 (trim, [0, .17, 0], [.093, .02, .038])]
        parts.extend((trim, [x, .082, 0], [.024, .164, .23]) for x in [-.1, .1])
        self.edit(dict(op="update", node_id=case, keyframes=keys),
                  *(dict(op="set_usage", node_id=i, role="foliage", partial=False, baked_light=False) for i in trees),
                  *(dict(op="place", asset_id=a, parent=case, location=p, scale=s) for a, p, s in parts))
        self.edit(dict(op="use_camera", camera_id=self.views["dusk"]))


def frames(project, shot):
    """The caller zips these frames with the trial clock using strict=True."""
    path = project / shot["path"]
    if shot["format"] == "png_sequence":
        for i in range(shot["frames"]):
            yield Image.open(path.with_name(f"frame-{i:05}.png")).convert("RGB")
        return
    if hashlib.sha256(path.read_bytes()).hexdigest() != shot["sha256"]:
        raise RuntimeError("Movie digest mismatch")
    with av.open(str(path)) as source:
        for i, frame in enumerate(source.decode(video=0)):
            if frame.pts * frame.time_base != Fraction(i, shot["fps"]):
                raise RuntimeError("Off-clock sample", i)
            yield frame.to_image()


def save(root, name, values):
    (root / f"{name}.json").write_text(json.dumps(values, indent=2), encoding="utf-8")


def project(view, point):
    direction = np.subtract(LOOK, EYES[view])
    direction /= np.linalg.norm(direction)
    right = np.cross(direction, [0, 1, 0])
    right /= np.linalg.norm(right)
    up = np.cross(right, direction)
    delta = np.subtract(point, EYES[view])
    scale = SIZE["height"] * LENS["focal_length_mm"] / LENS["sensor_height_mm"] / (direction @ delta)
    return np.rint([SIZE["width"] / 2 + scale * (right @ delta),
                    SIZE["height"] / 2 - scale * (up @ delta)]).astype(int)


def review(root, shots):
    """Pre-decode every source, then compare with world-space measurements."""
    stats = {}
    for name, views in shots.items():
        stats[name] = {}
        for view, shot in views.items():
            changes, prev = [], None
            for i, frame in zip(range(shot["frames"]), frames(root / "Probe", shot), strict=True):
                pixels = np.asarray(frame, dtype=np.int16)
                if prev is not None:
                    changes.append(float(np.abs(pixels - prev).mean()))
                prev = pixels
                if view == "dusk" and i in (0, 12, 30, 59):
                    frame.save(root / f"dusk-{i}.png")
            stats[name][view] = dict(rgb_steps=changes, largest_at=int(np.argmax(changes)) + 1)
    save(root, "temporal", stats)
    compare_stills(root)
    font = ImageFont.truetype("meiryo.ttc", 19)
    title = ImageFont.truetype("meiryob.ttc", 21)
    names = {"raw-30": "入力", "pin": "支点固定", "dent": "固定 ＋ 変形", "snow": "固定 ＋ 変形 ＋ 飛雪"}
    traces = {key: json.loads((root / f"{key}.json").read_text())["trace"] for key in names}
    with av.open(str(root / "compare.mp4"), "w") as output:
        stream = output.add_stream("libx264", rate=30)
        stream.cctx.width, stream.cctx.height, stream.cctx.pix_fmt = 1280, 1000, "yuv420p"
        stream.cctx.options = {"crf": "16", "preset": "fast", "threads": "3"}
        for top, bottom in (("raw-30", "pin"), ("dent", "snow")):
            sources = [frames(root / "Probe", shots[key][view]) for key in (top, bottom) for view in EYES]
            for i, *panels in zip(range(60), *sources, strict=True):
                canvas = Image.new("RGB", (1280, 1000), "#112333")
                draw = ImageDraw.Draw(canvas)
                draw.text((18, 8), "界   /   斜面 25 %      正面  +Z", "#eaf5fd", font=title)
                draw.text((656, 8), "側面  −X", "#eaf5fd", font=title)
                draw.text((1260, 8), f"¼ 速      {i:02} / 59      {i / 30:05.3f} 秒", "#a0d8ed", font=font, anchor="ra")
                for row, key in enumerate((top, bottom)):
                    sample = traces[key][i]
                    y = 46 + 478 * row
                    for col, view in enumerate(EYES):
                        canvas.paste(panels[row * 2 + col], (640 * col, y))
                        x, v = project(view, sample["point_m"]) + [640 * col, y]
                        for deg in range(0, 360, 90):
                            draw.arc((x-19, v-19, x+19, v+19), deg+17, deg+73, "#00506d", width=3)
                            draw.arc((x-16, v-16, x+16, v+16), deg+17, deg+73, "#d8f8ff", width=1)
                    drift = sample["drift_m"]
                    value = "対象外" if drift is None else f"{1000 * drift:.2f} mm"
                    draw.text((18, y+439), names[key], "#80edca", font=title)
                    draw.text((366, y+440), f'変形前の面から  {sample["gap_m"] * 1000:+z.2f} mm', "white", font=font)
                    draw.text((782, y+440), f"面内の変位  {value}", "white", font=font)
                    draw.text((1260, y+440), "円は先端の投影位置", "#a0d8ed", font=font, anchor="ra")
                if i in (12, 30, 40):
                    canvas.save(root / f"{top}-pair-{i}.png")
                for _ in range(4):
                    output.mux(stream.encode(av.VideoFrame.from_image(canvas)))
        output.mux(stream.encode())
    with av.open(str(root / "compare.mp4")) as movie:
        for i, f in zip(range(480), movie.decode(video=0), strict=True):
            if f.pts * f.time_base != Fraction(i, 30):
                raise RuntimeError("Off-clock comparison", i)
    exposure_trial(root, shots["raw-60"], traces["raw-30"], font)


def exposure_trial(root, shots, trace, font):
    """Diagnostic replay only. This estimates exposure from display RGB, after tone mapping."""
    rgb = (np.arange(256, dtype=np.float32) / 255) ** 2.2
    encode = np.rint(255 * np.linspace(0, 1, 65536) ** (1 / 2.2)).astype(np.uint8)
    metrics = {view: [] for view in EYES}
    inputs = {v: iter(frames(root / "Probe", shots[v])) for v in EYES}
    previous = {}
    with av.open(str(root / "exposure.mp4"), "w") as output:
        stream = output.add_stream("libx264", rate=30)
        ctx = stream.cctx
        ctx.width, ctx.height, ctx.pix_fmt = 1280, 960, "yuv420p"
        ctx.options = {"crf": "16", "preset": "fast", "threads": "3"}
        for i, sample in enumerate(trace):
            canvas = Image.new("RGB", (1280, 960), "#112333")
            draw = ImageDraw.Draw(canvas)
            draw.text((18, 10), f"瞬間の標本     正面 ＋ 側面      {i / 30:05.3f} 秒", "#eaf5fd", font=font)
            draw.text((18, 490), "前後を含む 3 標本の加重平均     中心から ±1/60 秒      ¼ 速", "#80edca", font=font)
            for col, view in enumerate(EYES):
                current = np.asarray(next(inputs[view]))
                following = np.asarray(next(inputs[view]))
                last, prior = previous.get(view, (current, current))
                energy = (rgb[prior] + 2 * rgb[current] + rgb[following]) * .25
                filtered = encode[np.rint(energy * 65535).astype(np.uint16)]
                canvas.paste(Image.fromarray(current), (640 * col, 48))
                canvas.paste(Image.fromarray(filtered), (640 * col, 528))
                # The two injected errors are measured separately and never encoded.
                x, y = project(view, sample["point_m"])
                roi = np.s_[y-16:y+16, x-16:x+16]
                patch = current[roi].astype(np.int16)
                lag = np.abs(patch - last[roi])
                missing = patch.copy()
                if i == 40:
                    missing[8:24, 8:24] = 0
                metrics[view].append(dict(lag_1=float(lag.mean()), loss=float(np.abs(patch-missing).mean()),
                                          exposure=float(np.abs(patch-filtered[roi]).mean())))
                previous[view] = current, following
            if i == 20:
                canvas.save(root / "exposure-20.png")
            for _ in range(4):
                output.mux(stream.encode(av.VideoFrame.from_image(canvas)))
        output.mux(stream.encode())
    save(root, "exposure", metrics)
    with av.open(str(root / "exposure.mp4")) as movie:
        for i, f in zip(range(240), movie.decode(video=0), strict=True):
            if f.pts * f.time_base != Fraction(i, 30):
                raise RuntimeError("Off-clock shutter trial", i)


def compare_stills(root):
    """Keep local changes visible even when the whole-image average is small."""
    pairs = [("v1", "v2", "front"), ("wind-0", "wind-6", "dusk"),
             ("wind-1", "precipitation", "dusk")]
    for view in EYES:
        pairs.extend((a, b, view) for a, b in [("pin", "dent"), ("dent", "snow"),
                                              ("snow", "rough"), ("snow", "light"), ("snow", "wind")])
    results = {}
    for a, b, view in pairs:
        def rgb(name):
            return np.asarray(Image.open(root / f"{name}-{view}.png").convert("RGB"), dtype=np.int16)
        error = np.abs(rgb(a) - rgb(b))
        changed = np.max(error, axis=2) >= 16
        results[f"{a}/{b}/{view}"] = dict(rgb_mae=float(error.mean()), pixels_16=int(changed.sum()))
    save(root, "still-deltas", results)


def measure(lab):
    flat = lab.contact(30)
    if flat != lab.contact(30, slope_x=0, slope_z=0, trace=False):
        raise ValueError("Flat regression")
    save(lab.root, "flat", flat)
    reports = {}
    for fps in (24, 30, 60):
        r = lab.contact(fps, **PLANE)
        times = np.arange(fps * 2) / fps
        keys = np.asarray([k["location"] for k in KEYS])
        points = np.stack([np.interp(times, [k["time"] for k in KEYS], v) for v in keys.T], axis=1)
        gap = (points[:, 1] - points[:, 0] * SLOPE) / N
        samples = r["trace"]
        np.testing.assert_allclose([s["time_s"] for s in samples], times, atol=1e-6, rtol=0)
        np.testing.assert_allclose([s["point_m"] for s in samples], points, atol=1e-6, rtol=0)
        np.testing.assert_allclose([s["gap_m"] for s in samples], gap, atol=1e-6, rtol=0)
        np.testing.assert_allclose([r["min_gap_m"], r["drift_m"], r["drift_at_s"]],
                                   [-.03, math.dist(A, B), 1], atol=1e-6, rtol=0)
        if (r["contact_frames"], r["penetrating_frames"]) != (2 * fps // 3 + 2, 2 * fps // 3 - 1):
            raise ValueError("Unexpected contact count", fps)
        reports[fps] = r
        save(lab.root, f"raw-{fps}", r)
    return reports


@contextmanager
def session(cli, root):
    with subprocess.Popen([cli, "--workspace", root, "mcp"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, encoding="utf-8") as proc:
        yield Lab(proc, root)


def run(cli, root, mode):
    with session(cli, root) as lab:
        lab.setup()
        if mode == "flat":
            print(lab.contact(30))
            return
        if mode == "film":
            lab.still("v1", "front", 1/3)
        lab.edit(dict(op="set_terrain", terrain=dict(TERRAIN, generator=2)))
        raw = measure(lab)
        if mode == "measure":
            return
        lab.still("v2", "front", 1/3)
        save(root, "run", dict(cli_sha256=hashlib.sha256(cli.read_bytes()).hexdigest(),
                               server=lab.info["serverInfo"], views=lab.views, version=lab.version))
        shots = {}
        for fps in (24, 30, 60):
            shots[f"raw-{fps}"] = {v: lab.movie(v, fps) for v in EYES}
            save(root, "shots", shots)
        for label, depth, count in [("pin", 0, 0), ("dent", .03, 0), ("snow", .03, 48)]:
            lab.bake(depth, count)
            report = lab.contact(30, **PLANE)
            save(root, label, report)
            locked = [s["point_m"] for s in report["trace"][10:51]]
            np.testing.assert_allclose(np.array(locked) - A, [[0, -depth * N, 0]] * 41, atol=1e-6, rtol=0)
            # The tangential release must not carry the pit's depth beyond the last planted frame.
            np.testing.assert_allclose([s["gap_m"] for s in report["trace"][51:]],
                                       [s["gap_m"] for s in raw[30]["trace"][51:]], atol=1e-6, rtol=0)
            if not depth and (report["penetrating_frames"] or report["drift_m"] > 1e-6):
                raise ValueError("Pin failed")
            for view in EYES:
                lab.still(label, view, .4)
            shots[label] = {v: lab.movie(v, 30) for v in EYES}
            save(root, "shots", shots)
            if label != "snow":
                lab.undo()
                if lab.contact(30, **PLANE)["trace"] != raw[30]["trace"]:
                    raise ValueError("Undo changed trace")
        for label, op in [
            ("rough", dict(op="update", node_id=lab.probe,
                          materials=[dict(name="steel", base_color=[.32, .35, .4, 1], metallic=.86, roughness=.85)])),
            ("light", dict(op="set_environment", environment=dict(sun_azimuth_deg=125))),
            ("wind", dict(WEATHER, wind_m_s=[-6, 0, 0], snowfall=0, temperature_c=0)),
        ]:
            lab.edit(op)
            for view in EYES:
                lab.still(label, view, .4)
            lab.undo()
        lab.dusk()
        for x in [0, 1, 6]:
            lab.edit(dict(WEATHER, wind_m_s=[x, 0, 0], snowfall=0))
            lab.still(f"wind-{x}", "dusk", 1.2)
            lab.undo()
        lab.still("precipitation", "dusk", 1.2)
        shots["dusk"] = {"dusk": lab.movie("dusk", 30)}
        save(root, "shots", shots)
        dusk = lab.still("before", "dusk", .4)
        state = lab.inspect()
        save(root, "state", state)
        if len(state["impacts"]) != 1 or len(state["usage"]) != 4 or state["weather"]["snowfall"] != 100:
            raise ValueError("Weather history changed")
        print("MCP server peak RSS (MiB)", psutil.Process(lab.p.pid).memory_info().peak_wset / 2**20)
    with session(cli, root) as reopened:
        reopened.version = lab.version
        reopened.views = lab.views
        if state != reopened.inspect() or dusk != reopened.still("after", "dusk", .4):
            raise ValueError("State or pixels changed across sessions")
        print("Reopened", dusk)
    review(root, shots)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--mode", choices=["flat", "measure", "film"], default="film")
    opt = parser.parse_args()
    root = opt.out.resolve()
    root.mkdir(parents=True, exist_ok=False)
    run(opt.cli.resolve(), root, opt.mode)
