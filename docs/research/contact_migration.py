"""Reopen synthetic v3 with a v3 reader before and after upgrading a copy."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tempfile

from contact_lab import session


def inventory(folder):
    return {p.relative_to(folder): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in folder.rglob("*") if p.is_file()}


def exercise(old, current, root):
    fixture = Path(__file__).resolve().parents[2] / "fixtures" / "project-v3"
    project = root / "Probe"
    shutil.copytree(fixture, project)
    header = project / "project.json"
    initial = json.loads(header.read_bytes())
    world = initial["worlds"][0]["id"]
    with session(old, root) as lab:
        lab.version = dict(world_id=world)
        before = lab.inspect()
    with session(current, root) as lab:
        lab.version = dict(world_id=world, base_generation=before["generation"])
        assert lab.inspect() == before
        lab.edit(dict(op="set_weather", wind_m_s=[2, 0, 0], gravity_m_s2=9.81,
                      temperature_c=-5, snowfall=24, seed=123))
        after = lab.inspect()
        assert after["weather"]["snowfall"] == 24
        assert before["motions"] == after["motions"]
    assert json.loads(header.read_bytes())["format_version"] == 4
    assert json.loads((project / "project.json.bak").read_bytes()) == initial
    files = inventory(project)
    with session(old, root) as lab:
        for name, params in [
            ("world_inspect", {}),
            ("world_edit", dict(base_generation=after["generation"],
                                operations=[dict(op="rename", name="must fail")]))]:
            reply = lab.rpc("tools/call", dict(name=name, arguments=dict(
                project="Probe", world_id=world, **params)))
            assert reply["isError"] and "unsupported" in json.dumps(reply["structuredContent"]), reply
            assert inventory(project) == files
            print(name, "unsupported", len(files), "unchanged")
    with session(current, root) as lab:
        lab.version = dict(world_id=world)
        assert lab.inspect() == after
        g = lab.call("world_undo", world_id=world, base_generation=after["generation"])
        assert "weather" not in lab.inspect()
        assert json.loads(header.read_bytes())["format_version"] == 4
        lab.call("world_redo", world_id=world, base_generation=g["generation"])
        restored = lab.inspect()
        for key in ("motions", "weather", "nodes", "cameras"):
            assert restored[key] == after[key]
    final = inventory(project)
    for name, digest in inventory(fixture).items():
        if name.parts[0] in {"worlds", "states", "revisions"}:
            assert final[name] == digest
    print("v3 -> v4 -> undo -> redo OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("old", type=Path)
    parser.add_argument("current", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="kai-format-") as tmp:
        exercise(args.old.resolve(), args.current.resolve(), Path(tmp))
