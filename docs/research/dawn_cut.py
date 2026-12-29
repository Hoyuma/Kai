"""KAI-SM02. 24 fps, planar crop + colour timing; no motion synthesis."""
from dawn_finish import *
import av
from PIL import ImageDraw,ImageFont

CUTS=[("east",11,0,112),("scree",9,0,66),("yarn",6,0,53),
      ("strike",8,11,44),("steel",7,32,63),("print",12,64,108),
      ("light",5,0,106),("pass",10,0,120)]


def verified(root,name,i,start,stop):
    locked=read(root/"locked.json")
    shot=read(root.parent/"edit"/(name+".json"))
    want=dict(world_id=locked["world_id"],generation=locked["generation"],camera_id=locked["cameras"][i]["id"],
              fps=24,frames=stop-start,width=1920,height=1080,quality="high",format="mp4")
    if not all(shot[k]==v for k,v in want.items()) or abs(shot["start"]*24-start)>.0001:
        raise ValueError("Unexpected camera, timing or world: "+name)
    project=root/TITLE
    path=project/shot["path"]
    if path.parent.resolve()!=(project/"exports").resolve() or sha(path)!=shot["sha256"]:
        raise ValueError("Unexpected file: "+name)
    job=read(project/"jobs"/path.stem.replace("movie-","job_")/"job.json")
    header=read(project/"project.json")
    w=next(w for w in header["worlds"] if w["id"]==locked["world_id"])
    def same(a,b):
        if isinstance(a,dict):
            return a.keys()==b.keys() and all(same(a[k],b[k]) for k in a)
        if isinstance(a,list):
            return len(a)==len(b) and all(same(x,y) for x,y in zip(a,b))
        return a==b or (isinstance(a,float) and math.isclose(a,b,rel_tol=1e-15))
    if w["head"]!=job["params"]["head"] or not same(job["result"],shot) or job["status"]!="succeeded":
        raise ValueError("Unverified job: "+name)
    return shot


def record(c,root):
    resume(c,root,"locked")
    out=root.parent/"edit"
    out.mkdir(exist_ok=True)
    for name,i,start,stop in CUTS+[("side",12,6,94)]:
        p=out/(name+".json")
        if p.exists():
            verified(root,name,i,start,stop)
            continue
        movie(c,out,name,i,start/24,stop/24)


def grade(im, name, fraction):
    # Scope crop is fixed per take. Use the lower frame for the axe head.
    y={"steel":276,"yarn":200,"strike":270,"print":248,"light":88,"east":44}.get(name,138)
    a=im.crop((0,y,1920,y+804))
    # Channel curves, retaining blue in the shadows and copper in reflected highlights.
    lut=[]
    for black,warm,contrast in [(6,249,1.22),(10,243,1.20),(22,232,1.22)]:
        for v in range(256):
            t=v/255
            l=min(1,max(0,(t-.48)*contrast+.48))
            z=.70*l+.30*l*l*(3-2*l)
            lut.append(round((black+(warm-black)*z)*fraction))
    return a.point(lut)


def write_video(path,w,h,images):
    if path.exists():
        raise FileExistsError(path)
    with av.open(str(path),"w",options={"movflags":"+faststart"}) as file:
        st=file.add_stream("libx264",rate=24)
        st.cctx.width,st.cctx.height,st.cctx.pix_fmt=w,h,"yuv420p"
        st.cctx.options={"crf":"15","preset":"medium","threads":"6","color_primaries":"bt709",
                    "color_trc":"bt709","colorspace":"bt709"}
        for i,im in enumerate(images):
            assert im.size==(w,h)
            f=av.VideoFrame.from_image(im).reformat(format="yuv420p",dst_colorspace="ITU709")
            f.pts=i
            for packet in st.encode(f):
                file.mux(packet)
        for packet in st.encode():
            file.mux(packet)
    with av.open(str(path)) as check:
        assert len(check.streams)==1 and check.streams.video[0].average_rate==24
        for n,f in zip(range(i+1),check.decode(video=0),strict=True):
            assert (f.width,f.height)==(w,h) and f.pts*f.time_base*24==n
    print(path,i+1,sha(path),flush=True)


def edit(root):
    out=root.parent/"edit"
    def timeline():
        for name,i,start,stop in CUTS:
            info=verified(root,name,i,start,stop)
            for j,im in enumerate(frames(root/TITLE,info)):
                if (name=="yarn" and j>=22) or (name=="steel" and j<12):
                    continue
                f=min(1,j/15) if name=="east" else min(1,(stop-start-1-j)/20) if name=="pass" else 1
                yield grade(im,name,f)
    write_video(out/"Alpenglow.mp4",1920,804,timeline())


if __name__=="__main__":
    cli,root=map(Path,sys.argv[1:3])
    with session(cli,root) as c:
        record(c,root)
    edit(root)
