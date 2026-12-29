"""KAI-SM02. Measure ungraded 8-bit captures, keep figures separate from film."""
from dawn_cut import *


def rgb(p):
    return np.asarray(Image.open(p).convert("RGB"),dtype="f")


def delta(p,q):
    a,b=rgb(p),rgb(q)
    return dict(mae=float(np.abs(a-b).mean()),changed=int(np.any(a!=b,2).sum()),
                average=a.mean((0,1)).tolist(),sd=float(a.mean(2).std()))


def measure(root):
    ab=root/"ab"
    stats={}
    for i in range(5,13):
        stats[str(i)]={tag:delta(ab/f"{tag}-{i:02}.png",ab/f"dawn-{i:02}.png")
                       for tag in ("day","clear","reverse","dark","dawn")}
        stats[str(i)]["pbr"]=delta(root/f"pbr/shot{i}.png",root/f"stage/shot{i}.png")
    for i in [5,10,11]:
        stats[str(i)]["rime"]=delta(root/f"look/rime{i}.png",root/f"look/bare{i}.png")
    samples={}
    for p in sorted((root/"response").glob("*-0.png")):
        a=rgb(p).mean(2)
        rows=[]
        for k in range(4):
            y,x=np.ogrid[:720,:1280]
            cx=640+(k-1.5)*.29*50*720/24/math.hypot(1.58,.12)
            mask=(y-360)**2+(x-cx)**2<=99**2
            l=a[mask]
            rows.append([round(float(v),3) for v in (l.mean(),np.percentile(l,99.9),l.std(),l.max())])
        samples[p.stem]=rows
    for k,v in stats.items():
        print(k,{n:round(t["mae"],3) for n,t in v.items()},"sd clear / dawn",round(v["clear"]["sd"],2),round(v["dawn"]["sd"],2))
    print(samples)
    movie=[verified(root/"stage",*t) for t in CUTS]
    print("time",sum(x["render_ms"] for x in movie),sum(x["encode_ms"] for x in movie))
    save(root/"measured.json",dict(shots=stats,materials=samples,movie=movie))


if __name__=="__main__":
    measure(Path(sys.argv[1]))
