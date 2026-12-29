"""KAI-SM02. Identical geometry and albedo per pair. Only the response changes."""
from dawn_cut import *


def sphere(name, base, roughness, metal, surface):
    y,x=np.mgrid[:97,:193]
    angle=x*math.tau/192
    t=y*math.pi/96
    xyz=np.stack([np.sin(t)*np.cos(angle),np.cos(t),np.sin(t)*np.sin(angle)],2).reshape(-1,3).astype("<f4")
    j=np.arange(96*193)
    j=j[j%193!=192]
    a,b=j[j<95*193],j[j>=193]
    f=np.vstack([np.stack([a,a+1+193,a+193],1),np.stack([b,b+1,b+194],1)]).astype("<u4")
    data=bytearray()
    views=[]
    def store(raw):
        views.append(dict(buffer=0,byteOffset=len(data),byteLength=len(raw)))
        data.extend(raw)
        data.extend(b"\0"*(-len(data)%4))
        return len(views)-1
    acc=[]
    for p in [xyz*.125,xyz,np.stack([x/192,y/96],2).astype("<f4").reshape(-1,2),f.ravel()]:
        acc.append(dict(bufferView=store(p.tobytes()),componentType=5125 if p.ndim==1 else 5126,
                        count=len(p),type="SCALAR" if p.ndim==1 else "VEC%d"%p.shape[1],
                        **(dict(min=p.min(0).tolist(),max=p.max(0).tolist()) if p.ndim==2 else {})))
    m=dict(name=name,pbrMetallicRoughness=dict(baseColorFactor=[*base,1],metallicFactor=metal,roughnessFactor=roughness))
    prim=dict(attributes=dict(POSITION=0,NORMAL=1,TEXCOORD_0=2),indices=3,material=0)
    g=dict(asset=dict(version="2.0"),scene=0,scenes=[dict(nodes=[0])],nodes=[dict(mesh=0)],
           meshes=[dict(primitives=[prim])],materials=[m],accessors=acc,bufferViews=views)
    if surface:
        v,u=np.mgrid[:512,:512]/512
        rng=np.random.default_rng(88)
        h=rng.normal(0,.21,size=u.shape) if surface=="snow" else .38*np.sin(128*math.pi*u+np.sin(64*math.pi*v))+.4*np.cos(96*math.pi*v)
        a=np.stack([np.roll(h,1,1)-h,np.roll(h,1,0)-h,np.ones_like(h)],2)
        a/=np.linalg.norm(a,axis=2,keepdims=True)
        out=io.BytesIO()
        Image.fromarray(((.5+.5*a)*255).astype("uint8")).save(out,format="PNG")
        g.update(textures=[dict(source=0)],images=[dict(bufferView=store(out.getvalue()),mimeType="image/png")])
        m["normalTexture"]=dict(index=0)
    g["buffers"]=[dict(byteLength=len(data))]
    meta=json.dumps(g,separators=(",",":")).encode()
    meta+=b" "*(-len(meta)%4)
    return struct.pack("<4sIII4s",b"glTF",2,28+len(meta)+len(data),len(meta),b"JSON")+meta+struct.pack("<I4s",len(data),b"BIN")+data


def test(cli,root):
    root.mkdir()
    with session(cli,root) as c:
        c.call("project_create")
        (c.project/"imports").mkdir(exist_ok=True)
        work=c.call("world_create",name="Response")
        c.version=dict(world_id=work["world_id"],base_generation=work["generation"])
        ops=[]
        for name,color,r,m,normal in [("Snow",[.85]*3,.88,0,"snow"),("Resin",[.85]*3,.17,0,None),
                                      ("Weave",[.40,.29,.17],.85,0,"weave"),("Metal",[.40,.29,.17],.21,.98,None)]:
            path="imports/"+name+".glb"
            (c.project/path).write_bytes(sphere(name,color,r,m,normal))
            tag=c.call("asset_import",path=path,name=name)
            ops.append(dict(op="place",asset_id=tag["asset_id"],location=[.29*(len(ops)-1.5),.125,0]))
        c.edit(*ops,dict(op="set_terrain",terrain=dict(generator=2,size_m=10,cells=64,focus=.15,seed=218,
               relief=dict(kind="flat"),surface=dict(snow=1))),
               *(dict(op="set_camera",name=name,location=eye,look_at=[0,.125,0],near_m=.01,
                 focal_length_mm=50,sensor_height_mm=24,exposure_ev=1.25)
                 for name,eye in [("Front",[0,.245,1.58]),("Above",[.57,.97,1.31])]))
        for elev,az in [(33,54),(33,-54),(8,54)]:
            light(c,dict(DAWN,sun_elevation_deg=elev,sun_azimuth_deg=az))
            for i in range(2):
                capture(c,root,f"probe-{elev}-{az}-{i}",i,0)
        save(root/"state.json",inspect(c))


if __name__=="__main__":
    test(*map(Path,sys.argv[1:3]))
