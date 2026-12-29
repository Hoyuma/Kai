"""KAI-SM02-C. Unreal headless readback only, no asset creation or saved level."""
import json
import os
from pathlib import Path
import sys

import unreal as ue

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from dawn_fx import EPS, error, require, run


def components():
    """Transient components, with a separate transform for every launch ID."""
    land = ue.new_object(ue.ProceduralMeshComponent)
    rod = ue.new_object(ue.ProceduralMeshComponent)
    grains = [ue.new_object(ue.SceneComponent) for _ in range(48)]

    def vec(v):
        return v.x, v.y, v.z

    def mesh(component, sections, write):
        worst = 0.
        for j, (points, idx) in enumerate(sections):
            if write:
                component.create_mesh_section_linear_color(
                    j, [ue.Vector(*p) for p in points], idx, [], [], [], [], [], [], [], False)
            vertices, triangles, *_ = ue.ProceduralMeshLibrary.get_section_from_procedural_mesh(component, j)
            require(list(triangles) == idx, "UE changed triangles")
            for a, b in zip(vertices, points, strict=True):
                worst = max(worst, error(vec(a), b))
        return worst

    def move(component, xyz):
        component.set_relative_location(ue.Vector(*xyz), False, False)
        return error(vec(component.get_editor_property("relative_location")), xyz)

    def replay(row, landscape, tool):
        i = row["i"]
        worst = max(mesh(land, landscape, i in (0, 6)), mesh(rod, tool, i == 0), move(rod, row["tip_cm"]))
        for k, component in enumerate(grains):
            live = k in row["grains"]
            component.set_visibility(live)
            require(component.get_editor_property("visible") == live, "UE life mismatch")
            if live:
                x, y, z, diameter = row["grains"][k]
                component.set_relative_scale3d(ue.Vector(*([diameter]*3)))
                dims = vec(component.get_editor_property("relative_scale3d"))
                worst = max(worst, move(component, (x, y, z)), error(dims, [diameter]*3))
        require(worst <= EPS, "UE readback mismatch")
        return worst
    return replay


def main():
    path = Path(os.environ["KAI_FX_STRIP"])
    report = run(path, os.environ["KAI_FX_SHA256"], components())
    with path.with_name("ue.json").open("x", encoding="utf-8") as out:
        json.dump(report, out, allow_nan=False)
    rows = report["rows"]
    ue.log(f"Kai FX {len(rows)} frames, readback {max(r['readback_cm'] for r in rows)} cm")


if __name__ == "__main__":
    main()
