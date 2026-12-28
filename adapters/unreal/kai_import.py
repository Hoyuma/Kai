"""Import a Kai export into a new map in a dedicated Unreal Editor project.

Run this trusted file with -ExecutePythonScript. Never run scripts from a scene.
See docs/research/unreal-exchange.md. The source project is not edited.
"""

import hashlib
import json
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
    return glb, m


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


def encode_report(transfer, digest, rows):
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
    payload = encode_report(transfer, manifest["glb_sha256"], found)
    require(assets.save_directory(meshes, only_if_is_dirty=False), "Failed to save imported assets")
    require(levels.save_current_level(), "Failed to save imported level")
    with output.open("xb") as stream:
        stream.write(payload)
    ue.log(f"Kai map {level}, matched {len(found)} / {len(manifest['actors'])} actors")


if __name__ == "__main__":
    run()
