"""Local preservation and readback for KAI-SM03. No relay, network or user settings."""
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile
import hashlib
import json
import shutil
import stat
import time
from dawn import read, save, session


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def records(project):
    return {p.relative_to(project).as_posix():digest(p) for p in project.rglob("*")
            if p.is_file() and p.name!=".lock"}


def include(root, project):
    for directory in [project,root/"Summit/Content",root/"Summit/Saved/MovieRenders"]:
        for path in directory.rglob("*"):
            if path.is_file() and path.name!=".lock":
                yield path
    for glob in ("Summit/Config/DefaultEngine.ini","Summit/Summit.uproject","worker-*.txt",
                 "old*.json","day.json","dawn.json","locked.json","summits.json","ridge*.json",
                 "horn*.json","pass*.json","saddle*.json","sunrise*.json","tracks.json",
                 "*.sha256","*/plan.json","*/device.json","*/??-????.json","snow.glb","checkpoint-01.json",
                 "kai-*.png","*ue*.log","hashes.txt"):
        yield from root.glob(glob)


def verify_works(root,project,cli,workspace):
    other = workspace/project.name
    assert records(project)==records(other)
    with session(cli,workspace) as client:
        rows = client.rpc("tools/call",dict(name="project_list",arguments={}))["structuredContent"]["projects"]
        header = read(other/"project.json")
        assert sum(p["id"]==header["id"] for p in rows)==1
        client.project = other
        worlds = client.call("world_list")["worlds"]
        assert sorted(w["generation"] for w in worlds)==[6,10]
        for name in ("locked","sunrise-state"):
            state = read(root/(name+".json"))
            client.version = dict(world_id=state["world_id"],base_generation=state["generation"])
            assert client.inspect()==state
            info = next(w for w in header["worlds"] if w["id"]==state["world_id"])
            path = other/"worlds"/info["id"]/("%06d.json"%info["head"]["seq"])
            assert info["head"]["sha256"]==digest(path)
            print("Read back",state["name"],state["generation"],len(state["nodes"]),digest(path))
    print("Read back files",len(records(other)))


def validate_archive(root,path,index):
    if digest(path)!=index["sha256"]:
        raise ValueError("Changed archive")
    with ZipFile(path) as source, TemporaryDirectory(dir=root) as folder:
        assert json.loads(source.read("names.json"))==index["files"]
        for key in sorted(set(index["files"].values())):
            if len(key)!=64 or not all(ch in "0123456789abcdef" for ch in key):
                raise ValueError("Unexpected object key")
            # Restore one verified object at a time. Keep the peak disk cost bounded.
            p = Path(folder)/key
            with source.open("objects/"+key) as src,p.open("xb") as dst:
                shutil.copyfileobj(src,dst)
            assert digest(p)==key
            p.unlink()
    print("Restored",len(index["files"]),"paths",len(set(index["files"].values())),"objects",index["sha256"])


def archive(root,project):
    receipt = root/"protected.json"
    if receipt.exists():
        index = read(receipt)
        validate_archive(root,root/(index["sha256"]+".zip"),index)
        return
    files = {}
    objects = {}
    for p in include(root,project):
        if not p.is_file() or p.is_symlink() or not p.resolve().is_relative_to(root):
            raise ValueError(p)
        key = digest(p)
        files[p.relative_to(root).as_posix()] = key
        objects[key] = p
    lengths = [p.stat().st_size for p in objects.values()]
    required = sum(lengths)+max(lengths)+2**28
    already = sum(p.stat().st_size for p in root.rglob("*") if p.is_file())
    if already+required>35*2**30 or shutil.disk_usage(root).free<required+10*2**30:
        raise OSError("Backup budget")
    draft = root/f"vault-{time.time_ns()}.partial"
    with ZipFile(draft,"x",allowZip64=True) as z:
        for key,p in objects.items():
            z.write(p,"objects/"+key)
        z.writestr("names.json",json.dumps(files,ensure_ascii=False))
    index = dict(sha256=digest(draft),files=files)
    target = root/(index["sha256"]+".zip")
    draft.rename(target)
    validate_archive(root,target,index)
    target.chmod(stat.S_IREAD)
    save(receipt,index)
    receipt.chmod(stat.S_IREAD)
