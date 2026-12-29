"""KAI-SM02. Final take, and controlled lighting on a disposable verified branch."""
from dawn_cut import *


def lock(c, root):
    resume(c,root,"look")
    cams=inspect(c)["cameras"]
    peak=cam("霜の峰",65,[-21,38,3],[-13,53,-13],[-142,107,-190],[-114,107,-214],3.1)
    red=cam("赤い糸",60,[-.99,.187,.78],[-.74,.176,.84],[-.49,.067,.13],[-.446,.067,.1],3.14)
    rock=cam("岩陰",61,[.31,.177,-1.13],[.375,.205,-1.23],[.94,.086,-.39],[1.14,.098,-.283],3.15)
    blade=cam("鋼",65,[.34,.69,.436],[.03,.62,.458],[.13,.499,0],[.105,.514,-.01],3.1)
    c.edit(*(dict(v,id=cams[i]["id"]) for i,v in [(5,peak),(6,red),(7,blade),(9,rock)]),
           dict(op="use_camera",camera_id=cams[10]["id"]))
    save(root/"locked.json",inspect(c))
    for i in [5,6,7,9,10]:
        for t in (1.5,2.5,4.9):
            capture(c,root.parent/"look",f"t{i:02}-{t}",i,t)
    rec=c.call("world_unreal_export",**c.version,time=1.5)
    save(root.parent/"sun.json",rec)


def branch(root):
    lab=root.parent/"control"
    lab.mkdir()
    for p in (root/TITLE).rglob("*"):
        rel=p.relative_to(root/TITLE)
        if p.is_file() and rel.parts[0] in ("project.json","project.json.bak","worlds","states","revisions","resources"):
            dest=lab/TITLE/rel
            dest.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(p,dest)
            assert sha(dest)==sha(p)
    shutil.copyfile(root/"locked.json",lab/"locked.json")
    return lab


def surface_controls(cli,root):
    out=root.parent/"ab"
    out.mkdir()
    lab=branch(root)
    with session(cli,lab) as c:
        resume(c,lab,"locked")
        for tag,delta in [("dawn",{}),("day",dict(sun_elevation_deg=34)),("clear",dict(haze=None)),
                          ("reverse",dict(sun_azimuth_deg=-76)),("dark",dict(ground_albedo=[.05]*3))]:
            if tag!="dawn":
                light(c,dict(FINAL,**delta))
            save(out/(tag+".json"),inspect(c))
            for i in [5,6,7,8,9,10,11,12]:
                capture(c,out,f"{tag}-{i:02}",i,1.5)
            if tag in ("dawn","day"):
                movie(c,out,tag+"-move",8,.5,2.5,1280)
        light(c,FINAL)
        for i in [6,8,10]:
            capture(c,out,"draft-%02d"%i,i,1.5,"draft")
        movie(c,out,"draft-move",8,.5,2.5,1280,"draft")
        capture(c,out,"return",10,1.5)
        assert sha(out/"return.png")==sha(out/"dawn-10.png")
    def two():
        for a,b,label in [("day","dawn","34 deg   /   6 deg"),("draft","dawn","Draft   /   High")]:
            def load_frames(k):
                return frames(lab/TITLE,read(out/(k+"-move.json")))
            for x,y in zip(load_frames(a),load_frames(b),strict=True):
                im=Image.new("RGB",(1920,612),(11,16,24))
                im.paste(x.resize((960,540)),(0,0))
                im.paste(y.resize((960,540)),(960,0))
                d=ImageDraw.Draw(im)
                for i,t in enumerate(label.split("   /   ")):
                    d.text((40+960*i,562),t,fill="white",font=ImageFont.load_default(size=26))
                yield im
    write_video(out/"compare.mp4",1920,612,two())


if __name__=="__main__":
    cli,root=map(Path,sys.argv[1:3])
    if sys.argv[3]=="lock":
        with session(cli,root) as c:
            lock(c,root)
    elif sys.argv[3]=="controls":
        surface_controls(cli,root)
