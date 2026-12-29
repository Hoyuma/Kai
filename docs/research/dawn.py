"""KAI-SM02. Build in a fresh lab from an authenticated local SM01 catalogue. Never edit the input."""
from pathlib import Path
import json, hashlib, sys, shutil, struct, math
import numpy as np
from contact_lab import session

TITLE = "薄明の雪稜 KAI-SM02"


def read(p):
    return json.loads(p.read_text(encoding="utf8"))


def save(p, data):
    with p.open("x", encoding="utf8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def equipment():
    """Ribbed wool cap with turned cuff, striated exposed ice. Right handed Y up."""
    parts = []
    tau = math.tau
    wool = ("Merino", [.59, .044, .014], .89)
    stripe = ("Fleece", [.94, .62, .26], .85)
    ice = ("Serac", [.14, .44, .61], .19)
    for section in range(4):
        rows, n = (32, 384) if section < 3 else (19, 80)
        v, u = np.mgrid[:rows+1, :n]
        a = u*tau/n
        h = v/rows
        if section == 3:
            r = (.1+.017*np.sin(4*a)+.008*np.cos(11*a+2*h)+.004*np.sin(a*23+h*3))*(1-.61*h**6)
            x = r*np.cos(a)+.27
            y = -.055+h*(.17+.035*np.sin(a*3)+.02*np.sin(9*a))
            z = r*np.sin(a)-.26
            mat = ice
            x[-1], y[-1], z[-1] = .27, .127, -.26
        else:
            ph = h*math.pi/2
            r = (.108*np.cos(ph) if section == 0 else .112+.003*np.sin(h*math.pi))
            r = r*(1+.017*np.sin(64*a+h*.4)+.02*np.cos(5*a+h))
            y = .034+.119*np.sin(ph) if section==0 else -.009+.06*h
            if section == 2:
                y = .024+.006*h
                r = .117*(1+.017*np.sin(64*a)+.02*np.cos(5*a))
            x, z = r*np.cos(a), r*np.sin(a)
            y += .007*np.cos(a*3+.4)*r/.11
            mat = stripe if section==2 else wool
        pos = np.stack([x,y,z],-1).reshape(-1,3).astype("<f4")
        i = np.arange(n*rows)
        j = i//n*n+(i+1)%n
        tri = np.vstack([np.stack([i,i+n,j],1),np.stack([j,i+n,j+n],1)])
        if section in (0,3):
            tri[tri>=rows*n]=rows*n
            tri=tri[tri[:,1]!=tri[:,2]]
        parts.append((pos,tri.astype("<u4"),mat))
    binary=bytearray()
    views,acc,prim,mats=[],[],[],[]
    def add(data, typ):
        views.append(dict(buffer=0,byteOffset=len(binary),byteLength=data.nbytes))
        binary.extend(data.tobytes())
        extra={} if typ=="SCALAR" else dict(min=data.min(0).tolist(),max=data.max(0).tolist())
        acc.append(dict(bufferView=len(views)-1,componentType=5125 if typ=="SCALAR" else 5126,
                        count=len(data),type=typ,**extra))
        return len(acc)-1
    for pts,tri,(name,color,rough) in parts:
        mats.append(dict(name=name,doubleSided=True,pbrMetallicRoughness=dict(
            baseColorFactor=[*color,1],metallicFactor=0,roughnessFactor=rough)))
        prim.append(dict(attributes=dict(POSITION=add(pts,"VEC3")),indices=add(tri.ravel(),"SCALAR"),material=len(mats)-1))
    gltf=dict(asset=dict(version="2.0"),scene=0,scenes=[dict(nodes=[0])],nodes=[dict(mesh=0)],
              meshes=[dict(primitives=prim)],buffers=[dict(byteLength=len(binary))],bufferViews=views,
              accessors=acc,materials=mats)
    meta=json.dumps(gltf).encode()
    meta+=b" "*(-len(meta)%4)
    return struct.pack("<4sIII4s",b"glTF",2,28+len(meta)+len(binary),len(meta),b"JSON")+meta+struct.pack("<I4s",len(binary),b"BIN")+binary


def build(cli, root, source, pre):
    catalog=read(source/"exports/KAI-SM01.json")
    w=next(w for w in catalog["worlds"] if w["generation"]==7)
    header=read(source/"project.json")
    assert catalog["project_id"]==header["id"] and header["head"]==catalog["scene"]
    assert all(header["worlds"][0][k]==w[k] for k in ("id","generation","head"))
    path=source/"worlds"/w["id"]/("%06d.json"%w["head"]["seq"])
    assert sha(path)==w["head"]["sha256"]
    with session(cli,source.parent) as c:
        c.project=source
        assert any(p["id"]==header["id"] for p in c.rpc("tools/call",dict(name="project_list",arguments={}))["structuredContent"]["projects"])
        assert any(p["world_id"]==w["id"] and p["generation"]==7 for p in c.call("world_list")["worlds"])
        s=c.call("world_inspect",world_id=w["id"],include_keyframes=True)
        assert not s["warnings"] and s["generation"]==7 and len(s["nodes"])==70
        assert sorted({n["revision_id"] for n in s["nodes"]})==w["fixed_revisions"]
    base=read(pre)["state"]
    assert base["world_id"]==w["id"] and base["generation"]==5
    assert [n["revision_id"] for n in s["nodes"]]==[n["revision_id"] for n in base["nodes"]]
    folder=root/TITLE
    if folder.exists():
        raise FileExistsError(folder)
    root.mkdir(parents=True,exist_ok=True)
    with session(cli,root) as c:
        c.project=folder
        c.call("project_create")
        assets={}
        revs={}
        for n in s["nodes"]:
            rev=n["revision_id"]
            if rev in assets:
                continue
            rec=next(m for m in catalog["models"] if m["id"]==rev)["record"]
            rp=source/rec["path"]
            assert sha(rp)==rec["sha256"]
            src=rp.with_name("display.glb")
            if src.exists():
                info=next(f for f in read(rp)["files"] if f["role"]=="display")
                assert src.name==info["name"] and src.stat().st_size==info["bytes"] and sha(src)==info["sha256"]
                rel="imports/"+rev+".glb"
                (folder/"imports").mkdir(exist_ok=True)
                shutil.copyfile(src,folder/rel)
                a=c.call("asset_import",path=rel,name=n["name"])
            else:
                a=c.call("mesh_create_primitive",name=n["name"],primitive=read(rp)["provenance"]["params"]["primitive"])
            assets[rev]=a["asset_id"]
            revs[rev]=a["revision_id"]
            if src.exists():
                assert sha(src)==sha(folder/"revisions"/revs[rev]/"display.glb")
        (folder/"imports/merino.glb").write_bytes(equipment())
        cap=c.call("asset_import",path="imports/merino.glb",name="朱のニット帽と青氷")
        world=c.call("world_create",name="薄明の雪稜")
        c.version=dict(world_id=world["world_id"],base_generation=world["generation"])
        def pose(node):
            return {k:node[k] for k in ("location","rotation_deg","scale")}
        ids=c.edit(*(dict(op="place",asset_id=assets[n["revision_id"]],**pose(n)) for n in s["nodes"]),
                   dict(op="set_terrain",terrain=s["terrain"]),dict(op="set_environment",environment=s["environment"]))
        axe=ids[3]
        cameras=[]
        for a in s["cameras"]:
            keys=[{k:v for k,v in f.items() if k!="scale"} for f in s["motions"].get(a["id"],[])]
            cameras.append(dict(op="set_camera",keyframes=keys,**{k:a[k] for k in
                           ("name","location","rotation_deg","near_m","exposure_ev","focal_length_mm","sensor_height_mm")}))
        cams=c.edit(*cameras)
        c.edit(dict(op="use_camera",camera_id=cams[0]),dict(op="update",node_id=axe,keyframes=base["motions"][s["nodes"][3]["node_id"]]),
               *(dict(op="set_usage",node_id=i,role="backdrop",partial=True,baked_light=False) for i in ids[:3]),
               dict(op="set_weather",**s["weather"]))
        c.edit(dict(op="bake_contact",**dict(s["impacts"][0]["input"],node_id=axe)))
        state=inspect(c)
        assert state["impacts"][0]["event"]==s["impacts"][0]["event"]
        assert all(np.allclose(n["location"],m["location"]) and n["revision_id"]==revs[m["revision_id"]]
                   for n,m in zip(state["nodes"],s["nodes"],strict=True))
        save(root/"baseline.json",dict(source=w,revisions=revs,world=state))


def inspect(c):
    return c.call("world_inspect",world_id=c.version["world_id"],include_keyframes=True)


if __name__=="__main__":
    build(*map(Path,sys.argv[1:]))
