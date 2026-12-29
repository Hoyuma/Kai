"""KAI-SM02. Lens tests. CLI built from the branch; the workspace is the private stage."""
from dawn_take import *


def cycles(cli,root):
    out=root.parent/"focus"
    out.mkdir(exist_ok=True)
    with session(cli,root) as c:
        resume(c,root,"locked")
        s=inspect(c)
        for i,dist,label in [(6,.69,"wool"),(6,1.14,"ice"),(7,.48,"steel"),(10,None,"pinhole")]:
            if (out/(label+".json")).exists():
                continue
            options=dict(**c.version,camera_id=s["cameras"][i]["id"],time=1.5,width=960,height=540)
            if dist:
                target=[-.49,.08,.16] if i==6 else [.11,.49,0]
                plan=c.call("world_plan_shot",**options,lens=dict(f_stop=3.5,focus_distance_m=dist),
                            target_m=target,shutter_deg=180,fps=24)
                save(out/(label+"-plan.json"),plan)
                options["lens"]=plan["lens"]
            shot=c.call("world_render",**options,samples=24,wait_seconds=45)
            while shot["status"] in ("queued","running"):
                shot=c.call("job_status",job_id=shot["id"],wait_seconds=40)
            save(out/(label+".json"),shot)
            print(label,shot["status"],shot.get("error"),shot.get("result"),flush=True)


if __name__=="__main__":
    cycles(*map(Path,sys.argv[1:3]))
