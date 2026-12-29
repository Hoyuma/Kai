"""KAI-SM02. A/B movies from matching frames, and actual optical focus samples."""
from dawn_cut import *


def clips(cli,root):
    lab=root.parent/"control"
    out=root.parent/"ab"
    anchor=read(root/"locked.json")
    with session(cli,lab) as c:
        c.project=lab/TITLE
        c.version=dict(world_id=anchor["world_id"])
        state=inspect(c)
        c.version["base_generation"]=state["generation"]
        for key in ("terrain","nodes","environment","cameras","motions","weather","impacts"):
            assert state[key]==anchor[key]
        movie(c,out,"after",6,0,2,1280)
        old=read(root/"scout.json")
        c.edit(*(dict(op="update",node_id=node["node_id"],revision_id=node["revision_id"])
                 for node in old["nodes"] if node["node_id"]==old["nodes"][-1]["node_id"]))
        movie(c,out,"before",6,0,2,1280)
        save(out/"before.json.state",inspect(c))
    def pair():
        for a,b in zip(*(frames(lab/TITLE,read(out/(tag+".json"))) for tag in ["before","after"]),strict=True):
            im=Image.new("RGB",(1920,612),(11,16,24))
            im.paste(a.resize((960,540)),(0,0))
            im.paste(b.resize((960,540)),(960,0))
            d=ImageDraw.Draw(im)
            for i,label in enumerate(("01    Base material","02    Woven relief + roughness")):
                d.text((40+960*i,562),label,fill="white",font=ImageFont.load_default(size=26))
            yield im
    write_video(out/"weave.mp4",1920,612,pair())


def focus(cli,root):
    out=root.parent/"rack"
    out.mkdir(exist_ok=True)
    with session(cli,root) as c:
        resume(c,root,"locked")
        s=inspect(c)
        for i in range(12):
            t=1.5+i/24
            opts=dict(**c.version,camera_id=s["cameras"][6]["id"],time=t,width=800,height=450)
            plan=c.call("world_plan_shot",**opts,lens=dict(f_stop=3.2,focus_distance_m=.68),
                        target_m=[-.49,.08,.16],shutter_deg=180,fps=24,rack=dict(start=1.5,end=1.5+11/24,to_m=1.22))
            # Compare the persisted lens scalars directly. A second JSON pass via job_status
            # changed the final decimal digit of a focus sample without changing any f32 bits.
            def matching(shot):
                return all(shot.get(k)==v for k,v in dict(world_id=s["world_id"],generation=s["generation"],
                           camera_id=opts["camera_id"],width=800,height=450,samples=16,head=plan["head"],
                           time=float(np.float32(t)),lens=plan["lens"]).items())
            found=[row["result"] for p in (c.project/"jobs").glob("*/job.json")
                   if (row:=read(p))["status"]=="succeeded" and matching(row["result"])]
            assert len(found)<=1
            if not found:
                job=c.call("world_render",**opts,lens=plan["lens"],samples=16,wait_seconds=45)
                while job["status"] in ("queued","running"):
                    job=c.call("job_status",job_id=job["id"],wait_seconds=35)
                assert job["status"]=="succeeded",job
                shot=read(c.project/"jobs"/job["id"]/"job.json")["result"]
                assert shot["sha256"]==job["result"]["sha256"]
            else:
                shot=found[0]
            assert matching(shot) and sha(c.project/shot["path"])==shot["sha256"],(t,shot,plan)
            path=out/f"step-{i:02}.json"
            if path.exists():
                assert read(path)["plan"]==plan and read(path)["shot"]["sha256"]==shot["sha256"]
            else:
                save(path,dict(shot=shot,plan=plan))
    def images():
        for p in sorted(out.glob("step-*.json")):
            row=read(p)
            for _ in range(4):
                yield Image.open(root/TITLE/row["shot"]["path"]).convert("RGB")
    write_video(out/"rack-x4.mp4",800,450,images())


if __name__=="__main__":
    cli,root=map(Path,sys.argv[1:3])
    if sys.argv[3]=="clips":
        clips(cli,root)
    elif sys.argv[3]=="rack":
        focus(cli,root)
