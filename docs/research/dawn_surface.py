"""KAI-SM02. Procedural linear maps for the SM01 GLB layout, no external textures."""
import io
import numpy as np
from PIL import Image
from dawn_take import *


def mapped(src, kind):
    count=struct.unpack_from("<I",src,12)[0]
    g=json.loads(src[20:20+count])
    buf=bytearray(src[28+count:])
    assert not g.get("textures") and len(g["buffers"])==1
    g.update(images=[],textures=[])
    def store(b):
        g["bufferViews"].append(dict(buffer=0,byteOffset=len(buf),byteLength=len(b)))
        buf.extend(b)
        buf.extend(b"\0"*(-len(buf)%4))
        return len(g["bufferViews"])-1
    def texture(arr):
        f=io.BytesIO()
        Image.fromarray((255*np.clip(arr,0,1)).astype("uint8")).save(f,format="PNG")
        g["images"].append(dict(bufferView=store(f.getvalue()),mimeType="image/png"))
        g["textures"].append(dict(source=len(g["images"])-1))
        return dict(index=len(g["textures"])-1)
    def data(i):
        a=g["accessors"][i]
        return np.frombuffer(buf,offset=g["bufferViews"][a["bufferView"]]["byteOffset"],
                             dtype="<f4",count=a["count"]*3).reshape(-1,3).copy()
    rng=np.random.default_rng(1407)
    N=512
    y,x=np.mgrid[:N,:N]/N
    def noise(n,m):
        # tiled bilinear lattice
        a=rng.standard_normal((n,m))
        i=(x*m).astype(int)
        j=(y*n).astype(int)
        f=x*m-i
        h=y*n-j
        def row(k):
            return (1-f)*a[k%n,i]+f*a[k%n,(i+1)%m]
        return (1-h)*row(j)+h*row(j+1)
    params=[]
    for i,m in enumerate(g["materials"]):
        name=m["name"]
        p=m["pbrMetallicRoughness"]
        tau=math.tau
        grain=noise(256,256)
        cloud=noise(8,8)
        lines=noise(42,7)
        w=noise(94,47)
        coarse=(.57*cloud+.33*lines+.15*w)
        if kind=="rock":
            # Fissures and discontinuous pale mineral bands, independent of light direction.
            ridge=np.abs(np.sin(tau*(y*3+x)+coarse*2))
            h=1.8*coarse+.45*grain+.65*ridge
            tint=.47+.19*coarse+.28*ridge
            rough=.86-.08*ridge
            span=28
            strength=3.2
        elif kind=="snow":
            h=.13*grain+.22*w+.61*lines+cloud
            tint=.95+.04*w+.03*cloud
            rough=.85+.09*lines
            span=1.61
            strength=.73
        elif name in ("Merino","Fleece"):
            h=np.sin(tau*32*x+.92*np.sin(tau*24*y))*.65+.42*np.sin(tau*48*y)+.33*grain
            tint=.62+.20*h+.09*cloud
            rough=.91+.04*grain
            span=.064
            strength=1.6
        else:
            h=.28*w+.09*grain+coarse
            tint=.68+.14*cloud+.12*lines+.12*w
            rough=.22+.086*lines
            span=.13 if kind=="cap" else 4
            strength=.47
            p["baseColorFactor"]=[.28,.56,.72,1]
        du=np.roll(h,-1,axis=1)-np.roll(h,1,axis=1)
        dv=np.roll(h,-1,axis=0)-np.roll(h,1,axis=0)
        normal=np.stack([-du*strength,-dv*strength,np.ones_like(h)],2)
        normal/=np.linalg.norm(normal,axis=2,keepdims=True)
        m["normalTexture"]=texture(.5+.5*normal)
        p["metallicRoughnessTexture"]=texture(np.stack([np.ones_like(h),rough,np.zeros_like(h)],2))
        p["roughnessFactor"]=1.
        p["baseColorTexture"]=texture(np.stack([tint,tint,tint],2).clip(0,1)**(1/2.2))
        params.append(span)
    for part in g["meshes"][0]["primitives"]:
        attr=part["attributes"]
        pts=data(attr["POSITION"])
        x,y,z=pts.T
        if kind=="rock":
            uv=np.stack([x+.57*z,y+.21*x+.14*z],1)
        elif kind=="cap":
            uv=np.stack([x+.63*z,y-.26*z],1)
        else:
            uv=np.stack([x,z+.38*y],1)
        uv=np.ascontiguousarray(uv/params[part["material"]],dtype="<f4")
        attr["TEXCOORD_0"]=len(g["accessors"])
        g["accessors"].append(dict(bufferView=store(uv.tobytes()),componentType=5126,count=len(pts),type="VEC2"))
    g["buffers"][0]["byteLength"]=len(buf)
    meta=json.dumps(g,separators=(",",":")).encode()
    meta+=b" "*(-len(meta)%4)
    return struct.pack("<4sIII4s",b"glTF",2,28+len(meta)+len(buf),len(meta),b"JSON")+meta+struct.pack("<I4s",len(buf),b"BIN")+buf


def upgrade(c,root):
    resume(c,root,"scout")
    s=inspect(c)
    ops=[]
    for k,i in (("cap",-1),("rock",0),("snow",2),("ice",1)):
        n=s["nodes"][i]
        src=c.project/"revisions"/n["revision_id"]/"display.glb"
        rel="imports/surface2-"+k+".glb"
        with (c.project/rel).open("xb") as f:
            f.write(mapped(src.read_bytes(),k))
        a=c.call("asset_import",asset_id=n["asset_id"],path=rel,note="KAI-SM02 表面 2 "+k)
        ops.append(dict(op="update",node_id=n["node_id"],revision_id=a["revision_id"]))
    c.edit(*ops)
    save(root/"pbr.json",inspect(c))


if __name__=="__main__":
    cli,root=map(Path,sys.argv[1:3])
    with session(cli,root) as c:
        upgrade(c,root)
        out=root.parent/"pbr"
        out.mkdir()
        shoot(c,out)
        for d in [2,4,8,11]:
            light(c,dict(DAWN,sun_elevation_deg=d))
            for i in [5,6,8,11]:
                capture(c,out,f"e{d:02}-{i:02}",i,1.34)
            save(out/f"e{d}.json",inspect(c))
