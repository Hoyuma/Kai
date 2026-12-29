"""Offline delivery for KAI-SM03. No network, video interpolation or soundtrack."""
from pathlib import Path
from PIL import Image
import base64
import json
import io
import os
import time
from dawn import read, save, sha, shutil
from dawn_cut import write_video
from alpine_cuts import MONTAGE, FRAMES

ROOT = Path(os.environ["KAI_LAB"]).resolve()
TITLE = "風刻の峠 KAI-SM03"
EXPORTS = ROOT/TITLE/"exports"
VIEWS = {13:"稜線・縦位置",4:"反対側",6:"赤い糸",7:"鋼",9:"岩陰",8:"雪面",12:"接点",11:"東の空",5:"霜の峰",10:"山の背"}
SURVEY = ["連峰","風上から","峠の裏","稜線の朝","霜の刃","雪庇"]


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


def verify_cut(plan,i,start,end,meta,tracks):
    if (plan["ranges"]!={str(i):[start,end]} or plan["cameras"]!=[i] or
            plan["base"]!=str(meta) or plan["transfer"]!=sha(meta) or
            plan["tracks"]!=str(tracks) or plan["strip_sha"]!=sha(tracks)):
        raise ValueError(f"Wrong cut or source for camera {i}")


def movie(name):
    from alpine import check_frame, check_tracks
    proof = name=="Strike"
    record = read(ROOT/("dawn.json" if proof else "sunrise.json"))
    meta = ROOT/TITLE/record["path"]
    tracks = ROOT/("tracks.json" if proof else "sunrise-tracks.json")
    assert record["generation"]==(6 if proof else 10) and sha(meta)==record["transfer_id"]
    check_tracks(meta,tracks)
    paths = []
    master = None
    for i,start,end in MONTAGE if name=="Wind" else [(8,19,43)]:
        root = ROOT/("Proof" if proof else f"Take{i}")
        plan = read(root/"plan.json")
        verify_cut(plan,i,start,end,meta,tracks)
        device = read(root/"device.json")
        if not proof:
            assert (plan["width"],plan["height"],plan["samples"])==(1440,1440,64)
            assert plan["arete"] and device==read(ROOT/"Print/device.json")
        signature = {a:b for a,b in plan.items() if a not in ("ranges","cameras")}
        if master is None:
            master = signature
        assert signature==master and plan["style"]=="master" and plan["tracks"]
        for k in range(start,end):
            row = root/f"{i:02}-{k:04}.json"
            assert read(row)["device"]==device["device"]
            paths.append(check_frame(row,plan))
    assert len(paths)==(FRAMES if name=="Wind" else 24)
    render_movie(EXPORTS/(name+".mp4"),paths)


def still_pack():
    for i in VIEWS:
        path = still("North" if i==13 else "Quartz",i)
        deliver(path,"SM03-%02d.png"%i)


def transfer(folder,record="dawn"):
    key = "Transfer_"+read(ROOT/(record+".json"))["transfer_id"][:24]
    return ROOT/"Summit/Saved/MovieRenders"/folder/key


def deliver(path,name):
    target = EXPORTS/name
    if not target.exists():
        draft = target.with_suffix(f".{time.time_ns()}.draft")
        with path.open("rb") as src,draft.open("xb") as dst:
            shutil.copyfileobj(src,dst)
        assert sha(path)==sha(draft)
        draft.rename(target)
    assert sha(path)==sha(target)
    return name


def plate(name,label):
    return f'<a href="{name}"><img src="{name}" alt="{label}">{label}</a>'


def publish(page,name):
    target = EXPORTS/name
    if target.exists():
        if target.read_text(encoding="utf8")!=page:
            raise FileExistsError(name)
    else:
        draft = target.with_suffix(f".{time.time_ns()}.draft")
        with draft.open("x",encoding="utf8") as f:
            f.write(page)
        draft.rename(target)


def survey():
    data = []
    meta = read(ROOT/"sunrise.json")
    assert len(SURVEY)==6
    for i,title in enumerate(SURVEY):
        photos = []
        common = {}
        trial = {}
        for folder,style in (("Shape","clay"),("Skin","surface"),("Cloud","master"),("Print","master")):
            path = still(folder,i)
            plan = read(path.parent/"plan.json")
            row = read(path.parent/("%02d-0000.json"%i))
            assert plan["style"]==style and plan["transfer"]==meta["transfer_id"] and "tracks" not in plan
            for obj,keys in ((plan,["transfer","worker","blender"]),(row,["camera","exposure","position","lens","device"])):
                for k in keys:
                    assert common.setdefault(k,obj[k])==obj[k]
            if folder!="Print":
                for k in ["width","height","samples"]:
                    assert trial.setdefault(k,plan[k])==plan[k]
            preview = f"{folder}-{i+1}.jpg"
            dest = EXPORTS/preview
            with Image.open(path) as im:
                output = io.BytesIO()
                im.convert("RGB").save(output,"JPEG",quality=95,subsampling=0)
                if not dest.exists():
                    draft = dest.with_suffix(f".{time.time_ns()}.draft")
                    with draft.open("xb") as f:
                        f.write(output.getvalue())
                    assert draft.read_bytes()==output.getvalue()
                    draft.rename(dest)
                assert dest.read_bytes()==output.getvalue()
            photos.append(preview)
        original = deliver(path,"Summit-%02d.png"%(i+1))
        note = ("%.1f mm　工程 %d px・%d spp　原寸 %d px・%d spp"%
                (row["lens"],trial["width"],trial["samples"],plan["width"],plan["samples"]))
        data.append([title,photos,original,note])
    page = Path("docs/research/arete.html").read_text(encoding="utf8")
    page = page.replace("/*SHOTS*/[]",json.dumps(data,ensure_ascii=False))
    links = "".join(f'<a href="{file}">{name}</a>' for file,name in
                    [("Goal.jpg","目標の構図"),("Reference.jpg","改善前の写真")] if (EXPORTS/file).exists())
    page = page.replace("<!--REFS-->",links)
    plates = ""
    for folder,label in (("Plate","Path Tracer・既定"),("Stream","Path Tracer・詳細"),("Light","Lumen")):
        name = deliver(transfer(folder,"sunrise")/"kai_0000.png","UE-"+folder+".png")
        plates += plate(name,label+"　/　稜線の朝")
    page = page.replace("<!--UE-->",plates)
    edit = ""
    for mode,label in (("draft","界・軽量"),("high","界・高画質")):
        edit += plate(deliver(ROOT/("kai-ridge-3-"+mode+".png"),"Edit-"+mode+".png"),label)
    page = page.replace("<!--EDIT-->",edit+plate("Print-4.jpg","Cycles・本撮り"))
    details = ""
    for i,label in [(6,"赤い糸"),(7,"鋼と霜"),(8,"押し雪")]:
        details += plate(deliver(still("Detail",i),f"Detail-{i}.png"),label)
    page = page.replace("<!--DETAIL-->",details)
    page = page.replace("<!--UEFILM-->",'<a href="Motion.mp4">MRQ の連続描画</a>')
    for name in ("Wind","Motion","Rush","Strike","MRQ","Spray"):
        assert sha(EXPORTS/(name+".mp4"))==read(EXPORTS/(name+".json"))["sha256"]
    for name in ("alpine.md","alpine-run.md"):
        deliver(Path("docs/research")/name,name)
    settings = {}
    for folder in ("Shape","Skin","Cloud","Print","Detail",*(f"Take{i}" for i,_,_ in MONTAGE)):
        source = ROOT/folder
        plan = read(source/"plan.json")
        settings[folder] = dict(plan={k:v for k,v in plan.items() if k not in ("base","tracks")},
                                device=read(source/"device.json"),plan_sha256=sha(source/"plan.json"))
    publish(json.dumps(settings,ensure_ascii=False,indent=2),"alpine-settings.json")
    publish(page,"KAI-SM03.html")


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
    html = html.replace("/*SERIES*/[]",json.dumps(items,ensure_ascii=False))
    html = html.replace("<!--ORIGINAL-->",'<a href="KAI-SM03.html">暁の連峰・六視点へ</a>')
    images = [plate(deliver(ROOT/("kai-6-"+k+".png"),"Kai-"+k+".png"),k) for k in ("draft","high")]
    html = html.replace("<!--DRAFT-->","".join(images)+plate("SM03-06.png","Cycles"))
    plates = ""
    for folder,label in (("Path","Path Tracer −1 EV"),("Kai","Lumen −1 EV"),
                         ("Plate","Path Tracer +2.5 EV"),("Light","Lumen +2.5 EV")):
        plates += plate(deliver(transfer(folder)/"kai_0000.png","A-"+folder+".png"),label)
    html = html.replace("<!--PLATES-->",plates)
    html = html.replace("<!--SPRAY-->",'　<a href="Spray.mp4">Niagara 試験（粒が大きく不採用）</a>')
    publish(html,"Angles.html")


def inspect_film():
    """Report candidates for visual inspection. No threshold certifies image quality."""
    import av
    import numpy as np

    movie_path = EXPORTS/"Wind.mp4"
    assert sha(movie_path)==read(movie_path.with_suffix(".json"))["sha256"]
    with av.open(str(movie_path)) as source:
        assert len(source.streams)==1 and source.streams.video[0].average_rate==24
        frames = source.decode(video=0)
        n = 0
        for i,start,end in MONTAGE:
            previous = None
            scores = []
            for k in range(start,end):
                frame = next(frames)
                assert (frame.width,frame.height,frame.format.name)==(1440,1440,"yuv420p")
                assert frame.pts*frame.time_base*24==n
                plane = frame.planes[0]
                y = np.frombuffer(plane,dtype=np.uint8,count=plane.line_size*frame.height)
                y = y.reshape(frame.height,-1)[:,:frame.width].astype(np.int16)
                if previous is not None:
                    delta = y-previous
                    scores.append((k,n,abs(delta.mean()),np.abs(delta).mean()))
                previous = y
                n += 1
            for col,label in [(2,"mean luma"),(3,"mean absolute difference")]:
                top = max(scores,key=lambda s:s[col])
                print(f"Take{i} max {label}: {top[col]:.4f}, local {top[0]}, film {top[1]}")
        assert n==FRAMES and next(frames,None) is None
        print("Decoded",n,"frames")


def finish(action):
    if action=="proof":
        movie("Strike")
    elif action=="rush":
        movie("Rush")
    elif action=="film":
        movie("Wind")
    elif action=="inspect-film":
        inspect_film()
    elif action=="screen":
        survey()
    elif action=="gallery":
        still_pack()
        comparison()
    elif action in ("mrq","plume","motion"):
        folder = "Spray" if action=="plume" else "Motion"
        paths = sorted(transfer(folder,"sunrise" if action=="motion" else "dawn").glob("*.png"))
        assert [p.name for p in paths]==["kai_%04d.png"%i for i in range(40)]
        render_movie(EXPORTS/("MRQ.mp4" if action=="mrq" else folder+".mp4"),paths)
    else:
        raise ValueError(action)
