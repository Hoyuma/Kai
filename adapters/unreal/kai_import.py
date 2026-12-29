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
    require(m["format"] == "kai.unreal.v1", "Unsupported Kai version")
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
    return glb, m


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
    return readings


def encode_report(transfer, digest, rows, cameras=None):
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


def run():
    import unreal as ue

    transfer = os.environ["KAI_UNREAL_ID"]
    glb, manifest = load_exchange(Path(os.environ["KAI_UNREAL_MANIFEST"]), transfer)
    output = glb.with_name("result.json")
    require(not output.exists(), "An inspection already exists. Export a new copy from Kai.")
    editor = ue.EditorLoadingAndSavingUtils
    require(not editor.get_dirty_map_packages() and not editor.get_dirty_content_packages(),
            "Unsaved work. Open a clean, dedicated project.")
    assets = ue.get_editor_subsystem(ue.EditorAssetSubsystem)
    levels = ue.get_editor_subsystem(ue.LevelEditorSubsystem)
    actors = ue.get_editor_subsystem(ue.EditorActorSubsystem)
    destination = "/Game/Kai/Transfer_" + transfer[:24]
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
    found = measure(manifest["actors"], imported, ue)
    cameras = cine_cameras(manifest, imported, actors, ue)
    payload = encode_report(transfer, manifest["glb_sha256"], found, cameras)
    ue.log(f"Kai: measured {len(cameras)} independent Cine Cameras")
    require(assets.save_directory(meshes, only_if_is_dirty=False), "Failed to save imported assets")
    require(levels.save_current_level(), "Failed to save imported level")
    with output.open("xb") as stream:
        stream.write(payload)
    ue.log(f"Kai map {level}, matched {len(found)} / {len(manifest['actors'])} actors")


if __name__ == "__main__":
    run()
