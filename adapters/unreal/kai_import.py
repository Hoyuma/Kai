"""Import a Kai export into a new map in a dedicated Unreal Editor project.

Run this trusted file with -ExecutePythonScript. Never run scripts from a scene.
See docs/research/unreal-exchange.md. The source project is not edited.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import struct


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def load_exchange(manifest, transfer):
    require(re.fullmatch(r"[0-9a-f]{64}", transfer), "Invalid transfer ID")
    require(manifest.is_absolute() and manifest.name == "manifest.json"
            and manifest.parent.name == "unreal-" + transfer, "Unexpected manifest path")
    require(manifest.resolve(strict=True) == manifest, "Use a local directory without links")
    glb = manifest.with_name("scene.glb")
    require(glb.resolve(strict=True) == glb, "Linked GLB")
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
    require(len(models) == len(doc["nodes"]) and all(
        a["label"] == n["name"] for a, n in zip(models, doc["nodes"])
    ), "GLB node names differ from manifest")
    return glb, m


def xyz(point):
    return [point.x, point.y, point.z]


def measure(targets, actors):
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
        if target["size_cm"] is not None:
            _, extent = actor.get_actor_bounds(False)
            size = [2.0 * v for v in xyz(extent)]
        rows.append(dict(index=i, label=label, origin_cm=xyz(actor.get_actor_location()), size_cm=size))
    return rows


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
    manager = ue.InterchangeManager.get_interchange_manager_scripted()
    src = ue.InterchangeManager.create_source_data(str(glb))
    args = ue.ImportAssetParameters(is_automated=True, replace_existing=False,
                                    import_level=levels.get_current_level())
    meshes = destination + "/Content"
    require(manager.import_scene(meshes, src, args), "Interchange scene import failed")
    require(assets.save_directory(meshes, only_if_is_dirty=False), "Failed to save imported assets")
    require(levels.save_current_level(), "Failed to save imported level")
    found = measure(manifest["actors"], actors.get_all_level_actors())
    report = dict(format="kai.unreal.result.v1", transfer_id=transfer,
                  glb_sha256=manifest["glb_sha256"], actors=found)
    payload = json.dumps(report, allow_nan=False, separators=(",", ":")).encode("utf-8")
    require(len(payload) <= 8 << 20, "Measurement report too large")
    with output.open("xb") as stream:
        stream.write(payload)
    ue.log(f"Kai map {level}, matched {len(found)} / {len(manifest['actors'])} actors")


if __name__ == "__main__":
    run()
