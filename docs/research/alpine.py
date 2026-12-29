"""KAI-SM03. Private lab controller, launched only via cargo xtask alpine."""
import os
import sys
import time
import subprocess
from pathlib import Path
from dawn import read, save, sha, session, shutil, math

ROOT = Path(os.environ["KAI_LAB"]).resolve()
CLI = Path(os.environ["KAI_LAB_CLI"])
WORKS = Path(os.environ["LOCALAPPDATA"])/"Kai/Works"
TITLE = "風刻の峠 KAI-SM03"
PROJECT = ROOT/TITLE
OLD = WORKS/"薄明の雪稜 KAI-SM02"
WORKER = Path("crates/kai-core/worker/kai_worker.py").resolve()


def inventory():
    with session(CLI, WORKS) as c:
        projects = c.rpc("tools/call", dict(name="project_list", arguments={}))["structuredContent"]["projects"]
        for name, gens in (("雪山研究 旧版 KAI-R12", [5]), ("雪山研究", [7,20]), (OLD.name,[17])):
            c.project = WORKS/name
            header = read(c.project/"project.json")
            assert any(p["id"] == header["id"] for p in projects)
            worlds = c.call("world_list")["worlds"]
            assert sorted(w["generation"] for w in worlds) == gens
            for w in worlds:
                state = c.call("world_inspect", world_id=w["world_id"], include_keyframes=True)
                rec = next(r for r in header["worlds"] if r["id"] == state["world_id"])
                assert state["generation"] == rec["generation"] and not state["warnings"]
                assert sha(c.project/"worlds"/rec["id"]/("%06d.json"%rec["head"]["seq"])) == rec["head"]["sha256"]
                save(ROOT/("old%d.json"%w["generation"]), state)
                print(name,rec["generation"],rec["head"])
    for rel, digest in read(ROOT.parent/"SM02/version17.json").items():
        assert sha(OLD/rel) == digest, rel


def setup():
    if PROJECT.exists():
        raise FileExistsError(PROJECT)
    s = read(ROOT/"old17.json")
    base = read(ROOT.parent/"summit.json")["state"]
    with session(CLI,ROOT) as c:
        c.project = PROJECT
        c.call("project_create")
        (PROJECT/"imports").mkdir(exist_ok=True)
        models = {}
        for n in s["nodes"]:
            rev = n["revision_id"]
            if rev in models:
                continue
            src = OLD/"revisions"/rev/"display.glb"
            rec = read(src.with_name("revision.json"))
            if src.exists():
                rel = "imports/"+rev+".glb"
                shutil.copyfile(src, PROJECT/rel)
                a = c.call("asset_import",path=rel,name=n["name"])
                assert sha(src)==sha(PROJECT/"revisions"/a["revision_id"]/"display.glb")
            else:
                a = c.call("mesh_create_primitive",name=n["name"],primitive=rec["provenance"]["params"]["primitive"])
            models[rev] = a["asset_id"]
        w = c.call("world_create",name="風刻の峠")
        c.version = dict(world_id=w["world_id"],base_generation=w["generation"])
        ops = [dict(op="place",asset_id=models[n["revision_id"]],
                    **{k:n[k] for k in ("location","rotation_deg","scale")}) for n in s["nodes"]]
        ids = c.edit(*ops,dict(op="set_terrain",terrain=s["terrain"]),
                     dict(op="set_environment",environment=read(ROOT/"old7.json")["environment"]))
        shots = []
        for a in s["cameras"]:
            keys = [{k:v for k,v in f.items() if k!="scale"} for f in s["motions"].get(a["id"],[])]
            shots.append(dict(op="set_camera",keyframes=keys,**{k:a[k] for k in
                             ("name","location","rotation_deg","near_m","exposure_ev","focal_length_mm","sensor_height_mm")}))
        yaw, pitch = map(math.radians, (2.94, -7.2))
        shots.append(dict(op="set_camera",name="稜線・縦位置",location=[0,1.46,2],
                          look_at=[math.sin(yaw),1.46+math.tan(pitch),2-math.cos(yaw)],
                          focal_length_mm=14.1414,sensor_height_mm=24,near_m=.025,exposure_ev=1.5))
        cams = c.edit(*shots)
        c.edit(dict(op="use_camera",camera_id=cams[-1]),
               *(dict(op="set_usage",node_id=i,role="backdrop",partial=True,baked_light=False) for i in ids[:3]))
        save(ROOT/"day.json",c.call("world_unreal_export",**c.version))
        c.edit(dict(op="set_environment",environment=s["environment"]),dict(op="set_weather",**s["weather"]),
               dict(op="update",node_id=ids[3],keyframes=base["motions"][base["nodes"][3]["node_id"]]),
               dict(op="use_camera",camera_id=cams[10]))
        c.edit(dict(op="bake_contact",**dict(s["impacts"][0]["input"],node_id=ids[3])))
        locked = c.inspect()
        save(ROOT/"locked.json",locked)
        assert locked["impacts"][0]["event"]==s["impacts"][0]["event"]
        save(ROOT/"dawn.json",c.call("world_unreal_export",**c.version,time=1.5))


def capture(survey=False):
    s = read(ROOT/("sunrise-state.json" if survey else "locked.json"))
    with session(CLI,ROOT) as c:
        c.project = PROJECT
        c.version = dict(world_id=s["world_id"],base_generation=s["generation"])
        assert c.inspect()==s
        for i in ([3,4,0,1,2,5] if survey else [13,5,6,7,8,9,10,4,12]):
            for quality in ["draft","high"]:
                prefix = "kai-ridge" if survey else "kai"
                p = ROOT/f"{prefix}-{i}-{quality}.png"
                if p.exists():
                    continue
                start = time.monotonic()
                data = c.call("world_capture",**c.version,camera_id=s["cameras"][i]["id"],time=1.5,
                              width=1024 if survey else 588 if i==13 else 1280,
                              height=1024 if survey else 1188 if i==13 else 720,quality=quality)
                with p.open("xb") as f:
                    f.write(data)
                print(p.name, time.monotonic()-start, sha(p),flush=True)


def heavy(args, folder, log):
    import msvcrt
    lock = Path(os.environ["KAI_LAB_LOCK"])
    with lock.open("a+b") as f, log.open("xb") as stream:
        f.seek(0)
        msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
        subprocess.run(args,cwd=folder,check=True,stdout=stream,stderr=subprocess.STDOUT)


def check_frame(record, plan):
    from PIL import Image
    row = read(record)
    if not isinstance(row,dict) or not isinstance(row.get("file"),str):
        raise ValueError("missing receipt")
    path = record.parent/row["file"]
    if (path.parent!=record.parent or not path.name.startswith(record.stem+"-") or path.is_symlink()
            or record.stem!="%02d-%04d"%(row["camera"],row["frame"]) or row["samples"]!=plan["samples"]
            or sha(path)!=row["sha256"] or row["plan"]!=sha(record.parent/"plan.json")):
        raise ValueError("frame changed "+record.stem)
    with path.open("rb") as f:
        header = f.read(26)
        if header[24:26] != bytes((16,2)):
            raise ValueError("Expected 16 bit RGB")
    with Image.open(path) as im:
        if im.size!=(plan["width"],plan["height"]) or im.format!="PNG":
            raise ValueError(path)
        im.verify()
    with Image.open(path) as im:
        im.load()
    return path


def check_tracks(meta,tracks):
    assert tracks.with_suffix(".sha256").read_text("ascii")==sha(tracks), "Run the Rust evaluator first"
    data = read(tracks)
    m = read(meta)
    assert data["transfer"]==sha(meta) and data["fps"]==24 and len(data["frames"])==120
    for i,f in enumerate(data["frames"]):
        assert abs(f["t"]-i/24)<1e-6 and f["marked"]==(i>=30)
        assert len(f["grains"])==len(set(g[0] for g in f["grains"]))
        assert all(0<=g[0]<144 and 0<g[2]<.005 for g in f["grains"])
    # UE centimetres and full diameters, sampled at the independently exported v2 instant.
    f = data["frames"][36]
    rows = [a for a in m["actors"] if a["owner"]=="@grain"]
    assert len(rows)==len(f["grains"])==m["effects"]["grains"]
    for (_, (x,y,z), r),a in zip(f["grains"],rows,strict=True):
        assert math.dist(a["origin_cm"],[-100*z,100*x,100*y])<.001
        assert max(abs(200*r-b) for b in a["size_cm"])<.001
    for ((x,y,z),_),c in zip(f["cameras"],m["camera_targets"],strict=True):
        assert math.dist(m["actors"][c["index"]]["origin_cm"],[-100*z,100*x,100*y])<.001


def invalidate(stage):
    """Keep the failed image and its receipt. Never erase or replace a verified frame."""
    name,key = stage.split(":")[1:]
    import re
    if not name.isalnum() or not re.fullmatch(r"[0-9]{2}-[0-9]{4}",key):
        raise ValueError("name or frame")
    folder = ROOT/name
    if folder.is_symlink() or folder.is_junction() or folder.resolve().parent!=ROOT:
        raise ValueError("unexpected directory")
    plan = read(folder/"plan.json")
    i,k = map(int,key.split("-"))
    start,end = plan["ranges"][str(i)]
    if plan["mode"]!="alpine" or not start<=k<end:
        raise ValueError(key)
    record = folder/(key+".json")
    try:
        check_frame(record,plan)
    except (KeyError,TypeError,ValueError,OSError):
        record.rename(record.with_suffix(".rejected-%d.json"%time.time_ns()))
        return
    raise ValueError("verified frame")


def cycles(stage):
    name, light, style, width, height, samples, ids, frames = stage.split(":")
    terrain = ("ridge","horn","pass","saddle","sunrise")
    valid = ("clay","surface","master","raw") if light in terrain else ("raw","master")
    if not name.isalnum() or light not in ("day","dawn",*terrain) or style not in valid:
        raise ValueError(stage)
    rec = read(ROOT/(light+".json"))
    meta = PROJECT/rec["path"]
    assert sha(meta)==rec["transfer_id"] and sha(PROJECT/rec["glb"])==read(meta)["glb_sha256"]==rec["sha256"]
    plans = dict(mode="alpine", base=str(meta), transfer=rec["transfer_id"], style=style,
                 width=int(width),height=int(height),samples=int(samples),cameras=list(map(int,ids.split(","))),
                 worker=sha(WORKER),blender=sha(Path(os.environ["KAI_BLENDER"])))
    cuts = {11:[0,96],9:[0,96],6:[0,22],8:[22,43],7:[43,64],12:[64,120],5:[0,84],10:[0,108]}
    if light in terrain:
        plans["arete"] = True
        cuts = {0:[0,96],1:[32,116],2:[0,72],3:[33,117],4:[43,116],5:[0,72],6:[0,36],8:[19,43]}
    if not (64<=plans["width"]<=4096 and 64<=plans["height"]<=4096 and 1<=plans["samples"]<=4096):
        raise ValueError("scene limits")
    cams = plans["cameras"]
    if len(set(cams))!=len(cams) or not set(cams)<=set(range(14)):
        raise ValueError("cameras")
    if frames=="still":
        plans["ranges"] = {str(i):[0,1] for i in cams}
    else:
        if light=="day" or style!="master":
            raise ValueError("motion requires master dawn")
        tracks = ROOT/(light+"-tracks.json" if plans.get("arete") else "tracks.json")
        check_tracks(meta,tracks)
        plans.update(tracks=str(tracks),strip_sha=sha(tracks))
        plans["ranges"] = {str(i):cuts[i] if frames=="cut" else list(map(int,frames.split("-"))) for i in cams}
    for start,end in plans["ranges"].values():
        if not 0<=start<end<=120:
            raise ValueError("invalid range")
    folder = ROOT/name
    folder.mkdir(exist_ok=True)
    if folder.is_symlink() or folder.is_junction() or folder.resolve().parent!=ROOT:
        raise ValueError("unexpected directory")
    task = folder/"plan.json"
    if task.exists():
        assert read(task)==plans
    else:
        save(task,plans)
    pending = []
    for i,(start,end) in plans["ranges"].items():
        for k in range(start,end):
            record = folder/("%02d-%04d.json"%(int(i),k))
            if not record.exists():
                pending.append(record.stem)
                continue
            check_frame(record, plans)
    required = (len(pending)+1)*plans["width"]*plans["height"]*8
    print(name, "pending",len(pending),"budget bytes",required,flush=True)
    if not pending:
        return
    used = sum(p.stat().st_size for p in ROOT.rglob("*") if p.is_file())
    if used+required>35*2**30 or shutil.disk_usage(folder).free<required+10*2**30:
        raise OSError("capacity")
    heavy([os.environ["KAI_BLENDER"],"--background","--factory-startup","--offline-mode","--disable-autoexec",
           "-t","6","--python-exit-code","1","-P",WORKER,"--",task],folder,folder/f"{time.time_ns()}.log")
    for key in pending:
        check_frame(folder/(key+".json"),plans)


def patch(target):
    """Only the original terrain is needed to switch contact states in UE."""
    import json
    import struct
    rec = read(ROOT/"day.json")
    meta = PROJECT/rec["path"]
    assert sha(meta)==rec["transfer_id"] and sha(PROJECT/rec["glb"])==read(meta)["glb_sha256"]
    assert read(meta)["terrain"]==read(target)["terrain"]
    b = (PROJECT/rec["glb"]).read_bytes()
    length = struct.unpack_from("<I",b,12)[0]
    g = json.loads(b[20:20+length])
    for key,limit in dict(accessors=10,bufferViews=13,images=3,textures=3,materials=1,nodes=1,meshes=1).items():
        g[key] = g[key][:limit]
    g.pop("cameras")
    g["scenes"] = [dict(nodes=[0])]
    g["nodes"][0]["name"] = g["meshes"][0]["name"] = "KaiMeshBefore"
    end = max(v["byteOffset"]+v["byteLength"] for v in g["bufferViews"])
    payload = b[28+length:28+length+end]
    payload += bytes(-len(payload)%4)
    g["buffers"][0]["byteLength"] = len(payload)
    text = json.dumps(g).encode()
    text += b" "*(-len(text)%4)
    data = struct.pack("<4sIII4s",b"glTF",2,len(text)+len(payload)+28,len(text),b"JSON")
    data += text+struct.pack("<I4s",len(payload),b"BIN")+payload
    result = ROOT/"snow.glb"
    if not result.exists():
        with result.open("xb") as f:
            f.write(data)
    assert result.read_bytes()==data
    return result


def unreal(stage):
    source = "sunrise" if stage.startswith("sun-") else "dawn"
    stage = stage.removeprefix("sun-")
    folder = ROOT/"Summit"
    project = folder/"Summit.uproject"
    if not folder.exists():
        (folder/"Config").mkdir(parents=True)
        (folder/"Content").mkdir()
        save(project,dict(FileVersion=3,EngineAssociation="5.9",Plugins=[
            dict(Name=k,Enabled=True) for k in ("PythonScriptPlugin","EditorScriptingUtilities",
                "InterchangeEditor","SequencerScripting","MovieRenderPipeline","Niagara")]))
        with (folder/"Config/DefaultEngine.ini").open("x") as ini:
            ini.write("""[/Script/EngineSettings.GameMapsSettings]
EditorStartupMap=/Engine/Maps/Entry
[/Script/WindowsTargetPlatform.WindowsTargetSettings]
DefaultGraphicsRHI=DefaultGraphicsRHI_DX12
+D3D12TargetedShaderFormats=PCD3D_SM6
[/Script/Engine.RendererSettings]
r.SkinCache.CompileShaders=True
r.RayTracing=True
r.PathTracing=True
r.GenerateMeshDistanceFields=True
r.DynamicGlobalIlluminationMethod=1
r.ReflectionMethod=1
r.Shadow.Virtual.Enable=1
r.Lumen.HardwareRayTracing=True
r.DefaultFeature.AutoExposure.ExtendDefaultLuminanceRange=True
[/Script/AndroidFileServerEditor.AndroidFileServerRuntimeSettings]
bEnablePlugin=False
""")
    rec = read(ROOT/(source+".json"))
    meta = PROJECT/rec["path"]
    assert sha(meta)==rec["transfer_id"]
    os.environ.update(KAI_UNREAL_MANIFEST=str(meta),KAI_UNREAL_ID=rec["transfer_id"],
                      KAI_UNREAL_PREVIEW="1",KAI_UNREAL_VERIFY=str(int(stage=="ueverify")),
                      KAI_UNREAL_ALPINE=stage,KAI_UNREAL_RELIEF=source)
    if stage in ("uebake","uecheck","ueprobe","uespray"):
        tracks = ROOT/("sunrise-tracks.json" if source=="sunrise" else "tracks.json")
        check_tracks(meta,tracks)
        tile = patch(meta)
        os.environ.update(KAI_UNREAL_TRACKS=str(tracks),KAI_UNREAL_TRACKS_SHA=sha(tracks),
                          KAI_UNREAL_PATCH=str(tile),KAI_UNREAL_PATCH_SHA=sha(tile))
    used = sum(p.stat().st_size for p in ROOT.rglob("*") if p.is_file())
    if used>30*2**30 or shutil.disk_usage(ROOT).free<15*2**30:
        raise OSError("UE needs headroom")
    key = "Transfer_"+rec["transfer_id"][:24]
    ue = "/Game/Kai/"+key
    log = ROOT/(source+stage+str(time.time_ns())+".log")
    args = [os.environ["KAI_UE"],project]
    renders = dict(uepath=("Path","KaiScene","KaiSequence",1),uelumen=("Kai","KaiScene","KaiSequence",1),
                   uestream=("Stream","KaiRidge","KaiSummit",1),
                   uefx=("Motion","KaiAction","KaiFX",40),ueplume=("Spray","KaiPlume","KaiBurst",40),
                   ueplate=("Plate","KaiRidge","KaiSummit",1),uelight=("Light","KaiRidge","KaiSummit",1))
    if stage in renders:
        label,scene,seq,count = renders[stage]
        preset = "KaiPreview" if label=="Kai" else "Kai"+label
        if (folder/"Saved/MovieRenders"/label/key).exists():
            raise FileExistsError(stage)
        args += [ue+"/"+scene,"-game",f"-LevelSequence={ue}/{seq}.{seq}",
                 f"-MoviePipelineConfig={ue}/{preset}.{preset}","-windowed","-resx=1280","-resy=720"]
        if stage=="uestream":
            args += ["-ExecCmds=r.RayTracing.Nanite.Mode 1,r.RayTracing.Nanite.Mode"]
    elif stage in ("ueimport","ueverify","ueconfig","uebake","uecheck","uegrade","uechaos","ueprobe","uespray","uefine"):
        args += ["-ExecutePythonScript="+str(Path("adapters/unreal/kai_import.py").resolve()),"-NoAssetRegistryCache"]
    else:
        raise ValueError(stage)
    heavy(args+["-RenderOffscreen","-unattended","-noanalytics","-NoSound","-NoP4","-NoLiveCoding",
                "-corelimit=6","-abslog="+str(log)],folder,ROOT/("stdout"+log.name))
    from PIL import Image
    report = log.read_text(encoding="utf8",errors="replace")
    for error in ("LogPython: Error:", "Fatal error:", "MoviePipeline: Error:"):
        if error in report:
            raise RuntimeError(log)
    if stage in renders:
        if stage=="uestream" and 'r.RayTracing.Nanite.Mode = "1"' not in report:
            raise RuntimeError("No log confirmation for streamed ray geometry")
        outputs = sorted((folder/"Saved/MovieRenders"/label/key).glob("*.png"))
        assert [p.name for p in outputs]==["kai_%04d.png"%i for i in range(count)]
        for path in outputs:
            with Image.open(path) as im:
                assert im.size==(1280,720)
                im.verify()
    else:
        marker = dict(uegrade="Kai ridge +2.5 EV",uechaos="Kai collision surfaces verified",uefine="Kai KaiStream render",
                      ueprobe="Kai Niagara burst frame",uespray="Kai Niagara burst frame",
                      ueconfig="Kai KaiPath render",ueverify="Kai verified ",uebake="Kai motion ",
                      uecheck="Kai sampled 40 frames",ueimport="Kai map ")[stage]
        assert marker in report, log


if __name__=="__main__":
    if not os.environ.get("KAI_TURN_HELD") or not __debug__:
        raise RuntimeError("cargo xtask alpine を使ってください")
    for stage in sys.argv[1:]:
        if stage=="edit":
            capture(True)
        elif stage=="vault":
            from alpine_vault import archive
            archive(ROOT,PROJECT)
        elif stage=="readback":
            from alpine_vault import verify_works
            verify_works(ROOT,PROJECT,CLI,WORKS)
        elif stage=="lineage":
            from arete import lineage
            lineage(ROOT,PROJECT)
        elif stage=="sunrise":
            from arete import survey
            survey(ROOT,PROJECT,CLI)
        elif stage=="saddle":
            from arete import add_spurs
            add_spurs(ROOT,PROJECT,CLI)
        elif stage=="pass":
            from arete import revise
            revise(ROOT,PROJECT,CLI,"horn","pass")
        elif stage=="horn":
            from arete import revise
            revise(ROOT,PROJECT,CLI,"ridge","horn")
        elif stage=="ridge":
            from arete import build
            build(ROOT,PROJECT,CLI)
        elif stage=="massif":
            from arete import mountain
            target = PROJECT/"imports/arete.glb"
            if target.exists() or shutil.disk_usage(ROOT).free < 12*2**30:
                raise RuntimeError("original exists or disk budget")
            raw = mountain()
            with target.open("xb") as f:
                f.write(raw)
            print(sha(target))
        elif stage in ("film","gallery","proof","mrq","rush","screen","plume","motion"):
            from alpine_finish import finish
            finish(stage)
        elif stage.startswith(("ue","sun-ue")):
            unreal(stage)
        elif stage.startswith("repair:"):
            invalidate(stage)
        elif ":" in stage:
            cycles(stage)
        else:
            {"inventory":inventory, "setup":setup, "capture":capture}[stage]()
