"""Local preservation and readback for KAI-SM03. No relay, network or user settings."""
from pathlib import Path
from html.parser import HTMLParser
from tempfile import TemporaryDirectory
from zipfile import ZipFile
import hashlib
import json
import shutil
import stat
import time
from dawn import read, save, session
from alpine_cuts import FRAMES, MONTAGE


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
                 "*.sha256","*/plan.json","*/device.json","*/??-????.json","snow.glb","checkpoint-*.json",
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


class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.files = set()

    def handle_starttag(self,tag,attrs):
        for key,value in attrs:
            if key in ("src","href") and value and not value.startswith("#"):
                self.files.add(value.split("#",1)[0])


def check_links(out):
    links = Links()
    for page,var,count in [("KAI-SM03.html","shots",6),("Angles.html","items",10)]:
        html = (out/page).read_text(encoding="utf8")
        links.feed(html)
        # The viewer also supplies the selected full size and preview links from JSON.
        rows,_ = json.JSONDecoder().raw_decode(html.split("const "+var+"=",1)[1])
        if len(rows)!=count:
            raise ValueError("Missing views: "+page)
        for row in rows:
            if var=="shots":
                links.files.update(row[1])
                links.files.add(row[2])
            else:
                links.files.add(row[4])
    links.close()
    for name in sorted(links.files):
        path = out/name
        if (path.name!=name or path.is_symlink() or not path.is_file() or not path.stat().st_size):
            raise ValueError("Broken gallery link: "+name)
    print("Verified gallery files",len(links.files))


def require_delivery(project):
    out = project/"exports"
    for name in ["KAI-SM03.html","Angles.html","alpine.md","alpine-run.md","alpine-settings.json",
                 *(f"Summit-{i:02}.png" for i in range(1,7))]:
        p = out/name
        if not p.is_file() or not p.stat().st_size:
            raise ValueError("Missing delivery: "+name)
    check_links(out)
    for name,n in dict(Wind=FRAMES,Rush=24,Strike=24,MRQ=40,Motion=40,Spray=40).items():
        row = read(out/(name+".json"))
        if (row["file"]!=name+".mp4" or row["frames"]!=n or row["fps"]!=24 or
                len(row["sources"])!=n or row["sha256"]!=digest(out/(name+".mp4"))):
            raise ValueError("Movie receipt: "+name)
        if name=="Wind":
            expected = []
            for i,start,end in MONTAGE:
                for k in range(start,end):
                    receipt = read(project.parent/f"Take{i}/{i:02}-{k:04}.json")
                    expected.append(dict(file=f"Take{i}/"+receipt["file"],sha256=receipt["sha256"]))
            if row["sources"]!=expected:
                raise ValueError("Movie cut list changed")


def check_current(project,index):
    prefix = project.name+"/"
    stored = {k[len(prefix):]:v for k,v in index["files"].items() if k.startswith(prefix)}
    if records(project)!=stored:
        raise ValueError("Staging project differs from archive. Preserve both versions.")


def archive(root,project):
    require_delivery(project)
    receipt = root/"protected.json"
    if receipt.exists():
        index = read(receipt)
        validate_archive(root,root/(index["sha256"]+".zip"),index)
        check_current(project,index)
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
    if target.exists():
        if digest(target)!=index["sha256"]:
            raise ValueError("Different archive at target")
    else:
        draft.rename(target)
    validate_archive(root,target,index)
    check_current(project,index)
    target.chmod(stat.S_IREAD)
    pending = root/f"protected-{time.time_ns()}.partial"
    save(pending,index)
    pending.rename(receipt)
    receipt.chmod(stat.S_IREAD)
