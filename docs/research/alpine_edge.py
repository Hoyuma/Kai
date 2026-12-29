"""Measure the two exported borders, then project them through the still cameras.

Read-only, before the renderer adds relief. Coordinates are in the source GLB.
"""
import json
import os
from pathlib import Path
import struct

import numpy as np


def measure(root):
    rec = json.loads((root/"sunrise.json").read_bytes())
    with (root/"風刻の峠 KAI-SM03"/rec["glb"]).open("rb") as f:
        size = struct.unpack("<5I",f.read(20))[3]
        scene = json.loads(f.read(size))

        def positions(index):
            node = scene["nodes"][index]
            assert node["translation"]==[0,0,0] and node["rotation"]==[0,0,0,1] and node["scale"]==[1,1,1]
            arrays = []
            for p in scene["meshes"][node["mesh"]]["primitives"]:
                a = scene["accessors"][p["attributes"]["POSITION"]]
                view = scene["bufferViews"][a["bufferView"]]
                assert a["componentType"]==5126 and a["type"]=="VEC3" and view.get("byteStride",12)==12
                f.seek(28+size+view.get("byteOffset",0)+a.get("byteOffset",0))
                count = a["count"] if index==0 else 1792
                arrays.append(np.fromfile(f,dtype="<f4",count=3*count).reshape(-1,3))
            return np.concatenate(arrays)

        borders = []
        for i in (0,1):
            v = positions(i)
            b = np.unique(v[np.isclose(np.max(abs(v[:,[0,2]]),axis=1),5)],axis=0)
            borders.append(b)
            print("node",i,len(b),"border vertices, max residual m",np.max(abs(b[:,1]+.09*b[:,2])))
        print("matched xz",len(set(map(tuple,borders[0][:,[0,2]])) & set(map(tuple,borders[1][:,[0,2]]))))

    tracks = json.loads((root/"sunrise-tracks.json").read_bytes())
    for i in (1,2,5):
        pos,quat = tracks["frames"][36]["cameras"][i]
        receipt = json.loads((root/f"Print/{i:02}-0000.json").read_bytes())
        x,y,z = pos
        assert np.allclose(receipt["position"],[x,-z,y])
        # Inverse unit quaternion, world to local camera, looking down -Z.
        q = -np.array(quat[:3])
        v = borders[0]-pos
        u = v+2*np.cross(q,quat[3]*v+np.cross(q,v))
        uv = .5+u[:,:2]*[-1,1]/u[:,2:]*receipt["lens"]/24
        visible = (u[:,2]<0)&(uv.min(axis=1)>=0)&(uv.max(axis=1)<1)
        for axis in (0,2):
            for side in (-5,5):
                pts = uv[visible & (borders[0][:,axis]==side)]*2048
                if len(pts):
                    print(i,"xz"[axis//2],side,"pixel endpoints",np.round(pts[[0,-1]],1).tolist())


if __name__=="__main__":
    measure(Path(os.environ["KAI_LAB"]))
