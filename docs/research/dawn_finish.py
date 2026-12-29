"""SM02. Editorial tests of snow coverage and sunrise. Only in an isolated project."""
from dawn_surface import *


def rime(src):
    count=struct.unpack_from("<I",src,12)[0]
    g=json.loads(src[20:20+count])
    buf=bytearray(src[28+count:])
    def array(i,dtype):
        a=g["accessors"][i]
        return np.frombuffer(buf,dtype=dtype,offset=g["bufferViews"][a["bufferView"]]["byteOffset"],
                             count=a["count"]*(1 if a["type"]=="SCALAR" else 3)).reshape(-1,3).copy()
    prim=g["meshes"][0]["primitives"]
    original=len(g["materials"])
    for i,m in enumerate(list(g["materials"])):
        for color,rough in [([.28,.36,.46,1],.68),([.83,.89,.94,1],.93)]:
            p=dict(m["pbrMetallicRoughness"],baseColorFactor=color,roughnessFactor=rough)
            g["materials"].append(dict(name="霜 "+str(len(g["materials"])),pbrMetallicRoughness=p,
                                       normalTexture=dict(m["normalTexture"],scale=.68)))
    for part in list(prim):
        pts=array(part["attributes"]["POSITION"],"<f4")
        faces=array(part["indices"],"<u4")
        a,b,d=pts[faces.T]
        n=np.cross(b-a,d-a)
        n/=np.linalg.norm(n,axis=1,keepdims=True)
        x,y,z=((a+b+d)/3).T
        settle=n[:,1]+.13*n[:,0]+.06*np.sin(y*.23+z*.18)+.08*np.sin(x*.83-z*.16)+.00037*y
        key=(settle>.29).astype(int)+(settle>.46).astype(int)
        for k in (0,1,2):
            sub=faces[key==k].ravel()
            g["bufferViews"].append(dict(buffer=0,byteOffset=len(buf),byteLength=sub.nbytes))
            buf.extend(sub.tobytes())
            g["accessors"].append(dict(bufferView=len(g["bufferViews"])-1,componentType=5125,count=len(sub),type="SCALAR"))
            if k:
                prim.append(dict(part,indices=len(g["accessors"])-1,material=original+part["material"]*2+k-1))
            else:
                part["indices"]=len(g["accessors"])-1
    g["buffers"][0]["byteLength"]=len(buf)
    meta=json.dumps(g,separators=(",",":")).encode()
    meta+=b" "*(-len(meta)%4)
    return struct.pack("<4sIII4s",b"glTF",2,28+len(meta)+len(buf),len(meta),b"JSON")+meta+struct.pack("<I4s",len(buf),b"BIN")+buf


FINAL=dict(DAWN,sky_intensity=1.56,ground_albedo=[.69,.77,.88],haze=dict(visibility_km=6.5,height_m=360))
NEW=[
    cam("霜の峰",67,[-9,43,3],[21,60,-13],[-75,91,-184],[-21,113,-230],3.1),
    cam("赤い糸",57,[-.96,.205,.67],[-.64,.197,.78],[-.45,.067,.13],[-.416,.056,.12],3.0),
    cam("鋼",68,[.39,.49,.5],[.178,.53,.46],[.125,.497,0],[.138,.497,-.01],3.3),
    cam("衝撃",48,[-.092,.163,.634],[.20,.134,.62],[0,.106,-.02],[0,.047,0],3.4),
    cam("岩陰",53,[.15,.148,-.075],[.47,.22,.17],[1,.038,-.472],[1.5,.132,-.7],3.1),
    cam("山の背",47,[-35,46,61],[-10,54,30],[9,70,-71],[18,89,-98],3.25),
    cam("東の雲海",54,[4,56,-67],[34,75,-21],[180,84,-143],[225,127,-57],2.14),
    cam("接点",56,[.61,.108,-.016],[.56,.119,.137],[0,.079,0],[0,.073,0],3.0)]


def design(c,root):
    out=root.parent/"look"
    out.mkdir()
    s=read(root.parent/"pbr/e11.json")
    c.project=root/TITLE
    c.version=dict(world_id=s["world_id"],base_generation=s["generation"])
    assert inspect(c)==s
    rock=s["nodes"][0]
    path="imports/rime.glb"
    with (c.project/path).open("xb") as f:
        f.write(rime((c.project/"revisions"/rock["revision_id"]/"display.glb").read_bytes()))
    a=c.call("asset_import",asset_id=rock["asset_id"],path=path,note="KAI-SM02 着霜と風下の雪")
    cams=[dict(v,id=t["id"]) for v,t in zip(NEW,s["cameras"][5:],strict=True)]
    c.edit(*cams,dict(op="set_environment",environment=DAWN))
    for i in [5,10,11]:
        capture(c,out,"bare%d"%i,i,1.34)
    c.edit(dict(op="update",node_id=rock["node_id"],revision_id=a["revision_id"]))
    for i in [5,10,11]:
        capture(c,out,"rime%d"%i,i,1.34)
    light(c,FINAL)
    save(root/"look.json",inspect(c))
    for i in range(5,13):
        for t in [0,1.34,2.65,4.95]:
            capture(c,out,"s%02d-%02d"%(i,round(t*10)),i,t)


if __name__=="__main__":
    cli,root=map(Path,sys.argv[1:3])
    with session(cli,root) as c:
        design(c,root)
