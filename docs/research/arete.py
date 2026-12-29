"""KAI-SM03-B. One authored 360 degree surface. No photographic inputs."""
import io
import json
import struct
import numpy as np
from PIL import Image
from dawn import read, save, sha, session


def smooth(x):
    a = np.clip(x,0,1)
    return a*a*(3-2*a)


def elevation(x,n,d,lut,peaks,version):
    """Local east and north coordinates in metres. No camera parameters."""
    def noise(u,v):
        i,j = np.floor(u).astype('i'),np.floor(v).astype('i')
        a,b = smooth(u-i),smooth(v-j)
        def row(k):
            return lut[k%509,i%509]*(1-a)+lut[k%509,(i+1)%509]*a
        return row(j)*(1-b)+row(j+1)*b

    def mass(x,n,p):
        cx,cy,h,s,angle,elongate = p
        a,b = x-cx,n-cy
        u = a*np.cos(angle)+b*np.sin(angle)
        v = (b*np.cos(angle)-a*np.sin(angle))*elongate
        # Irregular arêtes, asymmetric talus, deeply cut flank gullies.
        return h-s*(np.hypot(u,v)*.57+.43*np.maximum(abs(u),abs(v))+.12*u)

    # Break the long spines in more than one direction.
    u,v = x.copy(),n.copy()
    for scale,amp in [(1280,162),(430,68),(128,23),(34,6.3),(8,1.3),(2,.37)]:
        k = amp*smooth(d/scale*1.4)
        u += k*noise(u/scale,v/scale)
        v += k*noise(v/scale+4.1,u/scale-9.4)
    # A long wind-scoured saddle, with two lee basins.
    height = np.maximum(-540+.06*d,-.47*d)
    spine = u-.14*v+.04*d*np.sin(.038*v)
    crest = .09*v+.013*d-.8*np.maximum(abs(spine)-4-.12*abs(v),0)
    crest -= np.maximum(v-72,0)*.39+np.maximum(-v-48,0)*.22
    height = np.maximum(height,crest)
    for p in peaks:
        if abs(np.hypot(p[0],p[1])-d.mean()) < (d.max()-d.min())*.7+(p[2]+960)*3.4:
            height = np.maximum(height,mass(u,v,p))
    signal = 0
    weight = 1
    for j,scale in enumerate([900,387,166,71,30,12.8,5.5,2.3,.98,.42,.18,.076]):
        # No unresolved bands beyond the local sampling limit.
        w = smooth((scale/d-.006)/.027)*smooth(d/scale*.84)
        a,b = (u+.26*v)/scale,(v-.26*u)/scale
        ridge = 1-abs(noise(a+17*j,b*.63-9*j))
        ridge *= ridge
        if version=="ridge":
            signal += (.27*scale**.94)*w*(ridge*weight-.5)
            weight = np.clip(ridge*1.93,.35,1)
        else:
            signal += (.47*scale**.94)*w*(ridge*weight-.5)
            weight = np.clip(ridge*1.93,.64,1.18)
        u,v = -.63*u+.7766*v,.7766*u+.63*v
    if version=="ridge":
        height += signal*smooth((d-6)/34)
    elif version=="horn":
        height = np.minimum(height,.74*height)+signal*smooth((d-6)/34)
    else:
        weight = smooth((d-970)/840)
        height = np.minimum(height,(.60+.20*weight)*height)+signal*smooth((d-6)/34)*(.32+.61*weight)
        # Erosion cuts the lee cirque between the pass and the main summit.
        height -= np.maximum(height-.082*d,0)*(.73-.73*weight)
        height += np.maximum(0,218-1.02*abs(x-245)-.54*abs(n-2310))
    if version!="ridge":
        # A valley opens toward the rising sun. Neither the camera nor the light edits this geometry.
        valley = smooth(((-.829*x+.559*n)/d-.927)/.069)*smooth((d-7)/50)
        height -= valley*np.maximum(height+.026*d,0)
        height -= smooth((d-50)/200)*np.minimum(d,450)*.055
    # Drifts by the shooting station and strata emerging through the snowfield.
    height += (.26*noise(.23*x,.28*n)+.12*noise(.61*x-.44*n,.76*n)+.045*noise(1.7*x,n))*smooth((d-5)/3)
    return height


def mountain(version="ridge"):
    if version not in ("ridge","horn","pass"):
        raise ValueError(version)
    rng = np.random.default_rng(82477)
    lut = rng.uniform(-1,1,(509,509))
    peaks = [(29,342,51,.71,.54,.73),(-22,475,93,.74,-.4,.57),(55,555,123,.89,.14,.63),
             (169,699,136,.72,.63,.55),(-431,972,187,.71,.68,.64),
             (245,2270,686,.99,.53,.65),(583,2480,520,.87,-.3,.66),
             (1300,2140,988,1.13,.34,.57),(1070,1980,741,1.2,-.8,.9),
             (-1270,2460,720,.84,-.48,.66),(42,-521,105,.76,.31,.76),
             (-570,-1240,380,.86,.4,.71),(640,-1530,506,.89,-.67,.7)]
    for count,dist,h in [(12,1750,480),(33,4080,940),(49,8170,1360),(75,12500,1880)]:
        for a in np.linspace(0,2*np.pi,count,endpoint=False):
            if dist<2000 and np.cos(a)>.45:
                continue
            r = rng.uniform(.78,1.24)*dist
            peaks.append((r*np.sin(a),r*np.cos(a),rng.uniform(.34,1.1)*h,
                          rng.uniform(.62,1.25),rng.uniform(-2,2),rng.uniform(.56,.92)))
    N,R = 1792,672
    a = np.arange(N)*np.pi*2/N
    u,v = np.sin(a),np.cos(a)
    d = np.geomspace(5,14600,R+1)[:,None]
    scale = d/(1-(1-np.maximum(abs(u),abs(v)))*smooth((12-d)/7))
    x,n = u*scale,v*scale
    y = np.empty_like(x)
    for i in range(0,R+1,32):
        j = slice(i,i+32)
        y[j] = elevation(x[j],n[j],d[j],lut,peaks,version)
    def blur(h):
        h = (np.roll(h,-1,1)+2*h+np.roll(h,1,1))*.25
        p = np.pad(h,((1,1),(0,0)),mode="edge")
        return (p[2:]+2*h+p[:-2])*.25
    def slope(h):
        return np.hypot(np.gradient(h,axis=0)/np.gradient(d,axis=0),
                        (np.roll(h,-1,1)-np.roll(h,1,1))/(d*4*np.pi/N))
    y = .75*y+.25*blur(y) if version=="ridge" else .90*y+.10*blur(y)
    # Fill concavities; prevailing wind from the west. Denude steep rock.
    bed = y.copy()
    slope0 = slope(bed)
    valley = (blur(blur(y))-y)/(.005*d)
    lee = (np.roll(y,2,1)-y)/(.009*d)
    cover = smooth((.97-slope0+.18*np.clip(valley,-1,1)+.16*np.clip(lee,-1,1))/.39)
    for _ in range(4):
        y += cover*np.maximum(0,blur(y)-y)*.64
    depth = (.22+.008*np.minimum(d,520))*cover*(.84+.24*np.clip(lee,-1,1))
    t = smooth((d-5)/6)
    y = .09*n*(1-t)+(bed+np.minimum(y-bed,depth*1.4)+depth)*t
    cover = 1-t+t*cover
    print("relief",float(y.min()),float(y.max()),"max snow",float(np.max((y-bed)[d[:,0]>12])),flush=True)
    strata = np.clip(.5+.23*np.sin(.081*x-.122*n+.47*y)+.18*np.sin(.046*n+.37*y),.03,.97)
    uv = np.stack([.015+.97*cover,strata],-1).reshape(-1,2).astype("<f4")
    xyz = np.stack([x,y,-n],-1).reshape(-1,3).astype("<f4")
    i = np.arange(N*R)
    j = i//N*N+(i+1)%N
    tri = np.column_stack([i,j,i+N,j,j+N,i+N]).astype("<u4")
    return surface(xyz,uv,tri,"Arete")


def surface(xyz,uv,tri,name):
    # Material lookup in snow coverage / geological band space, independent of view.
    f = smooth((np.linspace(0,1,256)-.25)*2)[None,:,None]
    g = np.linspace(0,1,64)[:,None,None]
    pixels = ((np.array([42,41,46])+g*np.array([78,68,57]))*(1-f)+np.array([224,232,244])*f)
    buf = io.BytesIO()
    Image.fromarray(pixels.astype("uint8")).save(buf,"PNG")
    png = buf.getvalue()
    views,acc = [],[]
    binary = bytearray()
    for data,typ in ((xyz,"VEC3"),(uv,"VEC2"),(tri.ravel(),"SCALAR")):
        views.append(dict(buffer=0,byteOffset=len(binary),byteLength=data.nbytes))
        binary.extend(data.tobytes())
        extra = dict(min=xyz.min(0).tolist(),max=xyz.max(0).tolist()) if typ=="VEC3" else {}
        acc.append(dict(bufferView=len(acc),componentType=5125 if typ=="SCALAR" else 5126,
                        count=len(data),type=typ,**extra))
    views.append(dict(buffer=0,byteOffset=len(binary),byteLength=len(png)))
    binary.extend(png+bytes(-len(png)%4))
    mat = dict(name=name,pbrMetallicRoughness=dict(baseColorTexture=dict(index=0),
               metallicFactor=0,roughnessFactor=.79))
    g = dict(asset=dict(version="2.0"),scene=0,scenes=[dict(nodes=[0])],nodes=[dict(mesh=0)],
        meshes=[dict(primitives=[dict(attributes=dict(POSITION=0,TEXCOORD_0=1),indices=2,material=0)])],
        buffers=[dict(byteLength=len(binary))],bufferViews=views,accessors=acc,materials=[mat],
        textures=[dict(source=0)],images=[dict(bufferView=3,mimeType="image/png")])
    meta = json.dumps(g).encode()
    meta += b" "*(-len(meta)%4)
    return struct.pack("<4sIII4s",b"glTF",2,28+len(meta)+len(binary),len(meta),b"JSON")+meta+struct.pack("<I4s",len(binary),b"BIN\0")+binary


def spurs():
    """A folded strike ridge crossing the valley. Sink the four margins below the bed."""
    rng = np.random.default_rng(71293)
    lut = rng.normal(0,.66,(501,501))
    N,R = 1064,673
    x,n = np.meshgrid(np.linspace(-631,702,N),np.linspace(90,1150,R))
    def noise(a,b):
        i,j = np.floor(a).astype(int),np.floor(b).astype(int)
        u,v = smooth(a-i),smooth(b-j)
        def row(k):
            return lut[k%501,i%501]*(1-u)+lut[k%501,(i+1)%501]*u
        return row(j)*(1-v)+row(j+1)*v
    a,b = x.copy(),n.copy()
    for period,amount in ((147,34),(57,12),(21,5.8),(6,1.39)):
        a += amount*noise(a/period,b/period)
        b += amount*noise(b/period+8,-a/period+16)
    bed = np.full_like(x,-230.)
    # summit, elevation and stretch of the transverse bedding
    for px,pn,h,k,s in [(-41,513,96,.56,.49),(9,628,104,.69,-.8),(-166,657,102,.55,.25),
                         (109,675,90,.44,-.55),(56,356,46,.55,.58),(241,539,77,.49,.78),
                         (-376,840,143,.53,-.61),(-91,407,60,.76,-1)]:
        u,v = a-px,b-pn
        wall = np.abs(u*np.cos(s)+v*np.sin(s))
        bed = np.maximum(bed,h-k*(.48*np.hypot(u,v)+.52*wall))
    relief = 0
    for p in [72,31,14,6.4,2.9]:
        ridge = np.abs(noise((a-.47*b)/p,.49*(b+.24*a)/p))
        relief += (.47-ridge)*p*.24
    bed += relief
    bed -= np.maximum(0,200-n)*1.7 + np.maximum(0,n-979)*1.5 + np.maximum(0,np.abs(x)-510)*1.7
    t = bed+.72*a-.45*b+2*noise(a*.12,b*.13)
    bed += 2.76*np.tanh(np.sin(t*.26)*4)
    slope = np.hypot(*np.gradient(bed,1060/(R-1),1333/(N-1)))
    snow = smooth((1.21-slope+.21*noise(x*.061,n*.061))/.65)
    top = bed.copy()
    for _ in range(4):
        mean = .25*sum(np.roll(top,step,axis) for axis in (0,1) for step in (-1,1))
        top += snow*np.clip(mean-top,-.25,.58)
    top += 1.23*snow
    xyz = np.stack([x,top,-n],-1).reshape(-1,3).astype("<f4")
    uv = np.stack([.015+.97*snow,.5+.36*np.sin(.36*t)],-1).reshape(-1,2).astype("<f4")
    i = np.arange((R-1)*N).reshape(-1,N)[:,:-1].ravel()
    tri = np.column_stack([i,i+1,i+N,i+1,i+1+N,i+N]).astype("<u4")
    return surface(xyz,uv,tri,"Serration")


def add_spurs(root,project,cli):
    s = read(root/"pass-state.json")
    with session(cli,root) as c:
        c.project = project
        c.version = dict(world_id=s["world_id"],base_generation=s["generation"])
        rel = "imports/spurs.glb"
        if not (project/rel).exists():
            with (project/rel).open("xb") as f:
                f.write(spurs())
        version = root/"saddle-version.json"
        if not version.exists():
            save(version,c.call("asset_import",path=rel,name="横尾根・逆層の岩壁"))
        if s==c.inspect():
            cams = cameras(read(root/"locked.json"))
            cams[0].update(location=[-1180,1160,1790],look_at=[-600,255,-880],focal_length_mm=37,
                           keyframes=[dict(time=0,location=[-1180,1160,1790],look_at=[-600,255,-880]),
                                      dict(time=5,location=[-895,1270,1525],look_at=[-545,283,-902])])
            c.edit(dict(op="place",asset_id=read(version)["asset_id"],location=[0,0,0]),
                   dict(cams[0],id=s["cameras"][0]["id"]))
        state = c.inspect()
        assert len(state["nodes"])==72 and state["nodes"][-1]["revision_id"]==read(version)["revision_id"]
        if not state["usage"].get(state["nodes"][-1]["node_id"]):
            c.version["base_generation"] = state["generation"]
            c.edit(dict(op="set_usage",node_id=state["nodes"][-1]["node_id"],role="backdrop",partial=True,baked_light=False))
        final = c.inspect()
        assert final["impacts"]==s["impacts"]
        save(root/"saddle-state.json",final)
        save(root/"saddle.json",c.call("world_unreal_export",**c.version,time=1.5))


def cameras(s,version="pass"):
    # eye, target, focal length, end translation and target translation
    shots = [
        ("連峰",[-810,865,883],[95,425,-1000],31,[300,62,-152],[40,0,0]),
        ("風上から",[1.28,3.2,6],[1.9,2.04,-2],19,[.56,1.34,1.3],[.16,.6,.1]),
        ("峠の裏",[-5,7,-19],[-19,6,17],24,[-6,4,2],[1,.6,0]),
        ("稜線の朝",[.49,.93,2.52],[.65,.89,-.3],25,[-.21,-.17,-.24],[-.19,-.12,0]),
        ("霜の刃",[.179,.315,.823],[.209,.302,0],28,[-.058,.05,.063],[-.014,.014,0]),
        ("雪庇",[2.18,.675,-1.64],[2.03,.59,-3.65],26,[-.29,.09,.09],[-.17,.085,0]),
    ]
    if version!="pass":
        shots[5] = ("雪庇",[1.43,.49,-.96],[2.35,.73,-3.52],35,[-.36,.18,.16],[-.24,.125,0])
        shots[3] = ("稜線の朝",[.49,.93,2.52],[.65,.935,-.3],25,[-.21,-.17,-.24],[-.19,-.12,0])
        shots[2] = ("峠の裏",[-5,7,-19],[-1,7,17],24,[-6,4,2],[1,.6,0])
        shots[0] = ("連峰",[-810,865,883],[95,560,-1000],31,[300,62,-152],[40,0,0])
    if version=="ridge":
        shots[0] = ("連峰",[-810,620,883],[95,90,-1000],32,[300,62,-152],[40,0,0])
        shots[1] = ("風上から",[1.28,3.2,6],[1.9,1.56,-2],21,[.56,1.34,1.3],[.16,.6,.1])
        shots[2] = ("峠の裏",[-5,7,-19],[-1,4,17],28,[-6,4,2],[1,.6,0])
        shots[4] = ("霜の刃",[.179,.315,.823],[.255,.302,0],29,[-.058,.05,.063],[-.014,.014,0])
    result = []
    for name,p,q,f,dp,dq in shots:
        keys = [dict(location=p,look_at=q,time=0),
                dict(location=(np.array(p)+dp).tolist(),look_at=(np.array(q)+dq).tolist(),time=5.)]
        result.append(dict(op="set_camera",name=name,location=p,look_at=q,near_m=.01,
                           focal_length_mm=f,sensor_height_mm=24,exposure_ev=3.2,keyframes=keys))
    for i,a in enumerate(s["cameras"][6:],6):
        keys = [{k:v for k,v in f.items() if k!="scale"} for f in s["motions"].get(a["id"],[])]
        shot = dict(op="set_camera",keyframes=keys,**{k:a[k] for k in
                    ("name","location","rotation_deg","near_m","exposure_ev","focal_length_mm","sensor_height_mm")})
        if i==6:
            for p in [shot]+keys:
                p["location"] = list(p["location"])
                p["location"][2] += 3.6
                p["location"][1] -= .324
        result.append(shot)
    return result


def survey(root,project,cli):
    s = read(root/"saddle-state.json")
    with session(cli,root) as c:
        c.project = project
        c.version = dict(world_id=s["world_id"],base_generation=s["generation"])
        assert s==c.inspect()
        view = dict(op="set_camera",id=s["cameras"][0]["id"],name="連峰",near_m=.1,
                    location=[-1180,1160,1790],look_at=[-600,953,-880],focal_length_mm=32,
                    sensor_height_mm=24,exposure_ev=3.2,
                    keyframes=[dict(time=0,location=[-1180,1160,1790],look_at=[-600,953,-880]),
                               dict(time=5,location=[-895,1270,1525],look_at=[-545,989,-902])])
        c.edit(view)
        save(root/"sunrise-state.json",c.inspect())
        save(root/"sunrise.json",c.call("world_unreal_export",**c.version,time=1.5))


def build(root,project,cli):
    s = read(root/"locked.json")
    progress = root/"ridge-build.json"
    if (root/"ridge.json").exists():
        raise FileExistsError("Transfer already fixed")
    with session(cli,root) as c:
        c.project = project
        if not progress.exists():
            model = project/"imports/arete.glb"
            entry = c.call("asset_import",path="imports/arete.glb",name="暁の連峰・地層と吹きだまり")
            assert sha(model)==sha(project/"revisions"/entry["revision_id"]/"display.glb")
            w = c.call("world_create",name="暁の連峰")
            save(progress,dict(world_id=w["world_id"],asset=entry["asset_id"]))
        b = read(progress)
        c.version = dict(world_id=b["world_id"],base_generation=1)
        state = c.inspect()
        c.version["base_generation"] = state["generation"]
        if not state["nodes"]:
            ops = []
            for i,n in enumerate(s["nodes"]):
                op = dict(op="place",asset_id=n["asset_id"],**{k:n[k] for k in ("location","rotation_deg","scale")})
                if i==0:
                    op["asset_id"] = b["asset"]
                elif i in (1,2):
                    size = 1.92 if i==1 else 1.53
                    op.update(asset_id=s["nodes"][4+i]["asset_id"],scale=[size]*3,
                              location=[4.38,-.04,-3.54] if i==1 else [-3.65,-.23,1.12])
                elif i==70:
                    op["location"] = [-.49,-.338,3.76]
                ops.append(op)
            env = dict(s["environment"],sun_elevation_deg=5.2,sun_azimuth_deg=236.,aerosol=.78,
                       haze=dict(visibility_km=14.,height_m=460.))
            c.edit(*ops,dict(op="set_terrain",terrain=s["terrain"]),dict(op="set_environment",environment=env))
            state = c.inspect()
        if not state["cameras"]:
            c.edit(*cameras(s,"ridge"))
            state = c.inspect()
        axe = state["nodes"][3]["node_id"]
        if not state["nodes"][3]["keyframes"]:
            base = read(root.parent/"summit.json")["state"]
            c.edit(dict(op="set_usage",node_id=state["nodes"][0]["node_id"],role="backdrop",partial=True,baked_light=False),
                   dict(op="set_weather",**s["weather"]),dict(op="use_camera",camera_id=state["cameras"][3]["id"]),
                   dict(op="update",node_id=axe,keyframes=base["motions"][base["nodes"][3]["node_id"]]))
        if not c.inspect()["impacts"]:
            c.edit(dict(op="bake_contact",**dict(s["impacts"][0]["input"],node_id=axe)))
        final = c.inspect()
        assert final["impacts"][0]["event"]==s["impacts"][0]["event"] and len(final["cameras"])==14
        if not (root/"summits.json").exists():
            save(root/"summits.json",final)
        assert read(root/"summits.json")==final
        save(root/"ridge.json",c.call("world_unreal_export",**c.version,time=1.5))


def revise(root,project,cli,previous,version):
    before = read(root/(previous+"-state.json" if previous!="ridge" else "summits.json"))
    with session(cli,root) as c:
        c.project = project
        c.version = dict(world_id=before["world_id"],base_generation=before["generation"])
        assert before==c.inspect()
        rel = "imports/"+version+".glb"
        if not (project/rel).exists():
            with (project/rel).open("xb") as f:
                f.write(mountain(version))
        model = before["nodes"][0]
        rev = root/(version+"-version.json")
        if not rev.exists():
            save(rev,c.call("asset_import",path=rel,asset_id=model["asset_id"],note=version))
        edits = [dict(op="update",node_id=model["node_id"],revision_id=read(rev)["revision_id"])]
        if version=="pass":
            edits.append(dict(op="set_environment",environment=dict(sun_elevation_deg=8.,sun_azimuth_deg=245.)))
            for index,z in [(55,.39),(63,.47),(1,.62)]:
                item = before["nodes"][index]
                x,_,d = item["location"]
                edits.append(dict(op="update",node_id=item["node_id"],location=[x,z,d]))
        for camera,old in zip(cameras(read(root/"locked.json"),version)[:6],before["cameras"]):
            edits.append(dict(camera,id=old["id"]))
        c.edit(*edits)
        final = c.inspect()
        assert final["impacts"]==before["impacts"]
        save(root/(version+"-state.json"),final)
        save(root/(version+".json"),c.call("world_unreal_export",**c.version,time=1.5))


def lineage(root,project):
    import hashlib
    for version,key in [("ridge","summits"),("horn","horn-state"),("pass","pass-state"),("spurs","sunrise-state")]:
        body = spurs() if version=="spurs" else mountain(version)
        rev = read(root/(key+".json"))["nodes"][-1 if version=="spurs" else 0]["revision_id"]
        digest = hashlib.sha256(body).hexdigest()
        assert digest==sha(project/"revisions"/rev/"display.glb"), version
        print(version,digest,flush=True)
