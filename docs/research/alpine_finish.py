"""Offline delivery for KAI-SM03. No network, video interpolation or soundtrack."""
from pathlib import Path
from PIL import Image
import hashlib
import base64
import json
import io
import os
import time
from dawn import read, save, sha, shutil, session
from dawn_cut import write_video

ROOT = Path(os.environ["KAI_LAB"]).resolve()
TITLE = "風刻の峠 KAI-SM03"
EXPORTS = ROOT/TITLE/"exports"
VIEWS = {13:"稜線・縦位置",4:"反対側",6:"赤い糸",7:"鋼",9:"岩陰",8:"雪面",12:"接点",11:"東の空",5:"霜の峰",10:"山の背"}
MONTAGE = [11,9,6,8,7,12,5,10]


def still(folder,i):
    root = ROOT/folder
    return receipt(root,i,0)


def receipt(root,i,k):
    from alpine import check_frame
    return check_frame(root/("%02d-%04d.json"%(i,k)),read(root/"plan.json"))


def render_movie(target, paths):
    if not paths:
        raise ValueError("Empty reel")
    with Image.open(paths[0]) as image:
        w,h = image.size
    if shutil.disk_usage(target.parent).free < 10*2**30+w*h*len(paths)*4:
        raise OSError("Not enough space")
    sources = [dict(file=p.relative_to(ROOT).as_posix(),sha256=sha(p)) for p in paths]
    stage = target.with_suffix(".pending.json")
    final = target.with_suffix(".json")
    if stage.exists() or final.exists():
        row = read(final if final.exists() else stage)
        if row["sources"]!=sources or row["file"]!=target.name:
            raise ValueError("Different film, choose a new name")
        if not target.exists():
            part = target.parent/row["stage"]
            assert part.parent==target.parent and part.name.endswith(".partial.mp4") and sha(part)==row["sha256"]
            part.rename(target)
        assert sha(target)==row["sha256"]
        if not final.exists():
            stage.rename(final)
        return
    if target.exists():
        raise FileExistsError(target)
    part = target.with_name(target.stem+str(time.time_ns())+".partial.mp4")

    def pictures():
        for p in paths:
            with Image.open(p) as image:
                yield image.convert("RGB")

    write_video(part,w,h,pictures())
    draft = part.with_suffix(".json")
    save(draft,dict(file=target.name,stage=part.name,width=w,height=h,frames=len(paths),
                    fps=24,sha256=sha(part),sources=sources))
    draft.rename(stage)
    part.rename(target)
    stage.rename(final)


def movie(name, sources):
    paths = []
    master = None
    for folder,i in sources:
        root = ROOT/folder
        plan = read(root/"plan.json")
        signature = {a:b for a,b in plan.items() if a not in ("ranges","cameras")}
        if master is None:
            master = signature
        assert signature==master and plan["style"]=="master" and plan["tracks"]
        paths.extend(receipt(root,i,k) for k in range(*plan["ranges"][str(i)]))
    if name=="Wind":
        assert len(paths)>=480
    render_movie(EXPORTS/(name+".mp4"),paths)


def still_pack():
    for i in VIEWS:
        path = still("North" if i==13 else "Quartz",i)
        out = EXPORTS/("SM03-%02d.png"%i)
        if not out.exists():
            shutil.copyfile(path,out)
        assert sha(out)==sha(path)


def comparison():
    items = []
    def embed(p):
        b = io.BytesIO()
        with Image.open(p) as im:
            im.convert("RGB").save(b,"JPEG",quality=94,subsampling=0)
        return "data:image/jpeg;base64,"+base64.b64encode(b.getvalue()).decode()
    for i,label in VIEWS.items():
        before = still("DayControl" if i==13 else "Control",i)
        after = EXPORTS/("SM03-%02d.png"%i)
        a,b = [read(p.parent/"plan.json") for p in (before,still("North" if i==13 else "Quartz",i))]
        assert a["style"]=="raw" and b["style"]=="master"
        for k in ["transfer","width","height","samples","blender","worker"]:
            assert a[k]==b[k]
        ra,rb = [read(p.parent/("%02d-0000.json"%i)) for p in (before,still("North" if i==13 else "Quartz",i))]
        for k in ["lens","position","camera","exposure","device","samples"]:
            assert ra[k]==rb[k]
        info = ("昼・原姿　縦画角は端末写真から推定" if i==13 else "薄明・1.500 秒")
        info += "　%d × %d　%d spp　%.2f mm"%(a["width"],a["height"],a["samples"],ra["lens"])
        items.append([label,info,embed(before),embed(after),after.name])
    html = Path("docs/research/alpine.html").read_text(encoding="utf8")
    with (EXPORTS/"KAI-SM03.html").open("x",encoding="utf8") as f:
        f.write(html.replace("/*SERIES*/[]",json.dumps(items,ensure_ascii=False)))


def finish(action):
    if action=="proof":
        movie("Strike",[("Proof",8)])
    elif action=="film":
        movie("Wind",[("Reel",i) for i in MONTAGE])
    elif action=="gallery":
        still_pack()
        comparison()
    elif action=="mrq":
        rec = read(ROOT/"dawn.json")
        key = "Transfer_"+rec["transfer_id"][:24]
        paths = sorted((ROOT/"Summit/Saved/MovieRenders/Motion"/key).glob("*.png"))
        assert [p.name for p in paths]==["kai_%04d.png"%i for i in range(40)]
        render_movie(EXPORTS/"MRQ.mp4",paths)
    else:
        raise ValueError(action)
