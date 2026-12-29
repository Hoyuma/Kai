"""Lighting controls, alternate angles and editable camera tracks."""
from dawn import *
from contact_lab import frames
from PIL import Image
import io

DAWN = dict(sun_elevation_deg=6, sun_azimuth_deg=76, aerosol=.58, altitude_m=3300,
            sky_intensity=1.15, haze=dict(visibility_km=4,height_m=420))


def cam(name,lens,eye,end,to,look,ev=3.3,seconds=5):
    return dict(op="set_camera",name=name,near_m=.005,focal_length_mm=lens,sensor_height_mm=24,
                exposure_ev=ev,location=eye,look_at=to,keyframes=[
                    dict(time=t,location=p,look_at=a,ease="smooth")
                    for t,p,a in [(0,eye,to),(seconds,end,look)]])


SHOTS = [
    cam("黎明",43,[-4,26,4],[3,32,-7],[-90,62,-180],[-18,75,-200]),
    cam("氷と編地",48,[-.76,.245,.54],[-.4,.18,.58],[-.42,.067,.12],[-.34,.08,.06]),
    cam("刃先",61,[.34,.58,.46],[.12,.60,.48],[.1,.49,0],[.12,.48,0]),
    cam("雪を打つ",43,[-.41,.138,.53],[-.23,.085,.59],[0,.13,0],[0,.057,0]),
    cam("露岩",48,[-.34,.24,.82],[.18,.37,.90],[-1.32,.09,.01],[-1.4,.14,.05]),
    cam("風の峠",36,[.6,.78,-1.1],[.95,2.15,-3.3],[1.2,.95,-4],[1.28,2.95,-7]),
    cam("東の空",31,[5,67,-42],[12,73,-54],[185,115,-85],[192,104,-45]),
    cam("横から",46,[.55,.18,.02],[.56,.165,.17],[0,.08,0],[0,.08,0])]


def light(c,e):
    c.edit(dict(op="set_environment",environment=e))


def capture(c,out,label,idx,t=1.5,quality="high",width=1280):
    a=inspect(c)["cameras"][idx]
    pic=c.call("world_capture",**c.version,camera_id=a["id"],time=t,width=width,height=width*9//16,quality=quality)
    with (out/(label+".png")).open("xb") as f:
        f.write(pic)
    arr=np.asarray(Image.open(io.BytesIO(pic)).convert("RGB"))
    print(label,arr.mean((0,1)).round(2),np.percentile(arr,[1,50,99]),flush=True)


def setup(c,root):
    state=read(root/"baseline.json")["world"]
    c.project=root/TITLE
    c.version=dict(world_id=state["world_id"],base_generation=state["generation"])
    assert inspect(c)==state
    capture(c,root,"base",3)
    light(c,DAWN)
    capture(c,root,"low",3)
    cap=next(x["id"] for x in read(c.project/"states/000008.json")["assets"] if "朱" in x["name"])
    ids=c.edit(*(SHOTS+[dict(op="place",asset_id=cap,location=[-.49,-.014,.16],rotation_deg=[-5,0,0])]))
    c.edit(dict(op="use_camera",camera_id=ids[0]))
    save(root/"scout.json",inspect(c))


def resume(c,root,name):
    state=read(root/(name+".json"))
    c.project=root/TITLE
    c.version=dict(world_id=state["world_id"],base_generation=state["generation"])
    assert inspect(c)==state


def shoot(c,out):
    for i in range(5,13):
        capture(c,out,"shot%d"%i,i,1.34)


def movie(c,out,name,i,start,end,w=1920,q="high"):
    state=inspect(c)
    shot=c.call("world_movie",world_id=state["world_id"],camera_id=state["cameras"][i]["id"],
                start=start,end=end,width=w,height=w*9//16,quality=q,fps=24,wait_seconds=45)
    while shot["status"] in ("queued","running"):
        shot=c.call("job_status",job_id=shot["id"],wait_seconds=40)
    assert shot["status"]=="succeeded",shot
    result=shot["result"]
    assert result["generation"]==state["generation"]
    save(out/(name+".json"),result)
    for j,img in zip(range(round(24*(end-start))),frames(c.project,result),strict=True):
        assert img.size==(w,w*9//16)
    print(name,result["path"],result["frames"],flush=True)


if __name__=="__main__":
    cli,root=map(Path,sys.argv[1:3])
    with session(cli,root) as c:
        if sys.argv[3]=="setup":
            setup(c,root)
        else:
            resume(c,root,sys.argv[3])
        shoot(c,root)
