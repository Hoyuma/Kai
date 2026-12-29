"""Import a Kai export into a new map in a dedicated Unreal Editor project.

Run this trusted file with -ExecutePythonScript. Never run scripts from a scene.
See docs/research/unreal-exchange.md. The source project is not edited.
"""

import hashlib
import json
import math
import os
from pathlib import Path
import re
import stat
import struct


MAX_ACTORS = 60_000
MAX_REPORT_BYTES = 16 << 20


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def check_path(path):
    r"""Reject UNC and device paths before resolve/stat can touch the network.

    >>> check_path(Path(r"\\server\share\manifest.json"))
    Traceback (most recent call last):
    ...
    RuntimeError: UNC and device paths are not allowed
    >>> check_path(Path(r"\\?\C:\work\manifest.json"))
    Traceback (most recent call last):
    ...
    RuntimeError: UNC and device paths are not allowed
    """
    require(not str(path).replace("/", "\\").startswith("\\\\"), "UNC and device paths are not allowed")
    require(path.is_absolute() and ".." not in path.parts, "Expected an absolute local path")
    # resolve() alone would follow an intermediate junction before detecting it.
    for part in [*reversed(path.parents), path]:
        attrs = getattr(part.lstat(), "st_file_attributes", 0)
        require(not (attrs & stat.FILE_ATTRIBUTE_REPARSE_POINT) and not part.is_symlink(),
                "Linked paths are not allowed")
    require(path.resolve(strict=True) == path, "Use a local directory without links")


def load_exchange(manifest, transfer):
    require(re.fullmatch(r"[0-9a-f]{64}", transfer), "Invalid transfer ID")
    require(manifest.is_absolute() and manifest.name == "manifest.json"
            and manifest.parent.name == "unreal-" + transfer, "Unexpected manifest path")
    check_path(manifest)
    glb = manifest.with_name("scene.glb")
    check_path(glb)
    with manifest.open("rb") as stream:
        data = stream.read((32 << 20) + 1)
    require(len(data) <= 32 << 20 and hashlib.sha256(data).hexdigest() == transfer,
            "Manifest size or hash mismatch")
    m = json.loads(data)
    require(m["format"] in ("kai.unreal.v1", "kai.unreal.v2"), "Unsupported Kai version")
    size = glb.stat().st_size
    require(20 <= size <= 512 << 20, "GLB size")
    with glb.open("rb") as stream:
        header = stream.read(20)
        magic, version, length, count, kind = struct.unpack("<4sIII4s", header)
        require(magic == b"glTF" and version == 2 and length == size and kind == b"JSON"
                and count <= min(size - 20, 64 << 20), "GLB header")
        chunk = stream.read(count)
        digest = hashlib.sha256(header)
        digest.update(chunk)
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    require(digest.hexdigest() == m["glb_sha256"], "GLB hash mismatch")
    doc = json.loads(chunk)
    require(len(doc["buffers"]) == 1 and "uri" not in doc["buffers"][0]
            and all("bufferView" in img and "uri" not in img for img in doc.get("images", [])),
            "External GLB resources are not allowed")
    models = m["actors"]
    require(len(models) == len(doc["nodes"]) <= MAX_ACTORS and all(
        a["label"] == n["name"] and re.fullmatch(
            r"KaiCamera[0-9]{6}" if a["size_cm"] is None else r"KaiMesh[0-9]{6}", a["label"]
        ) for a, n in zip(models, doc["nodes"])
    ), "Invalid GLB node labels or actor count")
    check_cameras(m)
    check_sample(m)
    check_sequence(m)
    return glb, m


def check_sample(m):
    """A dynamic transfer can never silently take the static path.

    >>> m = dict(format="kai.unreal.v2", actors=[], nodes=[], time=0, effects=dict(usage={}, bodies={},
    ...     time_s=0, marks=0, probe=None, impacts=[], grains=0, snow_period_m=4,
    ...     weather=dict(seed=2, snowfall=1, wind_m_s=[0,0,0], gravity_m_s2=9.81,
    ...                  temperature_c=0), max_flight_s=2))
    >>> check_sample(m)
    >>> m["effects"]["grains"] = 1
    >>> check_sample(m)
    Traceback (most recent call last):
    ...
    RuntimeError: Missing grain actors
    >>> m["effects"]["impacts"] = [dict(input=dict(node_id="axe"), revision_id="r1", event={})]
    >>> check_sample(m)
    Traceback (most recent call last):
    ...
    RuntimeError: Missing contact source or revision
    >>> m["time"] = None
    >>> check_sample(m)
    Traceback (most recent call last):
    ...
    RuntimeError: Expected a single timed sample
    """
    if m["format"] == "kai.unreal.v1":
        require("effects" not in m, "Effects need the sample format")
        return
    fx = m["effects"]
    time = m.get("time")
    require(type(time) in (int, float) and 0 <= time <= 86400
            and time == fx["time_s"] and m.get("sequence") is None,
            "Expected a single timed sample")
    w = fx["weather"]
    require(fx["max_flight_s"] == 2 and fx["snow_period_m"] == 4
            and .1 <= w["gravity_m_s2"] <= 30 and -100 <= w["temperature_c"] <= 100
            and type(w["seed"]) is int and 0 <= w["seed"] < 2**32
            and len(w["wind_m_s"]) == 3 and all(abs(x) <= 30 for x in w["wind_m_s"])
            and 0 <= w["snowfall"] <= 256 and len(fx["impacts"]) <= 32, "Invalid weather or event list")
    pinned = {n["id"]: n.get("revision") for n in m["nodes"]}
    require(fx["usage"].keys() <= pinned.keys() and fx["bodies"].keys() <= pinned.keys(),
            "Missing effect owner")
    events = []
    for b in fx["impacts"]:
        source, e = b["input"], b["event"]
        require(b["revision_id"] and pinned.get(source["node_id"]) == b["revision_id"],
                "Missing contact source or revision")
        require(type(e["seed"]) is int and 0 <= e["seed"] < 2**32
                # Each new contact within one bake adds its ordinal, wrapping at u32.
                and type(source["seed"]) is int and 0 <= source["seed"] < 2**32
                and (e["seed"] - source["seed"]) % 2**32 < 32
                and e["particles"] == source["particles"]
                and e["preset"] == source["preset"] and e["wind_m_s"] == source["wind_m_s"],
                "Particle event differs from baked input")
        events.append(e)
    marks = sum(e["time_s"] <= time and e["depth_m"] > 0 for e in events)
    require(fx["marks"] == marks and (fx["probe"] is not None) == (marks > 0),
            "Invalid deformation history")
    if marks:
        p = fx["probe"]
        require(all(len(p[k]) == 3 and all(math.isfinite(x) for x in p[k])
                    for k in ("before_cm", "after_cm"))
                and p["after_cm"][2] < p["before_cm"][2]
                and sum(a["owner"] == "" for a in m["actors"]) == 1, "Missing terrain or probe")
    require(sum(a["owner"] == "@grain" for a in m["actors"]) == fx["grains"] <= 768,
            "Missing grain actors")


def sample_cut(m):
    """Create a single fixed verification cut, without sampling the source keys again."""
    for cam in m["camera_targets"]:
        a = m["actors"][cam["index"]]
        if a["owner"] == m["active_camera"]:
            pose = a["origin_cm"] + cam["forward"] + cam["up"] + [1, 1, 1]
            m["sequence"] = dict(frames=1, fps=24, camera_label=a["label"],
                                 tracks=[dict(label=a["label"], samples=[pose])])
            check_sequence(m)
            return
    raise RuntimeError("Select a camera for the sample preview")


def preserve_terrain(m, actors, folder, ue, *, verify=False):
    """Preserve the contact patch and the opening in the surrounding relief."""
    fx = m["effects"]
    labels = {}
    for a in m["actors"]:
        role = fx["usage"].get(a["owner"], {})
        if a["owner"] == "" or (role.get("partial") and role.get("role") == "backdrop"):
            labels[a["label"]] = a["owner"] == ""
    editor = ue.get_editor_subsystem(ue.StaticMeshEditorSubsystem)
    for actor in actors:
        label = actor.get_actor_label()
        if label not in labels:
            continue
        mesh = actor.get_component_by_class(ue.StaticMeshComponent).static_mesh
        require(mesh is not None and mesh.get_path_name().startswith(folder + "/"),
                "Terrain is not a newly imported asset")
        settings = editor.get_nanite_settings(mesh)
        ue.log(f"Kai {label} before verification: Nanite {settings.enabled}")
        if not labels[label] and os.environ.get("KAI_UNREAL_RELIEF")=="sunrise":
            require(len(m["nodes"])==72 and label in ("KaiMesh000001","KaiMesh000072"),
                    "Unexpected static relief")
            if not verify and not settings.enabled:
                settings.enabled = True
                editor.set_nanite_settings(mesh, settings, True)
            require(editor.get_nanite_settings(mesh).enabled, "Missing Nanite terrain")
            ue.log(f"Kai static ridge Nanite {label}")
            continue
        if verify:
            require(not settings.enabled, "Saved terrain simplification is active")
            continue
        if labels[label] and fx["marks"]:
            mesh.set_editor_property("allow_cpu_access", True)
        if settings.enabled:
            settings.enabled = False
            editor.set_nanite_settings(mesh, settings, True)
        require(not editor.get_nanite_settings(mesh).enabled, "Terrain simplification is still active")


def measure_effects(m, actors, rows, ue, *, saved=None):
    """A wind-only sample with no preview must reject a displaced saved tree.

    >>> tree = dict(index=0, label="KaiMesh000000", origin_cm=[1,2,3], size_cm=[4,5,6])
    >>> m = dict(actors=[dict(tree, owner="tree")], effects=dict(probe=None))
    >>> measure_effects(m, [], [dict(tree, origin_cm=[1,2,103])], None, saved=[tree])
    Traceback (most recent call last):
    ...
    RuntimeError: Saved placement changed: KaiMesh000000
    >>> measure_effects(m, [], [dict(tree, size_cm=[4,8,6])], None, saved=[tree])
    Traceback (most recent call last):
    ...
    RuntimeError: Saved placement changed: KaiMesh000000
    >>> measure_effects(m, [], [tree], None, saved=[])
    Traceback (most recent call last):
    ...
    RuntimeError: Missing original placement
    >>> from types import SimpleNamespace
    >>> measure_effects(m, [], [tree], SimpleNamespace(log=print), saved=[tree])
    Kai saved placements: max axis delta from manifest 0.0 cm
    """
    targets = m["actors"]
    require(len(rows) == len(targets), "Unmatched actors in timed sample")
    if saved is not None:
        require(len(saved) == len(rows), "Missing original placement")
        worst = 0.0
        for i, (row, original, target) in enumerate(zip(rows, saved, targets)):
            label = target["label"]
            require(original["index"] == row["index"] == i and original["label"] == row["label"] == label,
                    "Saved placement identity changed: " + label)
            for key in ("origin_cm", "size_cm"):
                if target[key] is None:
                    require(original[key] is None and row[key] is None, "Unexpected bounds: " + label)
                    continue
                require(len(original[key]) == len(row[key]) == len(target[key]) == 3
                        and all(abs(x-y) <= .01 for x, y in zip(row[key], original[key])),
                        "Saved placement changed: " + label)
                worst = max(worst, *(abs(x-y) for x, y in zip(row[key], target[key])))
        ue.log(f"Kai saved placements: max axis delta from manifest {worst} cm")
    for row in rows:
        target = targets[row["index"]]
        if target["owner"] == "@grain":
            for key in ("origin_cm", "size_cm"):
                require(max(abs(x-y) for x, y in zip(row[key], target[key])) <= .01,
                        "Grain transform mismatch: " + target["label"])
    probe = m["effects"]["probe"]
    if probe is None:
        return None
    label = next(a["label"] for a in targets if a["owner"] == "")
    actor = next(a for a in actors if a.get_actor_label() == label)
    return measure_surface(actor, probe, ue)


def measure_surface(actor, probe, ue):
    component = actor.get_component_by_class(ue.StaticMeshComponent)
    transform = component.get_world_transform()
    mesh = component.static_mesh
    target = ue.Vector(*probe["after_cm"])
    local = xyz(ue.MathLibrary.inverse_transform_location(transform, target))
    # LOD0 vertices referenced by triangles only. Never use the GLB as an observation.
    closest = None
    for i in range(mesh.get_num_sections(0)):
        points, indices, _, _, _ = ue.ProceduralMeshLibrary.get_section_from_static_mesh(mesh, 0, i)
        ue.log(f"Kai terrain LOD0: {len(points)} vertices, target {local}")
        for j in set(indices):
            point = points[j]
            if math.dist(xyz(point), local) <= .02:
                measured = xyz(ue.MathLibrary.transform_location(transform, point))
                delta = math.dist(measured, probe["after_cm"])
                if closest is None or delta < closest[0]:
                    closest = (delta, measured)
    require(closest is not None and closest[0] <= .01
            and closest[0] < .5 * math.dist(probe["before_cm"], probe["after_cm"]),
            "Deformed terrain vertex not found")
    ue.log(f"Kai terrain probe delta {closest[0]} cm")
    return closest[1]


def check_cameras(manifest):
    """Reject malformed pose data before creating the new level.

    >>> pose = dict(index=0, forward=[1,0,0], up=[0,0,1], sensor_height_mm=24, focal_length_mm=85)
    >>> m = dict(actors=[dict(size_cm=None, origin_cm=[10,0,0])], camera_targets=[pose])
    >>> check_cameras(m)
    >>> pose["up"] = [1,0,0]
    >>> check_cameras(m)
    Traceback (most recent call last):
    ...
    RuntimeError: Invalid camera basis
    """
    seen = set()
    targets = manifest.get("camera_targets", [])
    require(len(targets) <= 64, "Camera limit")
    for t in targets:
        i = t["index"]
        require(type(i) is int and 0 <= i < len(manifest["actors"]) and i not in seen,
                "Invalid camera index")
        seen.add(i)
        a = manifest["actors"][i]
        position = a["origin_cm"]
        require(a["size_cm"] is None and len(position) == 3 and all(abs(x) <= 1e12 for x in position),
                "Invalid camera location")
        f, u = t["forward"], t["up"]
        require(all(len(v) == 3 and abs(sum(x*x for x in v) - 1) < 1e-4 for v in (f, u))
                and abs(sum(x*y for x, y in zip(f, u))) < 1e-4, "Invalid camera basis")
        require(1 <= t["focal_length_mm"] <= 2000 and 1 <= t["sensor_height_mm"] <= 200,
                "Invalid camera lens")


def check_sequence(manifest):
    """Check every track before touching a level or creating any assets.

    >>> camera, mesh = "KaiCamera000004", "KaiMesh000000"
    >>> pose = [1, 2, 3, 1, 0, 0, 0, 0, 1, 1, 1, 1]
    >>> m = dict(actors=[dict(label=mesh, size_cm=[1]*3), dict(label=camera, size_cm=None)],
    ...          camera_targets=[dict(index=1)])
    >>> check_sequence(m)
    >>> m["sequence"] = None
    >>> check_sequence(m)
    >>> tracks = [dict(label=label, samples=[pose, pose]) for label in [camera, mesh]]
    >>> spec = dict(fps=30, frames=2, camera_label=camera, tracks=tracks)
    >>> check_sequence(dict(m, sequence=spec))
    >>> def rejected(**changes):
    ...     try:
    ...         check_sequence(dict(m, sequence=dict(spec, **changes)))
    ...     except RuntimeError:
    ...         return True
    ...     return False
    >>> all(rejected(**bad) for bad in [dict(fps=23), dict(fps=True), dict(frames=0),
    ...     dict(frames=3601), dict(frames=1), dict(camera_label=mesh), dict(tracks=[]),
    ...     dict(tracks=tracks[1:]), dict(tracks=tracks*2), dict(tracks=tracks*257),
    ...     dict(frames=3000, tracks=tracks*11), dict(tracks=[dict(tracks[0], label="other")])])
    True
    >>> all(rejected(fps=x) for x in (25, 48, 50))
    True
    >>> m["actors"].append(dict(label="KaiCamera000099", size_cm=None))
    >>> m["camera_targets"].append(dict(index=2))
    >>> rejected(tracks=tracks + [dict(tracks[0], label="KaiCamera000099")])
    True
    >>> all(rejected(tracks=[tracks[0], dict(label=mesh, samples=[pose, bad])]) for bad in
    ...     [pose[:11], [float("inf")] + pose[1:], [True] + pose[1:], pose[:-1]+[-1],
    ...      pose[:-1]+[0], pose[:-1]+[1e7], pose[:6]+[1,0,0]+pose[9:], pose[:3]+[2]+pose[4:]])
    True
    """
    spec = manifest.get("sequence")
    if spec is None:
        return
    require(isinstance(spec, dict), "Invalid sequence")
    fps, frames, tracks = spec.get("fps"), spec.get("frames"), spec.get("tracks")
    require(type(fps) is int and fps in (24, 30, 60)
            and type(frames) is int and 1 <= frames <= 3600, "Invalid sequence timing")
    require(isinstance(tracks, list) and 1 <= len(tracks) <= 512
            and len(tracks) * frames <= 60_000, "Invalid sequence size")
    actors = manifest["actors"]
    labels = {a["label"] for a in actors}
    cameras = {actors[t["index"]]["label"] for t in manifest.get("camera_targets", [])}
    active = spec.get("camera_label")
    require(len(labels) == len(actors) and isinstance(active, str) and active in cameras,
            "Invalid sequence camera or ambiguous actor labels")
    seen = set()
    for track in tracks:
        require(isinstance(track, dict), "Invalid track")
        label, samples = track.get("label"), track.get("samples")
        require(isinstance(label, str) and label in labels and label not in seen
                and (label.startswith("KaiMesh") or label == active), "Invalid track label")
        seen.add(label)
        require(isinstance(samples, list) and len(samples) == frames, "Wrong track length")
        for row in samples:
            require(isinstance(row, list) and len(row) == 12 and all(
                type(x) in (float, int) and abs(x) <= 1e12 and math.isfinite(x) for x in row
            ), "Invalid transform values")
            f, u = row[3:6], row[6:9]
            require(all(abs(sum(x*x for x in v) - 1) < 1e-4 for v in (f, u))
                    and abs(sum(x*y for x, y in zip(f, u))) < 1e-4, "Invalid transform basis")
            require(all(0 < x <= 1e6 for x in row[9:]), "Invalid transform scale")
    require(active in seen, "Missing camera track")


def xyz(point):
    return [point.x, point.y, point.z]


def measure(targets, actors, ue):
    """A named placeholder or an empty mesh is not a match.

    >>> from types import SimpleNamespace as Obj
    >>> ue = Obj(CameraComponent="camera", StaticMeshComponent="mesh")
    >>> cam = dict(label="KaiCamera000000", size_cm=None)
    >>> mesh = dict(label="KaiMesh000000", size_cm=[2, 4, 6])
    >>> point = Obj(x=1, y=2, z=3)
    >>> def actor(target, **components):
    ...     return Obj(get_actor_label=lambda: target["label"], get_component_by_class=components.get,
    ...                get_actor_location=lambda: point, get_actor_bounds=lambda _: (point, point))
    >>> measure([cam, mesh], [actor(cam), actor(mesh, mesh=Obj(static_mesh=None))], ue)
    []
    >>> valid = [actor(cam, camera=Obj()), actor(mesh, mesh=Obj(static_mesh=Obj()))]
    >>> [row["size_cm"] for row in measure([cam, mesh], valid, ue)]
    [None, [2.0, 4.0, 6.0]]
    >>> measure([cam, mesh], valid + valid, ue)
    []
    """
    # A pipeline may merge or rename actors. Never guess by proximity or order.
    by_label = {}
    for actor in actors:
        by_label.setdefault(actor.get_actor_label(), []).append(actor)
    rows = []
    for i, target in enumerate(targets):
        label = target["label"]
        matches = by_label.get(label, [])
        if len(matches) != 1:
            continue
        actor = matches[0]
        size = None
        camera = actor.get_component_by_class(ue.CameraComponent)
        if target["size_cm"] is None:
            if camera is None:
                continue
        else:
            mesh = actor.get_component_by_class(ue.StaticMeshComponent)
            if camera is not None or mesh is None or mesh.static_mesh is None:
                continue
            _, extent = actor.get_actor_bounds(False)
            size = [2.0 * v for v in xyz(extent)]
        rows.append(dict(index=i, label=label, origin_cm=xyz(actor.get_actor_location()), size_cm=size))
    return rows


def camera_reading(c, ue):
    """Read the component, including any offset from the imported actor.

    >>> from types import SimpleNamespace as Obj
    >>> p = Obj(x=1, y=0, z=0)
    >>> cam = Obj(get_world_location=lambda:p, get_forward_vector=lambda:p, get_up_vector=lambda:p,
    ...           field_of_view=90, aspect_ratio=2)
    >>> round(camera_reading(cam, Obj(CineCameraComponent=str))["vfov_deg"], 3)
    53.13
    """
    if isinstance(c, ue.CineCameraComponent):
        h, v = c.get_horizontal_field_of_view(), c.get_vertical_field_of_view()
    else:
        h = c.field_of_view
        v = math.degrees(2 * math.atan(math.tan(math.radians(h) / 2) / c.aspect_ratio))
    require(0 < h < 180 and 0 < v < 180, "Invalid measured camera FOV")
    return dict(origin_cm=xyz(c.get_world_location()), forward=xyz(c.get_forward_vector()),
                up=xyz(c.get_up_vector()), vfov_deg=v, hfov_deg=h)


def cine_cameras(manifest, imported, actors, ue):
    readings = []
    created = {}
    by_label = {}
    for actor in imported:
        label = actor.get_actor_label()
        if label.startswith("KaiCamera"):
            by_label.setdefault(label, []).append(actor)
    for t in manifest.get("camera_targets", []):
        i = t["index"]
        target = manifest["actors"][i]
        label = target["label"]
        matches = by_label.get(label, [])
        raw = matches[0].get_component_by_class(ue.CameraComponent) if len(matches) == 1 else None
        reading = camera_reading(raw, ue) if raw is not None else None
        pos = ue.Vector(*target["origin_cm"])
        rot = ue.MathLibrary.make_rot_from_xz(ue.Vector(*t["forward"]), ue.Vector(*t["up"]))
        actor = actors.spawn_actor_from_class(ue.CineCameraActor, pos, rot)
        require(actor is not None, "Cine camera spawn failed")
        actor.set_actor_label("KaiCine" + label[-6:])
        created[label] = actor
        c = actor.get_cine_camera_component()
        height, focal = t["sensor_height_mm"], t["focal_length_mm"]
        film = c.filmback
        film.sensor_height, film.sensor_width = height, height * 16 / 9
        c.set_editor_property("filmback", film)
        lens = c.lens_settings
        lens.min_focal_length = min(lens.min_focal_length, focal)
        lens.max_focal_length = max(lens.max_focal_length, focal)
        c.set_editor_property("lens_settings", lens)
        c.set_editor_property("current_focal_length", focal)
        c.set_constraint_aspect_ratio(True)
        require(math.isclose(c.current_focal_length, focal, rel_tol=1e-5)
                and math.isclose(c.filmback.sensor_height, height, rel_tol=1e-5),
                "Cine camera lens was clamped")
        readings.append({"index": i, "label": label, "import": reading, "cine": camera_reading(c, ue)})
    return readings, created


def encode_report(transfer, digest, rows, cameras=None, *, timed=False, probe=None, preview=False):
    """Leave room for six full-precision numbers per actor at the scene limit.

    >>> coords = [1.2345678901234567, -1.2345678901234567, 9.876543210987654]
    >>> rows = [dict(index=i, label=f"KaiMesh{i:06}", origin_cm=coords, size_cm=[abs(x) for x in coords])
    ...         for i in range(MAX_ACTORS)]
    >>> 8 << 20 < len(encode_report("a"*64, "b"*64, rows)) <= MAX_REPORT_BYTES
    True
    >>> encode_report("a"*64, "b"*64, rows + [rows[0]])
    Traceback (most recent call last):
    ...
    RuntimeError: Too many measurements
    """
    require(len(rows) <= MAX_ACTORS, "Too many measurements")
    report = dict(format="kai.unreal.result.v1", transfer_id=transfer, glb_sha256=digest, actors=rows)
    if timed:
        report.update(format="kai.unreal.result.v2", probe_cm=probe, preview_cut=preview)
    if cameras:
        report["cameras"] = cameras
    payload = json.dumps(report, allow_nan=False, separators=(",", ":")).encode("utf-8")
    require(len(payload) <= MAX_REPORT_BYTES, "Measurement report too large")
    return payload


def quarter_turn(x, y, z):
    """Rotate around the world up axis, without touching scales.

    >>> quarter_turn(300, 500, 100)
    (-500, 300, 100)
    >>> quarter_turn(400, 1100, 200)
    (-1100, 400, 200)
    """
    return -y, x, z


def orient_import(actors, ue):
    # UE 5.9 imports (+x,+z,+y). Turn the actual transforms, never the observations.
    if not ue.SystemLibrary.get_engine_version().startswith("5.9."):
        ue.log_warning("Uncalibrated Interchange version, measuring raw coordinates")
        return
    roots = [a for a in actors if a.get_attach_parent_actor() is None]
    for actor in roots:
        pos = ue.Vector(*quarter_turn(*xyz(actor.get_actor_location())))
        rot = actor.get_actor_rotation()
        rot.yaw += 90.0
        actor.set_actor_location_and_rotation(pos, rot, False, True)


def bind_targets(spec, imported, cine, ue):
    """Only bind exact matches from this import and the independent cameras."""
    targets = dict(cine)
    wanted = {track["label"] for track in spec["tracks"]} - set(cine)
    for actor in imported:
        label = actor.get_actor_label()
        if label not in wanted:
            continue
        mesh = actor.get_component_by_class(ue.StaticMeshComponent)
        require(label not in targets and mesh is not None and mesh.static_mesh is not None,
                f"Missing mesh or ambiguous binding: {label}")
        targets[label] = actor
    require(wanted.issubset(targets), "A moving mesh was merged or renamed during import")
    return targets


def transform_channels(section, ue):
    """Match names, ignoring Weight and the order returned by the editor.

    >>> from types import SimpleNamespace as Obj
    >>> names = [f"{p}.{a}" for p in ("Location", "Rotation", "Scale") for a in "XYZ"]
    >>> items = [Obj(channel_name=n) for n in reversed(names + ["Weight"])]
    >>> ue = Obj(MovieSceneSectionExtensions=Obj(get_all_channels=lambda s: items))
    >>> [c.channel_name for c in transform_channels(None, ue)] == names
    True
    >>> items[-1].channel_name = "Translation.X"
    >>> transform_channels(None, ue)[0].channel_name
    'Translation.X'
    >>> _ = items.pop()
    >>> transform_channels(None, ue)
    Traceback (most recent call last):
    ...
    RuntimeError: Missing transform channel Location.X
    """
    channels = {}
    for ch in ue.MovieSceneSectionExtensions.get_all_channels(section):
        name = ".".join(str(ch.channel_name).split(".")[-2:])
        if name.startswith("Translation."):
            name = "Location." + name.split(".")[1]
        require(name not in channels, "Ambiguous transform channel")
        channels[name] = ch
    result = []
    for name in ("Location", "Rotation", "Scale"):
        for axis in "XYZ":
            key = f"{name}.{axis}"
            require(key in channels, f"Missing transform channel {key}")
            result.append(channels[key])
    return result


def bake_sequence(spec, destination, imported, cine, ue, *, action=False, name=None):
    targets = bind_targets(spec, imported, cine, ue)
    tools = ue.AssetToolsHelpers.get_asset_tools()
    name = name or ("KaiFX" if action else "KaiSequence")
    seq = tools.create_asset(name, destination, ue.LevelSequence, ue.LevelSequenceFactoryNew())
    require(seq is not None, "Failed to create Level Sequence")
    api = ue.MovieSceneSequenceExtensions
    frames = spec["frames"]
    # Every permitted display rate divides 24000 exactly. End frame is exclusive.
    api.set_tick_resolution_directly(seq, ue.FrameRate(24000, 1))
    api.set_display_rate(seq, ue.FrameRate(spec["fps"], 1))
    api.set_playback_start(seq, 0)
    api.set_playback_end(seq, frames)
    require(api.get_playback_start(seq) == 0 and api.get_playback_end(seq) == frames,
            "Sequencer changed the playback range")

    def section_for(track):
        section = ue.MovieSceneTrackExtensions.add_section(track)
        ue.MovieSceneSectionExtensions.set_range(section, 0, frames)
        return section

    camera = None
    keep = ue.DetachmentRule.KEEP_WORLD
    for track in spec["tracks"]:
        label = track["label"]
        actor = targets[label]
        if label not in cine and actor.get_attach_parent_actor() is not None:
            actor.detach_from_actor(keep, keep, keep)
        require(actor.get_attach_parent_actor() is None, f"Track still has a parent: {label}")
        actor.root_component.set_mobility(ue.ComponentMobility.MOVABLE)
        binding = api.add_possessable(seq, actor)
        if label == spec["camera_label"]:
            camera = api.get_binding_id(seq, binding)
        section = section_for(binding.add_track(ue.MovieScene3DTransformTrack))
        section.set_editor_property("use_quaternion_interpolation", True)
        channels = transform_channels(section, ue)
        for index, row in enumerate(track["samples"]):
            rot = ue.MathLibrary.make_rot_from_xz(ue.Vector(*row[3:6]), ue.Vector(*row[6:9]))
            if index == 0:
                actor.set_actor_location_and_rotation(ue.Vector(*row[:3]), rot, False, True)
                actor.set_actor_scale3d(ue.Vector(*row[9:]))
            # UE transform channels use X = roll, Y = pitch, Z = yaw in degrees.
            values = row[:3] + [rot.roll, rot.pitch, rot.yaw] + row[9:]
            frame = ue.FrameNumber(index)
            for channel, value in zip(channels, values):
                channel.add_key(frame, value, time_unit=ue.MovieSceneTimeUnit.DISPLAY_RATE,
                                interpolation=(ue.MovieSceneKeyInterpolation.CONSTANT if action
                                               else ue.MovieSceneKeyInterpolation.LINEAR))
        require(all(c.get_num_keys() == frames for c in channels), f"Incomplete keys: {label}")
    require(camera is not None, "Missing Cine Camera binding")
    cut = section_for(api.add_track(seq, ue.MovieSceneCameraCutTrack))
    cut.set_camera_binding_id(camera)
    return seq


def preview_sun(manifest):
    """Manual angles only. Return the ray direction, not the vector towards the sun.

    >>> preview_sun({"environment": {"sun_elevation_deg": 0, "sun_azimuth_deg": 0}})
    (1.0, -0.0, -0.0)
    >>> preview_sun({"environment": {"time": {}}})
    Traceback (most recent call last):
    ...
    RuntimeError: MRQ preview needs manual sun angles and no HDRI
    """
    env = manifest["environment"]
    require(env.get("time") is None and env.get("hdri") is None,
            "MRQ preview needs manual sun angles and no HDRI")
    e, a = env["sun_elevation_deg"], env["sun_azimuth_deg"]
    require(-10 <= e <= 90 and -360 <= a <= 360, "Invalid sky angles")
    e, a = math.radians(e), math.radians(a)
    return math.cos(e)*math.cos(a), -math.cos(e)*math.sin(a), -math.sin(e)


def preview_focus(spec, label):
    """Only an explicit moving mesh in this transfer may drive focus.

    >>> s = {"tracks": [{"label": "KaiMesh000009"}, {"label": "KaiCamera000010"}]}
    >>> preview_focus(s, None) is None
    True
    >>> preview_focus(s, "KaiMesh000009")
    'KaiMesh000009'
    >>> for invalid in ("", "KaiCamera000010", "KaiMesh000008", "../Actor"):
    ...     try:
    ...         preview_focus(s, invalid)
    ...     except RuntimeError:
    ...         continue
    ...     raise AssertionError(invalid)
    """
    if label is not None:
        require(label.startswith("KaiMesh") and any(t["label"] == label for t in spec["tracks"]),
                "Preview focus must be a moving mesh label in this shot")
    return label


def preview_lens(spec, targets, label, ue):
    c = targets[spec["camera_label"]].get_cine_camera_component()
    focus = ue.CameraFocusSettings()
    focus.focus_method = ue.CameraFocusMethod.DISABLE
    if label is not None:
        focus.focus_method = ue.CameraFocusMethod.TRACKING
        track = ue.CameraTrackingFocusSettings()
        track.actor_to_track = targets[label]
        focus.tracking_focus_settings = track
        focus.smooth_focus_changes = False
    c.set_editor_property("focus_settings", focus)
    c.set_editor_property("current_aperture", 5.6)
    pp = c.get_editor_property("post_process_settings")
    for name, value in (("auto_exposure_method", ue.AutoExposureMethod.AEM_MANUAL),
                        ("auto_exposure_apply_physical_camera_exposure", False),
                        ("auto_exposure_bias", -1.0)):
        pp.set_editor_property("override_" + name, True)
        pp.set_editor_property(name, value)
    c.set_editor_property("post_process_settings", pp)
    ue.log(f"Kai MRQ focus {label}, aperture {c.current_aperture}, manual -1 EV")


def prepare_preview(manifest, destination, assets, actors, ue):
    """Optional review lighting and 16:9 PNG preset. Rendering remains a separate decision."""
    ray = preview_sun(manifest)
    root = ue.Vector(0, 0, 2000)
    sun = actors.spawn_actor_from_class(ue.DirectionalLight, root, ue.MathLibrary.make_rot_from_x(ue.Vector(*ray)))
    sun.set_actor_label("KaiPreviewSun")
    sun.root_component.set_mobility(ue.ComponentMobility.MOVABLE)
    sun.root_component.set_intensity(8.0)
    sun.root_component.set_editor_property("atmosphere_sun_light", True)
    sky = actors.spawn_actor_from_class(ue.SkyAtmosphere, ue.Vector(), ue.Rotator())
    sky.set_actor_label("KaiPreviewAtmosphere")
    fill = actors.spawn_actor_from_class(ue.SkyLight, root, ue.Rotator())
    fill.set_actor_label("KaiPreviewSkylight")
    fill.root_component.set_mobility(ue.ComponentMobility.MOVABLE)
    fill.root_component.set_editor_property("real_time_capture", True)
    config = ue.AssetToolsHelpers.get_asset_tools().create_asset(
        "KaiPreview", destination, ue.MoviePipelinePrimaryConfig, ue.MoviePipelinePrimaryConfigFactory())
    require(config is not None, "Could not create MRQ preset")
    for kind in [ue.MoviePipelineDeferredPassBase, ue.MoviePipelineImageSequenceOutput_PNG]:
        require(config.find_or_add_setting_by_class(kind) is not None, "Missing MRQ plugin")
    out = config.find_or_add_setting_by_class(ue.MoviePipelineOutputSetting)
    out.output_resolution = ue.IntPoint(1280, 720)
    out.output_directory = ue.DirectoryPath("{project_dir}Saved/MovieRenders/Kai/" + destination.rsplit("/", 1)[-1])
    out.file_name_format = "kai_{frame_number}"
    out.override_existing_output = False
    require(assets.save_loaded_asset(config, only_if_is_dirty=False), "Failed to save MRQ preset")
    ue.log(f"Kai MRQ preview {destination}/KaiPreview, 1280x720 PNG, test lighting")


def verify_sequence(spec, destination, actors, levels, ue, *, action=False):
    """Open the saved level in a separate clean session. Evaluate every frame, without saving."""
    require(spec is not None, "Missing sequence")
    require(levels.load_level(destination + ("/KaiAction" if action else "/KaiScene")), "Cannot reopen level")
    seq = ue.load_asset(destination + ("/KaiFX" if action else "/KaiSequence"))
    require(seq is not None, "Cannot reopen sequence")
    editor = ue.LevelSequenceEditorBlueprintLibrary
    require(editor.open_level_sequence(seq), "Cannot open Sequencer")
    try:
        targets = {}
        for actor in actors.get_all_level_actors():
            label = actor.get_actor_label()
            if label.startswith("KaiMesh") or label.startswith("KaiCine"):
                require(label not in targets, "Duplicate actor label")
                targets[label] = actor
        delta = [0.0, 0.0, 0.0]
        api = ue.MovieSceneSequenceExtensions
        rate = api.get_display_rate(seq)
        require(rate.numerator == spec["fps"] and rate.denominator == 1
                and api.get_playback_start(seq) == 0 and api.get_playback_end(seq) == spec["frames"],
                "Different saved frame range")
        cuts = [t for t in api.get_tracks(seq) if isinstance(t, ue.MovieSceneCameraCutTrack)]
        require(len(cuts) == 1, "Expected one camera cut track")
        sections = ue.MovieSceneTrackExtensions.get_sections(cuts[0])
        section_api = ue.MovieSceneSectionExtensions
        require(len(sections) == 1 and sections[0].is_active()
                and section_api.get_start_frame(sections[0]) == 0
                and section_api.get_end_frame(sections[0]) == spec["frames"], "Changed camera cut range")
        bound = editor.get_bound_objects(sections[0].get_camera_binding_id())
        require(len(bound) == 1 and bound[0] == targets[spec["camera_label"].replace("KaiCamera", "KaiCine")],
                "Wrong camera cut binding")
        ue.log("Kai verified camera cut: " + bound[0].get_actor_label())
        for i in range(spec["frames"]):
            params = ue.MovieSceneSequencePlaybackParams()
            params.position_type = ue.MovieScenePositionType.FRAME
            params.frame = ue.FrameTime(frame_number=ue.FrameNumber(i))
            editor.set_local_position(params, ue.MovieSceneTimeUnit.DISPLAY_RATE)
            if action and i in (9,10):
                probe = spec["probe"]
                if i==9:
                    probe = dict(after_cm=probe["before_cm"],before_cm=probe["after_cm"])
                measure_surface(targets["KaiMeshBefore" if i==9 else "KaiMesh000000"],probe,ue)
                require(all(targets[name].get_editor_property("hidden") for name in spec["static_grains"]),
                        "Static sample grains visible in action")
            for track in spec["tracks"]:
                actor = targets[track["label"].replace("KaiCamera", "KaiCine")]
                actual = (xyz(actor.get_actor_location()), xyz(actor.get_actor_forward_vector())
                          + xyz(actor.get_actor_up_vector()), xyz(actor.get_actor_scale3d()))
                row = track["samples"][i]
                for j, (a, b) in enumerate(zip(actual, (row[:3], row[3:9], row[9:]))):
                    require(len(a) == len(b) and all(math.isfinite(x) for x in a), "Invalid result")
                    delta[j] = max(delta[j], max(abs(x-y) for x, y in zip(a, b)))
        ue.log(f"Kai sampled {spec['frames']} frames, {len(spec['tracks'])} tracks. "
               f"Max abs errors (cm, basis, scale): {delta}")
        require(delta[0] < 0.01 and delta[1] < 0.0001 and delta[2] < 0.0001,
                "Saved sequence exceeds absolute tolerances")
    finally:
        editor.close_level_sequence()


def alpine_pose(pose, camera):
    """Shared world rotation in GLB xyzw. UE axes are -z, x, y.

    >>> alpine_pose([[1,2,3],[0,0,0,1]], True)
    [-300, 100, 200, 1, 0, 0, 0, 0, 1, 1, 1, 1]
    >>> alpine_pose([[0,0,0],[0,0,0,0]], False)
    Traceback (most recent call last):
    ...
    RuntimeError: Bad rotation
    """
    (a,b,c),(x,y,z,w) = pose
    require(abs(x*x+y*y+z*z+w*w-1)<1e-5, "Bad rotation")
    forward = ([1-2*(x*x+y*y),-2*(x*z+y*w),-2*(y*z-x*w)] if camera else
               [-2*(x*z-y*w),1-2*(y*y+z*z),2*(x*y+z*w)])
    up = [-2*(y*z+x*w),2*(x*y-z*w),1-2*(x*x+z*z)]
    return [-100*c,100*a,100*b]+forward+up+[1,1,1]


def alpine_tracks(m, transfer):
    path = Path(os.environ["KAI_UNREAL_TRACKS"])
    check_path(path)
    require(path.stat().st_size < 8 << 20, "Large strip")
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == os.environ["KAI_UNREAL_TRACKS_SHA"], "Changed strip")
    strip = json.loads(data)
    require(strip["transfer"] == transfer and strip["fps"] == 24 and len(strip["frames"]) == 120,
            "Unexpected transfer or timing")
    rows = strip["frames"][20:60]
    camera = "KaiCamera000008"
    label = m["effects"]["impacts"][0]["input"]["node_id"]
    tools = [a["label"] for a in m["actors"] if a["owner"]==label]
    require(len(tools)==1 and m["actors"][0]["owner"] == "" and m["time"] == 1.5, "Not the alpine scene")
    axe = tools[0]
    tracks = {camera:[],axe:[],"KaiMesh000000":[],"KaiMeshBefore":[]}
    points = []
    for k,f in enumerate(rows,20):
        require(abs(f["t"]-k/24)<1e-6 and f["marked"] is (k>=30), "Wrong exposure time")
        tracks[camera].append(alpine_pose(f["cameras"][8],True))
        tracks[axe].append(alpine_pose(f["axe"],False))
        for label,active in (("KaiMesh000000",f["marked"]),("KaiMeshBefore",not f["marked"])):
            tracks[label].append([0,0,0 if active else -100000,0,1,0,0,0,1,1,1,1])
        particles = {}
        for slot,(x,y,z),r in f["grains"]:
            require(type(slot) is int and 0<=slot<144 and slot not in particles and 0<r<.005,
                    "Invalid particle")
            particles[slot] = [-100*z,100*x,100*y,0,1,0,0,0,1,r,r,r]
        points.append(particles)
    for slot in sorted(set().union(*points)):
        tracks["KaiMeshFlight%03d"%slot] = [
            p.get(slot,[0,0,-100000,0,1,0,0,0,1,.001,.001,.001]) for p in points]
    for samples in tracks.values():
        require(all(math.isfinite(x) and abs(x)<=1e6 for row in samples for x in row),"Nonfinite transform")
    return dict(camera_label=camera,frames=len(rows),fps=24,probe=m["effects"]["probe"],
                static_grains=[a["label"] for a in m["actors"] if a["owner"]=="@grain"],
                tracks=[dict(label=k,samples=v) for k,v in tracks.items()])


def alpine_sequence(m, transfer, destination, actors, levels, assets, ue):
    spec = alpine_tracks(m,transfer)
    if os.environ["KAI_UNREAL_ALPINE"]=="uecheck":
        verify_sequence(spec,destination,actors,levels,ue,action=True)
        return
    pre = Path(os.environ["KAI_UNREAL_PATCH"])
    check_path(pre)
    require(pre.name=="snow.glb" and pre.stat().st_size < 16 << 20 and
            hashlib.sha256(pre.read_bytes()).hexdigest()==os.environ["KAI_UNREAL_PATCH_SHA"], "Changed snow")
    level = destination+"/KaiAction"
    require(not any(assets.does_asset_exist(destination+"/"+name)
                    for name in ("KaiAction","KaiFX","KaiMotion")), "Action exists")
    require(levels.new_level_from_template(level,destination+"/KaiScene"),"Copy level failed")
    original = list(actors.get_all_level_actors())
    table = {a.get_actor_label():a for a in original}
    patch = destination+"/Snow"
    require(not assets.does_directory_exist(patch),"Patch already imported")
    src = ue.InterchangeManager.create_source_data(str(pre))
    args = ue.ImportAssetParameters(is_automated=True,replace_existing=False,import_level=levels.get_current_level())
    manager = ue.InterchangeManager.get_interchange_manager_scripted()
    require(manager.import_scene(patch,src,args),"Snow import failed")
    added = [a for a in actors.get_all_level_actors() if a not in original]
    orient_import(added,ue)
    fresh = [a for a in added if a.get_component_by_class(ue.StaticMeshComponent)]
    require(len(fresh)==1,"Expected one snow mesh")
    fresh[0].set_actor_label("KaiMeshBefore")
    mesh = fresh[0].get_component_by_class(ue.StaticMeshComponent).static_mesh
    require(mesh.get_path_name().startswith(patch+"/"),"Unowned snow")
    editor = ue.get_editor_subsystem(ue.StaticMeshEditorSubsystem)
    settings = editor.get_nanite_settings(mesh)
    settings.enabled = False
    mesh.set_editor_property("allow_cpu_access",True)
    editor.set_nanite_settings(mesh,settings,True)
    require(assets.save_directory(patch,only_if_is_dirty=False),"Snow mesh")
    # Reuse the imported particle mesh. Hide the original static sample in the new map only.
    source = table[spec["static_grains"][0]].get_component_by_class(ue.StaticMeshComponent).static_mesh
    for a in m["actors"]:
        if a["owner"]=="@grain":
            table[a["label"]].set_actor_hidden_in_game(True)
    for track in spec["tracks"]:
        if track["label"].startswith("KaiMeshFlight"):
            particle = actors.spawn_actor_from_object(source,ue.Vector(),ue.Rotator())
            particle.set_actor_label(track["label"])
    cine = {spec["camera_label"]:table["KaiCine000008"]}
    targets = bind_targets(spec,actors.get_all_level_actors(),cine,ue)
    preview_lens(spec,targets,None,ue)
    camera = table["KaiCine000008"].get_cine_camera_component()
    settings = ue.CameraFocusSettings()
    settings.focus_method = ue.CameraFocusMethod.MANUAL
    settings.manual_focus_distance = 64
    camera.set_editor_property("focus_settings",settings)
    camera.set_editor_property("current_aperture",8.)
    pp = camera.get_editor_property("post_process_settings")
    pp.set_editor_property("auto_exposure_bias",1.5)
    pp.set_editor_property("override_motion_blur_amount",True)
    pp.set_editor_property("motion_blur_amount",0.)
    camera.set_editor_property("post_process_settings",pp)
    seq = bake_sequence(spec,destination,actors.get_all_level_actors(),cine,ue,action=True)
    alpine_preset(destination,assets,ue,path=False)
    require(levels.save_current_level() and assets.save_loaded_asset(seq,only_if_is_dirty=False),"Save action")
    ue.log(f"Kai motion {spec['frames']} frames, {len(spec['tracks'])} tracks")


def alpine_preset(destination, assets, ue, *, path, variant=None):
    """Separate experimental outputs. Never replace the preview or substitute a pass."""
    name, directory = ("KaiPath", "Path") if path else ("KaiMotion", "Motion")
    if variant:
        name, directory = "Kai"+variant, variant
    render = ue.MoviePipelineDeferredPass_PathTracer if path else ue.MoviePipelineDeferredPassBase
    require(not assets.does_asset_exist(destination + "/" + name), "Preset exists")
    config = ue.AssetToolsHelpers.get_asset_tools().create_asset(
        name, destination, ue.MoviePipelinePrimaryConfig, ue.MoviePipelinePrimaryConfigFactory())
    require(config is not None, "Missing MRQ config")
    for kind in (render, ue.MoviePipelineImageSequenceOutput_PNG):
        require(config.find_or_add_setting_by_class(kind) is not None, "Missing pass")
    aa = config.find_or_add_setting_by_class(ue.MoviePipelineAntiAliasingSetting)
    aa.set_editor_property("override_anti_aliasing", True)
    aa.set_editor_property("anti_aliasing_method", ue.AntiAliasingMethod.AAM_NONE)
    aa.set_editor_property("spatial_sample_count", 64 if path else 8)
    aa.set_editor_property("temporal_sample_count", 1)
    aa.set_editor_property("engine_warm_up_count", 12)
    aa.set_editor_property("render_warm_up_frames", True)
    out = config.find_or_add_setting_by_class(ue.MoviePipelineOutputSetting)
    out.output_resolution = ue.IntPoint(1280, 720)
    out.output_directory = ue.DirectoryPath(
        "{project_dir}Saved/MovieRenders/" + directory + "/" + destination.rsplit("/", 1)[-1])
    out.file_name_format = "kai_{frame_number}"
    out.override_existing_output = False
    require(assets.save_loaded_asset(config, only_if_is_dirty=False), "Failed to save preset")
    ue.log(f"Kai {name} render {render}, {aa.spatial_sample_count} spatial samples")


def alpine_light(m, destination, actors, levels, assets, ue):
    sample_cut(m)
    spec = m["sequence"]
    label = spec["camera_label"]
    require(label == ("KaiCamera000003" if len(m["nodes"])==72 else "KaiCamera000010"), "Wrong shot")
    require(not any(assets.does_asset_exist(destination+"/Kai"+name)
                    for name in ("Ridge","Summit","Plate","Light")), "Light study exists")
    require(levels.new_level_from_template(destination+"/KaiRidge", destination+"/KaiScene"),"Level")
    table = {a.get_actor_label():a for a in actors.get_all_level_actors()}
    cine = {label:table[label.replace("KaiCamera","KaiCine")]}
    camera = cine[label].get_cine_camera_component()
    post = camera.get_editor_property("post_process_settings")
    require(post.get_editor_property("auto_exposure_method")==ue.AutoExposureMethod.AEM_MANUAL and
            post.get_editor_property("override_auto_exposure_bias"), "Manual exposure required")
    post.set_editor_property("auto_exposure_bias",2.5)
    camera.set_editor_property("post_process_settings",post)
    seq = bake_sequence(spec,destination,[],cine,ue,name="KaiSummit")
    alpine_preset(destination,assets,ue,path=True,variant="Plate")
    alpine_preset(destination,assets,ue,path=False,variant="Light")
    require(levels.save_current_level() and assets.save_loaded_asset(seq,only_if_is_dirty=False),"Save")
    ue.log("Kai ridge +2.5 EV")


def alpine_collision(m, destination, actors, levels, ue):
    """Cook and query both collision surfaces in memory. Do not save the experimental bodies."""
    require(levels.load_level(destination+"/KaiAction"), "Level")
    table = {a.get_actor_label():a for a in actors.get_all_level_actors()}
    editor = ue.get_editor_subsystem(ue.StaticMeshEditorSubsystem)
    for stage,label in (("before_cm","KaiMeshBefore"),("after_cm","KaiMesh000000")):
        surface = table[label]
        surface.set_actor_location(ue.Vector(),False,True)
        component = surface.get_component_by_class(ue.StaticMeshComponent)
        mesh = component.static_mesh
        require(mesh.get_path_name().startswith(destination+"/"), "Unowned terrain")
        for i in range(mesh.get_num_sections(0)):
            ue.log(f"Kai collision {label} section {i} {editor.is_section_collision_enabled(mesh,0,i)}")
            editor.enable_section_collision(mesh,True,0,i)
        flag = ue.CollisionTraceFlag.CTF_USE_COMPLEX_AS_SIMPLE
        if editor.get_collision_complexity(mesh)!=flag:
            require(editor.set_collision_complexity(mesh,flag),"Failed to cook collision")
        surface.set_actor_enable_collision(True)
        component.set_collision_enabled(ue.CollisionEnabled.NO_COLLISION)
        component.set_collision_profile_name("BlockAll")
        component.set_collision_enabled(ue.CollisionEnabled.QUERY_ONLY)
        x,y,z = m["effects"]["probe"][stage]
        hit = component.line_trace_component(ue.Vector(x,y,z+30),ue.Vector(x,y,z-30),True,False,False)
        require(hit is not None,"No collision "+stage)
        location,normal,_,_ = hit
        ue.log(f"Kai trace {stage} {component.get_owner().get_actor_label()} {location} normal {normal}")
        require(component.get_owner()==table[label] and math.dist(xyz(location),[x,y,z])<.01, "Wrong collision")
    ue.log("Kai collision surfaces verified")


def alpine_spray(m, transfer, destination, actors, levels, assets, ue, probe):
    event = m["effects"]["impacts"][0]["event"]
    spec = alpine_tracks(m,transfer)
    first = event["time_s"]*spec["fps"]-20
    require(first==10 and event["preset"]=="powder","Unexpected event")
    path = destination+"/KaiAction"
    require(not any(assets.does_asset_exist(destination+"/Kai"+name)
                    for name in ("Plume","Burst","Spray")), "Spray exists")
    require(levels.load_level(path) if probe else levels.new_level_from_template(destination+"/KaiPlume",path),
            "Action level")
    table = {a.get_actor_label():a for a in actors.get_all_level_actors()}
    cine = {spec["camera_label"]:table["KaiCine000008"]}
    seq = bake_sequence(spec,destination,actors.get_all_level_actors(),cine,ue,action=True,name="KaiBurst")
    system = ue.load_asset("/Niagara/DefaultAssets/Templates/Systems/DirectionalBurst")
    require(isinstance(system,ue.NiagaraSystem),"Missing Niagara system")
    x,y,z = event["point_m"]
    a,b,c = event["normal"]
    rotation = ue.MathLibrary.make_rot_from_z(ue.Vector(-c,a,b))
    emitter = actors.spawn_actor_from_class(ue.NiagaraActor,ue.Vector(-100*z,100*x,100*y),rotation)
    emitter.set_actor_label("KaiPowder")
    emitter.set_actor_scale3d(ue.Vector(*([event["radius_m"]]*3)))
    component = emitter.get_component_by_class(ue.NiagaraComponent)
    component.set_auto_activate(False)
    component.set_asset(system)
    api = ue.MovieSceneSequenceExtensions
    owner = api.add_possessable(seq,emitter)
    binding = api.add_possessable(seq,component)
    binding.set_parent(owner)
    track = binding.add_track(ue.MovieSceneNiagaraSystemTrack)
    section = ue.MovieSceneTrackExtensions.add_section(track)
    ue.MovieSceneSectionExtensions.set_range(section,int(first),spec["frames"])
    section.set_age_update_mode(ue.NiagaraAgeUpdateMode.DESIRED_AGE)
    section.set_allow_scalability(False)
    if not probe:
        alpine_preset(destination,assets,ue,path=False,variant="Spray")
        require(levels.save_current_level() and assets.save_loaded_asset(seq,only_if_is_dirty=False),"Save")
    ue.log(f"Kai Niagara burst frame {first}, probe {probe}")


def run():
    import unreal as ue

    transfer = os.environ["KAI_UNREAL_ID"]
    glb, manifest = load_exchange(Path(os.environ["KAI_UNREAL_MANIFEST"]), transfer)
    output = glb.with_name("result.json")
    editor = ue.EditorLoadingAndSavingUtils
    require(not editor.get_dirty_map_packages() and not editor.get_dirty_content_packages(),
            "Unsaved work. Open a clean, dedicated project.")
    assets = ue.get_editor_subsystem(ue.EditorAssetSubsystem)
    levels = ue.get_editor_subsystem(ue.LevelEditorSubsystem)
    actors = ue.get_editor_subsystem(ue.EditorActorSubsystem)
    destination = "/Game/Kai/Transfer_" + transfer[:24]
    timed = manifest["format"] == "kai.unreal.v2"
    experiment = os.environ.get("KAI_UNREAL_ALPINE")
    if experiment in ("ueconfig", "uebake", "uecheck", "uegrade", "uechaos", "ueprobe", "uespray", "uefine"):
        require(timed and output.is_file() and assets.does_asset_exist(destination + "/KaiScene"),
                "First import a timed shot")
        if experiment == "ueconfig":
            alpine_preset(destination, assets, ue, path=True)
        elif experiment == "uefine":
            require(assets.does_asset_exist(destination+"/KaiRidge"), "Ridge study is missing")
            alpine_preset(destination,assets,ue,path=True,variant="Stream")
        elif experiment == "uegrade":
            alpine_light(manifest,destination,actors,levels,assets,ue)
        elif experiment == "uechaos":
            alpine_collision(manifest,destination,actors,levels,ue)
        elif experiment in ("ueprobe","uespray"):
            alpine_spray(manifest,transfer,destination,actors,levels,assets,ue,experiment=="ueprobe")
        else:
            alpine_sequence(manifest, transfer, destination, actors, levels, assets, ue)
        return
    verify = os.environ.get("KAI_UNREAL_VERIFY") == "1"
    preview = os.environ.get("KAI_UNREAL_PREVIEW") == "1"
    if verify:
        check_path(output)
        require(output.is_file(), "Import the exchange first")
        if timed:
            with output.open("rb") as stream:
                data = stream.read(MAX_REPORT_BYTES + 1)
            require(len(data) <= MAX_REPORT_BYTES, "Measurement report too large")
            receipt = json.loads(data)
            require(receipt["format"] == "kai.unreal.result.v2" and receipt["transfer_id"] == transfer
                    and receipt["glb_sha256"] == manifest["glb_sha256"], "Wrong sample receipt")
            preview = receipt["preview_cut"]
            require(type(preview) is bool and preview == assets.does_asset_exist(destination + "/KaiSequence"),
                    "Saved preview cut differs from receipt")
    if timed and preview:
        sample_cut(manifest)
    if verify:
        if timed and not preview:
            require(levels.load_level(destination + "/KaiScene"), "Cannot reopen level")
        else:
            verify_sequence(manifest.get("sequence"), destination, actors, levels, ue)
        if timed:
            saved = actors.get_all_level_actors()
            preserve_terrain(manifest, saved, destination + "/Content", ue, verify=True)
            rows = measure(manifest["actors"], saved, ue)
            require(isinstance(receipt["actors"], list), "Missing original placement")
            measure_effects(manifest, saved, rows, ue, saved=receipt["actors"])
            ue.log(f"Kai verified {len(rows)} saved actors including sampled effects")
        return
    require(not output.exists(), "An inspection already exists. Export a new copy from Kai.")
    if preview:
        require(manifest.get("sequence") is not None, "MRQ needs a shot")
        preview_sun(manifest)
        focus = preview_focus(manifest["sequence"], os.environ.get("KAI_UNREAL_FOCUS"))
    level = destination + "/KaiScene"
    require(not assets.does_directory_exist(destination) and not assets.does_asset_exist(level),
            "Unreal destination already exists")
    require(levels.new_level(level), "Cannot create isolated map")
    before = set(actors.get_all_level_actors())
    manager = ue.InterchangeManager.get_interchange_manager_scripted()
    src = ue.InterchangeManager.create_source_data(str(glb))
    args = ue.ImportAssetParameters(is_automated=True, replace_existing=False,
                                    import_level=levels.get_current_level())
    meshes = destination + "/Content"
    require(manager.import_scene(meshes, src, args), "Interchange scene import failed")
    imported = [a for a in actors.get_all_level_actors() if a not in before]
    orient_import(imported, ue)
    if timed:
        preserve_terrain(manifest, imported, meshes, ue)
    found = measure(manifest["actors"], imported, ue)
    cameras, cine = cine_cameras(manifest, imported, actors, ue)
    probe = measure_effects(manifest, imported, found, ue) if timed else None
    payload = encode_report(transfer, manifest["glb_sha256"], found, cameras, timed=timed, probe=probe, preview=preview)
    ue.log(f"Kai: measured {len(cameras)} independent Cine Cameras")
    spec = manifest.get("sequence")
    sequence = None if spec is None else bake_sequence(spec, destination, imported, cine, ue)
    if preview:
        preview_lens(spec, bind_targets(spec, imported, cine, ue), focus, ue)
        prepare_preview(manifest, destination, assets, actors, ue)
    require(assets.save_directory(meshes, only_if_is_dirty=False), "Failed to save imported assets")
    require(levels.save_current_level(), "Failed to save imported level")
    if sequence is not None:
        require(assets.save_loaded_asset(sequence, only_if_is_dirty=False), "Failed to save Level Sequence")
        ue.log(f"Kai sequence {destination}/KaiSequence, {spec['frames']} frames, "
               f"{spec['fps']} fps, {len(spec['tracks'])} tracks, cut {spec['camera_label']}")
    with output.open("xb") as stream:
        stream.write(payload)
    ue.log(f"Kai map {level}, matched {len(found)} / {len(manifest['actors'])} actors")


if __name__ == "__main__":
    run()
