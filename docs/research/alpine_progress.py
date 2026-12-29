"""Read-only progress for a local KAI-SM03 lab. Does not wait, start jobs or acquire GPU resources."""
from pathlib import Path
import json
import os
import shutil
import statistics
import sys
from alpine_cuts import SHOTS

root = Path(os.environ["KAI_LAB"]).resolve()
total = ready = failed = remaining = 0
film = sys.argv[1:]==["film"]
for name in ([f"Take{i}" for i in SHOTS] if film else sys.argv[1:]):
    folder = root/name
    if not name.isalnum() or folder.resolve().parent!=root or not (folder/"plan.json").is_file():
        if film:
            start,end = SHOTS[int(name[4:])]
            total += end-start
            remaining += (end-start)*1440**2*8
        print(name,"no plan")
        continue
    plan = json.loads((folder/"plan.json").read_bytes())
    if film and plan["ranges"]!={name[4:]:SHOTS[int(name[4:])]}:
        raise ValueError("Unexpected cut: "+name)
    samples = []
    bad = []
    count = 0
    for shot,(first,last) in plan["ranges"].items():
        for i in range(first,last):
            count += 1
            key = f"{int(shot):02}-{i:04}"
            row = folder/(key+".json")
            if not row.exists():
                continue
            try:
                data = json.loads(row.read_bytes())
                p = folder/data["file"]
                if p.parent!=folder or p.is_symlink() or not p.is_file() or not p.stat().st_size:
                    raise ValueError("unavailable image")
                samples.append(float(data["seconds"]))
            except (KeyError, ValueError, OSError, TypeError):
                bad.append(key)
    todo = count-len(samples)
    total += count
    ready += len(samples)
    failed += len(bad)
    remaining += todo*plan["width"]*plan["height"]*8
    eta = f"{statistics.median(samples)*todo/60:.1f} min" if samples else "unknown"
    print(name,len(samples),"/",count,"ETA within shot",eta,"invalid",bad,"stop",(folder/"STOP").exists())
print("receipts",ready,"/",total,"invalid",failed,"pending budget GiB",round(remaining/2**30,2),
      "free GiB",round(shutil.disk_usage(root).free/2**30,2))
print("Receipt count only. The renderer verifies each digest and PNG on resume and assembly.")
