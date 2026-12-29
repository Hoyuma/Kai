"""KAI-SM02-C. Recover launch identities in a private, synthetic v2 strip.

The test is deliberately limited to one impact on flat ground at the origin.
Each match must be unique in the current sample, regardless of array order.
"""
import hashlib
import json
import math
from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "adapters" / "unreal"))
from kai_import import check_path, load_exchange, require

COUNT, FPS, EPS = 32, 24, .001


def uniforms(seed):
    """Sequence for kai-geom::noise::Rng. Advance even when a grain has died."""
    def mix(h):
        h = ((h ^ (h >> 16)) * 0x85ebca6b) & 0xffffffff
        h = ((h ^ (h >> 13)) * 0xc2b2ae35) & 0xffffffff
        return h ^ (h >> 16)
    key = mix(seed ^ 0x5bd1e995)
    for i in range(1, 10000):
        yield (mix(key ^ ((i * 0x9e3779b9) & 0xffffffff)) >> 8) / (1 << 24)


def predict(event, weather, time):
    """UE xyz and diameter (cm), keyed by launch ordinal in the pinned event."""
    age = time - event["time_s"]
    if not 0 <= age < 2:
        return {}
    wind = weather["wind_m_s"][0]
    rng = uniforms(event["seed"])
    speed = min(6., 1.7 * event["speed_m_s"])
    expected = {}
    for slot in range(event["particles"]):
        while True:
            x, y = 2 * next(rng) - 1, 2 * next(rng) - 1
            length = math.hypot(x, y)
            if .1 <= length <= 1:
                break
        a, b, c, d = (next(rng) for _ in range(4))
        if event["preset"] == "powder":
            scale = .28 + 1.15 * a ** 2
            radius, tau, spread, up, side = .002 * scale, .16 * scale, .2 * b, .2 + 1.15 * c, 1.15 * d
        else:
            radius, tau = .004 * (.35 + 1.1 * a), .22
            spread, up, side = .25 * b, .45 + .75 * c, .35 + .75 * d
        launch = -tau * math.expm1(-age / tau)
        carry = age - launch
        height = speed * up * launch - weather["gravity_m_s2"] * tau * carry
        if age > 0 and height <= 0:
            continue
        radial = (event["radius_m"] * spread + speed * side * launch) / length
        expected[slot] = (100*y*radial, 100*(x*radial + carry*wind), 100*(height + radius), 200*radius)
    return expected


def error(a, b):
    diffs = [abs(x-y) for x, y in zip(a, b, strict=True)]
    require(all(math.isfinite(x) for x in diffs), "Nonfinite component")
    return max(diffs)


def match(predicted, readings):
    """Reject missing, extra or ambiguous IDs. No greedy nearest-neighbour tie break.

    >>> match({7:(2,), 9:(3,)}, [(3,), (2,)])[0]
    {9: (3,), 7: (2,)}
    >>> match({7:(2,), 9:(3,)}, [(3,), (3,)])
    Traceback (most recent call last):
    ...
    RuntimeError: Duplicate ID
    >>> match({7:(2,), 9:(2.0001,)}, [(2,), (2.0001,)])
    Traceback (most recent call last):
    ...
    RuntimeError: No unique match
    >>> match({7:(2,)}, [])
    Traceback (most recent call last):
    ...
    RuntimeError: Missing grain
    >>> match({7:(2,)}, [(2.002,)])
    Traceback (most recent call last):
    ...
    RuntimeError: No unique match
    """
    actual, largest = {}, 0.
    for p in readings:
        candidates = [k for k, v in predicted.items() if error(v, p) <= EPS]
        require(len(candidates) == 1, "No unique match")
        k = candidates[0]
        require(k not in actual, "Duplicate ID")
        actual[k] = p
        largest = max(largest, error(predicted[k], p))
    require(actual.keys() == predicted.keys(), "Missing grain")
    return actual, largest


def cm(p):
    x, y, z = p
    return -100*z, 100*x, 100*y


def geometry(doc, data, mesh):
    """Internal exporter layout only. Read all indexed positions and faces."""
    def unpack(i, component, kind, fmt):
        a = doc["accessors"][i]
        v = doc["bufferViews"][a["bufferView"]]
        require((a["componentType"], a["type"]) == (component, kind)
                and not a.get("byteOffset") and "sparse" not in a
                and not v.get("byteStride") and v["buffer"] == 0
                and 0 < a["count"] <= 100000 and v["byteLength"] == a["count"]*struct.calcsize(fmt),
                "Unsupported accessor")
        start = v.get("byteOffset", 0)
        end = start + v["byteLength"]
        require(0 <= start < end <= len(data), "Invalid bounds")
        return struct.iter_unpack(fmt, data[start:end])
    parts = []
    for p in doc["meshes"][mesh]["primitives"]:
        xyz = [cm(v) for v in unpack(p["attributes"]["POSITION"], 5126, "VEC3", "<3f")]
        idx = [v for v, in unpack(p["indices"], 5125, "SCALAR", "<I")]
        require(p["mode"] == 4 and len(idx) % 3 == 0 and max(idx) < len(xyz)
                and all(abs(x) <= 1000 for a in xyz for x in a), "Invalid triangles")
        parts.append((xyz, idx))
    require(0 < len(parts) <= 4, "Unexpected sections")
    return parts


def verify_land(land, event, active):
    depth = 100*event["depth_m"] if active else 0
    changed = 0
    heights = []
    for vertices, _ in land:
        for x, y, z in vertices:
            q = (x*x+y*y) / (100*event["radius_m"])**2
            t = (q-.36)/.64
            shape = -(1-q/.36)**2 if q < .36 else (.08*(4*t*(1-t))**2 if q < 1 else 0.)
            require(abs(z - depth*shape) <= EPS, "Invalid terrain displacement")
            changed += z != 0
            heights.append(z)
    require(abs(min(heights) + depth) <= EPS, "Contact centre missing")
    return changed


def check_clock(i, time, first, pin):
    """
    >>> check_clock(1, 0., {}, {})
    Traceback (most recent call last):
    ...
    RuntimeError: Off-clock sample
    >>> check_clock(0, 0., {"head":1}, {"head":2})
    Traceback (most recent call last):
    ...
    RuntimeError: Pinned values changed
    """
    require(abs(time - i/FPS) < 1e-7, "Off-clock sample")
    require(first == pin, "Pinned values changed")


def check_source(node, snapshot, impact, contact):
    """Tie the inspected model to both measurements and the exported event.

    >>> node = dict(id="tool", asset="model", revision="r1")
    >>> snap = dict(node_id="tool", asset_id="model", revision_id="r1")
    >>> hit = dict(input=dict(node_id="tool"), revision_id="r1")
    >>> contact = dict(node_id="tool", revision_id="r1")
    >>> check_source(node, snap, hit, contact)
    >>> check_source(node, dict(snap, revision_id="r2"), hit, contact)
    Traceback (most recent call last):
    ...
    RuntimeError: Different contact source
    >>> check_source(node, dict(snap, asset_id="other"), hit, contact)
    Traceback (most recent call last):
    ...
    RuntimeError: Different contact source
    >>> check_source(node, snap, hit, dict(contact, node_id="other"))
    Traceback (most recent call last):
    ...
    RuntimeError: Different contact source
    >>> check_source(node, snap, dict(hit, revision_id="r2"), contact)
    Traceback (most recent call last):
    ...
    RuntimeError: Different contact source
    """
    require(node["id"] == snapshot["node_id"] == impact["input"]["node_id"] == contact["node_id"]
            and node["revision"] == snapshot["revision_id"] == impact["revision_id"] == contact["revision_id"]
            and node["asset"] == snapshot["asset_id"]
            and all(node[k] for k in ("id", "revision", "asset")), "Different contact source")


def sample(root, transfer, i, strip, first):
    glb, m = load_exchange(root/"Probe"/"exports"/("unreal-"+transfer)/"manifest.json", transfer)
    fx = m["effects"]
    pin = {k: m[k] for k in ("project_id", "world_id", "generation", "head", "nodes", "terrain",
                             "environment", "cameras", "active_camera")}
    pin.update({k: fx[k] for k in ("weather", "impacts")})
    check_clock(i, m["time"], pin if first is None else first, pin)
    state = strip["state"]
    contact = strip["contact"]
    require(all(state[k] == pin[k] for k in ("world_id", "generation", "impacts", "weather",
                                             "terrain", "environment", "active_camera"))
            and contact["generation"] == pin["generation"] and contact["frames"] == COUNT,
            "Different MCP snapshot")
    require(m["format"] == "kai.unreal.v2" and len(m["nodes"]) == len(state["nodes"]) == len(fx["impacts"]) == 1
            and not any(state[k] for k in ("roads", "scatters", "lights", "usage", "bodies", "warnings"))
            and not (m["roads"] or m["scatters"] or m["lights"] or fx["usage"] or fx["bodies"])
            and m["terrain"]["relief"]["kind"] == "flat", "Unsupported scene")
    check_source(m["nodes"][0], state["nodes"][0], fx["impacts"][0], contact)
    e, w = fx["impacts"][0]["event"], fx["weather"]
    require(e["preset"] in ("snow", "powder") and e["normal"] == [0, 1, 0]
            and e["point_m"] == e["wind_m_s"] == [0, 0, 0] and 0 < e["depth_m"] <= .2
            and e["time_s"] == .25 and e["speed_m_s"] == 1 and e["particles"] == 48
            and w["snowfall"] == 0 and w["wind_m_s"][1:] == [0, 0], "Unsupported event")
    raw = glb.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == m["glb_sha256"], "Changed GLB")
    n = struct.unpack_from("<I", raw, 12)[0]
    doc, data = json.loads(raw[20:20+n]), memoryview(raw)[28+n:]
    meshes, grains = {}, []
    for target, node in zip(m["actors"], doc["nodes"], strict=True):
        if "camera" in node:
            continue
        require(node["rotation"] == [0, 0, 0, 1] and not ("matrix" in node or "children" in node),
                "Unexpected rotation or hierarchy")
        pos = cm(node["translation"])
        require(error(pos, target["origin_cm"]) <= EPS, "GLB origin")
        if target["owner"] == "@grain":
            d = 200*node["scale"][0]
            require(0 < d < 2 and error((d,)*3, target["size_cm"]) <= EPS
                    and error([200*v for v in node["scale"]], (d,)*3) <= EPS, "Grain diameter")
            grains.append((*pos, d))
        else:
            key = target["owner"]
            require(key not in meshes and node["scale"] == [1, 1, 1], "Unexpected actor")
            meshes[key] = pos, geometry(doc, data, node["mesh"])
    origin, land = meshes[""]
    tip, rod = meshes[m["nodes"][0]["id"]]
    require(len(meshes) == 2 and origin == (0, 0, 0), "Unexpected actors")
    active = m["time"] >= e["time_s"]
    # load_exchange already checks the clock, limits, probe and manifest actor count.
    # Cross-check against the actual GLB nodes rather than trusting the count alone.
    require(fx["grains"] == len(grains), "GLB grain count")
    if active:
        require(error(fx["probe"]["after_cm"], (0, 0, -100*e["depth_m"])) <= EPS
                and error(fx["probe"]["before_cm"], origin) <= EPS, "Probe mismatch")
    moved = verify_land(land, e, active)
    trace = strip["contact"]["trace"][i]
    require(abs(trace["time_s"] - m["time"]) < 1e-7 and error(cm(trace["point_m"]), tip) <= EPS
            and abs(100*trace["surface_gap_y_m"] - tip[2] - active*100*e["depth_m"]) <= EPS,
            "Contact and mesh disagree")
    actual, delta = match(predict(e, w, m["time"]), grains)
    record = dict(i=i, time=m["time"], grains=actual, max_cm=delta, moved=moved,
                  tip_cm=tip, glb_bytes=len(raw), gap_mm=trace["surface_gap_y_m"]*1000)
    return pin, record, land, rod


def run(path, digest, callback=None):
    check_path(path)
    require(path.name == "strip.json" and path.stat().st_size <= 1 << 20, "Invalid strip")
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == digest, "Strip hash mismatch")
    strip = json.loads(data)
    ids = strip["transfers"]
    require(len(ids) == len(set(ids)) == COUNT and len(strip["contact"]["trace"]) == COUNT,
            "Incomplete strip")
    pin, rows, lands, tool = None, [], {}, None
    for i, transfer in enumerate(ids):
        pin, row, land, rod = sample(path.parent, transfer, i, strip, pin)
        key = i >= 6
        require(lands.setdefault(key, land) == land and (tool is None or rod == tool),
                "Unexpected shape change")
        tool = rod
        if callback:
            row["readback_cm"] = callback(row, land, rod)
        rows.append(row)
    require(lands[False] != lands[True] and len(rows[6]["grains"]) == 48 and not rows[-1]["grains"],
            "Incomplete motion")
    deaths = {}
    for slot in range(48):
        live = [r["i"] for r in rows if slot in r["grains"]]
        require(live == list(range(6, live[-1]+1)), "Discontinuous life")
        deaths[slot] = live[-1]+1
    return dict(strip_sha256=digest, fps=FPS, first_absent=deaths, pin=pin, rows=rows)


if __name__ == "__main__":
    path = Path(sys.argv[1]).absolute()
    check_path(path)
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    report = run(path, digest)
    with path.with_name("checked.json").open("x", encoding="utf-8") as out:
        json.dump(report, out, allow_nan=False)
    print(digest, [len(r["grains"]) for r in report["rows"]])
