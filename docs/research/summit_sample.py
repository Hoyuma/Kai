"""KAI-SM01. Sample the separate synthetic KAI-CE04 project, never a user project."""
import argparse
import json
from pathlib import Path
from contact_lab import session


def run(cli, root):
    samples = [("pre", 0), ("impact", 32 / 24), ("late", 3.75)]
    state = json.loads((root / "state.json").read_text(encoding="utf-8"))
    if any((root / (name + ".json")).exists() for name, _ in samples):
        raise FileExistsError("Use a new CE04 study")
    with session(cli, root) as lab:
        lab.version = dict(world_id=state["world_id"], base_generation=state["generation"])
        if lab.inspect() != state:
            raise ValueError("The recorded CE04 generation changed")
        for name, time in samples:
            result = lab.call("world_unreal_export", **lab.version, time=time)
            m = json.loads((lab.project / result["path"]).read_text(encoding="utf-8"))
            fx = m["effects"]
            assert m["format"] == "kai.unreal.v2" and abs(fx["time_s"] - time) < 1e-6
            assert fx["marks"] == int(time >= 1.25)
            assert (fx["probe"] is not None) == (time >= 1.25)
            assert sum(a["owner"] == "@grain" for a in m["actors"]) == fx["grains"]
            with (root / (name + ".json")).open("x", encoding="utf-8") as out:
                json.dump(result, out, indent=2)
            print(name, fx["time_s"], fx["marks"], fx["grains"], fx["probe"])
        assert lab.inspect() == state


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("study", type=Path)
    args = parser.parse_args()
    run(args.cli.resolve(), args.study.resolve())
