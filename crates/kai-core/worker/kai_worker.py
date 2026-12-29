"""界の定義済み Blender ワーカー。界だけが起動し、構造化した依頼 (JSON) しか受け取らない。

座標: 依頼と報告は界の座標 (右手系・Y が上・m)。kai (x, y, z) = blender (x, z, -y)。
"""
import json
import math
import os
import sys

import bmesh
import bpy
from mathutils import Matrix, Quaternion, Vector
from mathutils.bvhtree import BVHTree
from mathutils.interpolate import poly_3d_calc

TO_BLENDER = Matrix(((1, 0, 0, 0), (0, 0, -1, 0), (0, 1, 0, 0), (0, 0, 0, 1)))
TO_KAI = TO_BLENDER.inverted()


def progress(p, message):
    print("KAI_PROGRESS " + json.dumps({"progress": p, "message": message}), flush=True)


def kai_matrix(location, rotation_deg):
    m = Matrix.Translation(Vector(location))
    for angle, axis in zip(rotation_deg, "XYZ"):
        m = m @ Matrix.Rotation(math.radians(angle), 4, axis)
    return TO_BLENDER @ m @ TO_KAI


def clear_scene():
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)


def make_material(spec):
    m = bpy.data.materials.new(spec["name"])
    m.use_nodes = True
    apply_material(m, spec)
    return m


def apply_material(m, spec):
    b = next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = spec["base_color"]
    b.inputs["Metallic"].default_value = spec["metallic"]
    b.inputs["Roughness"].default_value = spec["roughness"]
    b.inputs["Alpha"].default_value = spec["base_color"][3]
    b.inputs["Coat Weight"].default_value = spec.get("clearcoat", 0)
    b.inputs["Coat Roughness"].default_value = spec.get("clearcoat_roughness", 0)
    strength = max(spec["emissive"])
    if strength > 0:
        b.inputs["Emission Color"].default_value = [c / strength for c in spec["emissive"]] + [1.0]
        b.inputs["Emission Strength"].default_value = strength
    m.use_backface_culling = not spec["double_sided"]


def add_shape(p):
    """原点に、界の軸で size = [x, y, z] の外形になる形を作る。"""
    if p["shape"] == "loft":
        return add_surface(p)
    x, y, z = p["size"]
    n = p["segments"]
    s = p["shape"]
    if s == "box":
        bpy.ops.mesh.primitive_cube_add(size=1)
    elif s == "sphere":
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.5, segments=n, ring_count=n // 2)
    elif s == "cylinder":
        bpy.ops.mesh.primitive_cylinder_add(radius=0.5, depth=1, vertices=n)
    elif s == "cone":
        bpy.ops.mesh.primitive_cone_add(radius1=0.5, radius2=0, depth=1, vertices=n)
    elif s == "torus":
        # 太さは高さ y で決まる
        r = y / 2
        bpy.ops.mesh.primitive_torus_add(major_radius=x / 2 - r, minor_radius=r, major_segments=n, minor_segments=max(12, n // 8 * 4))
    else:
        raise ValueError("unknown shape " + s)
    o = bpy.context.object
    me = o.data
    if s == "torus":
        me.transform(Matrix.Diagonal((1, z / x, 1, 1)))
    else:
        me.transform(Matrix.Diagonal((x, z, y, 1)))
    me.update()
    o.name = p["name"]
    if s != "box":
        for f in me.polygons:
            f.use_smooth = s in ("sphere", "torus") or abs(f.normal.z) < 0.99
    o.matrix_world = kai_matrix(p["location"], p["rotation_deg"])
    return o


SHARP = math.radians(30)


def add_surface(p):
    """界が計算した面を、そのまま物体にする。"""
    me = bpy.data.meshes.new(p["name"])
    me.from_pydata([(x, -z, y) for x, y, z in p["mesh"]["positions"]], [], p["mesh"]["triangles"])
    me.polygons.foreach_set("use_smooth", [True] * len(me.polygons))
    me.set_sharp_from_angle(angle=SHARP)
    me.update()
    o = bpy.data.objects.new(p["name"], me)
    bpy.context.scene.collection.objects.link(o)
    o.matrix_world = kai_matrix(p["location"], p["rotation_deg"])
    return o


def sliver(f):
    """つぶれた三角形なら、いちばん長い辺を返す。"""
    e = max(f.edges, key=lambda e: e.calc_length())
    longest = e.calc_length()
    return e if f.calc_area() * 2 < 1e-5 * longest * longest else None


def tidy(o):
    """くり抜きで残る、幅の無い三角形を無くす。長い辺の上に乗った点で隣の面を分けるので、形は変わらない。"""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-6)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    own = bm.faces.layers.int["kai_own"]
    for _ in range(20):
        todo = [f for f in bm.faces if sliver(f)]
        if not todo:
            break
        for f in todo:
            e = sliver(f) if f.is_valid else None
            if e is None or len(e.link_faces) != 2:
                continue
            other = next(g for g in e.link_faces if g != f)
            keep = (other[own], other.smooth)
            made = bmesh.utils.edge_rotate(e)
            if made:
                for g in made.link_faces:
                    g[own], g.smooth = keep
    bm.to_mesh(o.data)
    bm.free()


def keep_normals(o):
    """くり抜く前の法線を覚える。返した関数を、くり抜いた後に呼ぶ。"""
    me = o.data
    me.calc_loop_triangles()
    points = [v.co.copy() for v in me.vertices]
    faces = [tuple(t.vertices) for t in me.loop_triangles]
    normals = [[me.corner_normals[i].vector.copy() for i in t.loops] for t in me.loop_triangles]
    tree = BVHTree.FromPolygons(points, faces, all_triangles=True)
    # くり抜く形には無い印。くり抜いた後に、元の面だけを見分ける
    mark = me.attributes.new("kai_own", "INT", "FACE")
    mark.data.foreach_set("value", [1] * len(me.polygons))

    def restore():
        tidy(o)
        me = o.data
        own = [d.value == 1 for d in me.attributes["kai_own"].data]
        me.attributes.remove(me.attributes["kai_own"])
        me.set_sharp_from_angle(angle=SHARP)
        # 切り口の縁は、浅い角度でも必ず角にする
        side = {}
        for f in me.polygons:
            for k in f.edge_keys:
                side.setdefault(k, set()).add(own[f.index])
        for e in me.edges:
            if len(side.get(e.key, ())) == 2:
                e.use_edge_sharp = True
        me.update()
        out = [n.vector.copy() for n in me.corner_normals]
        for f in me.polygons:
            if not own[f.index] or not f.use_smooth:
                continue
            # 切った面は必ず、元の三角形 1 枚の中にある
            hit = tree.find_nearest(f.center)[2]
            corners = [points[i] for i in faces[hit]]
            for i in f.loop_indices:
                w = poly_3d_calc(corners, me.vertices[me.loops[i].vertex_index].co)
                n = sum((normals[hit][k] * w[k] for k in range(3)), Vector())
                if n.length > 1e-6:
                    out[i] = n.normalized()
        me.normals_split_custom_set(out)

    return restore


def apply_modifier(o, mod):
    with bpy.context.temp_override(object=o, active_object=o, selected_objects=[o]):
        bpy.ops.object.modifier_apply(modifier=mod.name)


def add_part(p, materials):
    o = add_shape(p)
    size = raw_size(o)
    set_bevel(o, p.get("bevel"))
    if p["cuts"] and p.get("bevel"):
        # 先に丸めてからくり抜く。逆にすると、切り口に押されて丸めの幅が縮む
        apply_modifier(o, o.modifiers[0])
    curved = p["cuts"] and any("mesh" in s for s in [p] + p["cuts"])
    restore = keep_normals(o) if curved else None
    for i, c in enumerate(p["cuts"]):
        c = dict(c, name="%s_cut%d" % (p["name"], i))
        cutter = add_shape(c)
        # 切り抜く形の位置は部品の中心から測る
        cutter.matrix_world = o.matrix_world @ cutter.matrix_world
        bpy.context.view_layer.update()
        mod = o.modifiers.new("cut", "BOOLEAN")
        mod.operation, mod.solver, mod.object = "DIFFERENCE", "EXACT", cutter
        apply_modifier(o, mod)
        bpy.data.objects.remove(cutter, do_unlink=True)
    if restore:
        restore()
    o["kai_plain"] = not p["cuts"]
    key = json.dumps(p["material"], sort_keys=True)
    if key not in materials:
        materials[key] = make_material(p["material"])
    o.data.materials.clear()
    o.data.materials.append(materials[key])
    return o, size


def set_bevel(o, b):
    if not b:
        return
    for m in [m for m in o.modifiers if m.type == "BEVEL"]:
        o.modifiers.remove(m)
    mod = o.modifiers.new("角の丸め", "BEVEL")
    mod.width, mod.segments, mod.limit_method, mod.angle_limit = b["width"], b["segments"], "ANGLE", math.radians(40)
    mod.harden_normals = False


def world_size(o):
    dg = bpy.context.evaluated_depsgraph_get()
    e = o.evaluated_get(dg)
    me = e.to_mesh()
    pts = [TO_KAI @ (e.matrix_world @ v.co) for v in me.vertices]
    e.to_mesh_clear()
    lo = [min(p[i] for p in pts) for i in range(3)] if pts else [0, 0, 0]
    hi = [max(p[i] for p in pts) for i in range(3)] if pts else [0, 0, 0]
    return lo, hi


def raw_size(o):
    """丸めやくり抜きの前の、形そのものの寸法 (界の軸)。"""
    co = [v.co for v in o.data.vertices]
    x, z, y = [max(c[i] for c in co) - min(c[i] for c in co) for i in range(3)]
    return [x, y, z]


def part_report(requested, o, size):
    """加工前の寸法 size と、加工後の外形 (どちらも回転を掛ける前)、置いた位置。"""
    e = o.evaluated_get(bpy.context.evaluated_depsgraph_get())
    me = e.to_mesh()
    co = [v.co for v in me.vertices]
    x, z, y = [max(c[i] for c in co) - min(c[i] for c in co) for i in range(3)]
    e.to_mesh_clear()
    return {"requested": requested, "object": o.name, "size": size, "outer": [x, y, z], "location": list(TO_KAI @ o.matrix_world.translation)}


def edit_object(e, warnings):
    o = bpy.data.objects.get(e["object"])
    if o is None or o.type != "MESH":
        names = ", ".join(x.name for x in bpy.data.objects if x.type == "MESH")
        raise ValueError("部品「%s」がありません。あるのは: %s" % (e["object"], names))
    if e.get("delete"):
        bpy.data.objects.remove(o, do_unlink=True)
        return
    # 形を共有しているほかの物体まで変えないよう、先に自分専用にする
    if (e.get("size") or e.get("material")) and o.data.users > 1:
        o.data = o.data.copy()
    if e.get("size"):
        x, y, z = e["size"]
        co = [v.co for v in o.data.vertices]
        # 物体に拡大率が残っていれば、見えている寸法はその分だけ違う
        scale = o.matrix_world.to_scale()
        now = [(max(c[i] for c in co) - min(c[i] for c in co)) * abs(scale[i]) for i in range(3)]
        ratio = [w / n if n > 0 else 1 for w, n in zip((x, z, y), now)]
        # 形に焼き込まれた丸めや穴は、外形と一緒に伸びる。界が単純な形として作ったもの以外は黙って進めない
        if not o.get("kai_plain") and any(abs(r - 1) > 1e-4 for r in ratio):
            warnings.append("「%s」: 寸法の変更に合わせて、形に含まれる角の丸めや穴も伸び縮みしています。元の大きさを保つなら parts で作り直してください" % e["object"])
        o.data.transform(Matrix.Diagonal(ratio + [1]))
        o.data.update()
    if e.get("location") or e.get("rotation_deg"):
        cur = TO_KAI @ o.matrix_world @ TO_BLENDER
        loc = e.get("location") or list(cur.translation)
        if e.get("rotation_deg"):
            # 向きだけを替える。残っている拡大率や鏡像は、寸法が変わらないように保つ
            keep = Matrix.LocRotScale(None, None, o.matrix_world.to_scale())
            o.matrix_world = kai_matrix(loc, e["rotation_deg"]) @ keep
        else:
            cur.translation = Vector(loc)
            o.matrix_world = TO_BLENDER @ cur @ TO_KAI
    if e.get("material"):
        o.data.materials.clear()
        o.data.materials.append(make_material(e["material"]))
    set_bevel(o, e.get("bevel"))


def measure_all():
    bpy.context.view_layer.update()
    dg = bpy.context.evaluated_depsgraph_get()
    lo, hi, tris, area, objects = [math.inf] * 3, [-math.inf] * 3, 0, 0.0, []
    for o in [o for o in bpy.context.scene.objects if o.type == "MESH" and not o.hide_render]:
        e = o.evaluated_get(dg)
        me = e.to_mesh()
        me.calc_loop_triangles()
        pts = [e.matrix_world @ v.co for v in me.vertices]
        for t in me.loop_triangles:
            a, b, c = (pts[i] for i in t.vertices)
            area += (b - a).cross(c - a).length / 2
        tris += len(me.loop_triangles)
        for p in pts:
            k = TO_KAI @ p
            lo = [min(a, b) for a, b in zip(lo, k)]
            hi = [max(a, b) for a, b in zip(hi, k)]
        e.to_mesh_clear()
        a, b = world_size(o)
        objects.append({"name": o.name, "size": [q - p for p, q in zip(a, b)], "center": [(p + q) / 2 for p, q in zip(a, b)]})
    if tris == 0:
        raise ValueError("メッシュがありません")
    return {"min": lo, "max": hi, "size": [b - a for a, b in zip(lo, hi)], "triangles": tris, "area": area, "objects": objects}


def losses():
    out = []
    if any(i.source not in ("VIEWER", "GENERATED") for i in bpy.data.images):
        out.append("テクスチャ画像は界の表示に使いません (原本の .blend には残っています)")
    if bpy.data.armatures:
        out.append("骨 (アーマチュア) は界へ渡りません (原本には残っています)")
    if bpy.data.actions:
        out.append("アニメーションは界へ渡りません (原本には残っています)")
    if any(o.type in ("CURVE", "SURFACE", "META", "FONT", "VOLUME") for o in bpy.data.objects):
        out.append("メッシュ以外の形状は界の計測に含めません (原本には残っています)")
    if bpy.data.libraries:
        out.append("外部の .blend へのリンクは読み込みません")
    return out


def export(req):
    progress(0.75, "計測中")
    report = {"blender": bpy.app.version_string, "measured": measure_all(), "warnings": losses()}
    progress(0.8, "原本を保存中")
    bpy.context.preferences.filepaths.save_version = 0
    if req["save_source"]:
        bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath("source.blend"), compress=True, relative_remap=False)
    progress(0.9, "表示用の GLB を書き出し中")
    bpy.ops.export_scene.gltf(
        filepath=os.path.abspath("display.glb"), export_format="GLB", export_yup=True, export_apply=True, use_renderable=True,
        export_animations=False, export_skins=False, export_morph=False, export_cameras=False, export_lights=False, export_image_format="NONE",
    )
    return report


def generate(req):
    materials, edited = {}, []
    if req.get("base"):
        progress(0.1, "元のモデルを開いています")
        bpy.ops.wm.open_mainfile(filepath=os.path.abspath(req["base"]), load_ui=False, use_scripts=False)
        for e in req["edits"]:
            edit_object(e, edited)
    else:
        clear_scene()
    parts = req["parts"]
    made = []
    for i, p in enumerate(parts):
        progress(0.15 + 0.55 * i / max(1, len(parts)), "形状を作成中 (%d/%d) %s" % (i + 1, len(parts), p["name"]))
        made.append(add_part(p, materials))
    scene = bpy.context.scene
    scene.unit_settings.system, scene.unit_settings.scale_length = "METRIC", 1.0
    report = export(req)
    report["warnings"] += edited
    report["parts"] = [part_report(p["name"], o, size) for p, (o, size) in zip(parts, made)]
    return report


def convert(req):
    progress(0.1, "Blender ファイルを開いています")
    bpy.ops.wm.open_mainfile(filepath=os.path.abspath(req["base"]), load_ui=False, use_scripts=False)
    return export(req)


def look_at(o, target):
    o.rotation_euler = (target - o.location).to_track_quat("-Z", "Y").to_euler()


def use_gpu():
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
        except TypeError:
            continue
        gpus = [d for d in prefs.devices if d.type == kind]
        if gpus:
            for d in prefs.devices:
                d.use = d.type == kind
            return "%s (%s)" % (gpus[0].name, kind)
    return None


def use_cycles(scene, samples, cpu=False):
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    device = None if cpu else use_gpu()
    scene.cycles.device = "GPU" if device else "CPU"
    if device:
        # ノイズ除去を CPU で行うと、1 枚に数秒の固定費が掛かる
        scene.cycles.denoising_use_gpu = True
        if "OPTIX" in device:
            scene.cycles.denoiser = "OPTIX"
    elif cpu:
        scene.cycles.denoising_use_gpu = False
    return device


def world(req):
    """界の世界を、同じ空・太陽・カメラ・露出で描く。光の 1.0 は 1 kW/m²。"""
    clear_scene()
    progress(0.05, "世界を読み込み中")
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(req["base"]))
    scene = bpy.context.scene

    def add(name, data, matrix):
        o = bpy.data.objects.new(name, data)
        scene.collection.objects.link(o)
        o.matrix_world = matrix
        return o

    c = req["camera"]
    x, y, z, w = c["rotation"]
    cam = add("camera", bpy.data.cameras.new("camera"), TO_BLENDER @ Matrix.LocRotScale(Vector(c["location"]), Quaternion((w, x, y, z)), None))
    cam.data.sensor_fit = "VERTICAL"
    lens = req.get("lens")
    if lens is None:
        cam.data.angle = c["yfov"]
    else:
        # 画角だけ合わせてもレンズの口径が変わる。センサー高と焦点距離を mm で渡す。
        cam.data.sensor_height = c["sensor_height_mm"]
        cam.data.lens = c["focal_length_mm"]
        dof = cam.data.dof
        dof.use_dof = True
        dof.aperture_fstop = lens["f_stop"]
        dof.aperture_blades = lens["aperture_blades"]
        dof.focus_distance = lens["focus_distance_m"]
        for actual, wanted in ((cam.data.sensor_height, c["sensor_height_mm"]),
                               (cam.data.lens, c["focal_length_mm"]),
                               (dof.aperture_fstop, lens["f_stop"]),
                               (dof.aperture_blades, lens["aperture_blades"]),
                               (dof.focus_distance, lens["focus_distance_m"])):
            if not math.isclose(actual, wanted, rel_tol=1e-6):
                raise ValueError("この Blender では指定したレンズの値を使えません")
    cam.data.clip_start, cam.data.clip_end = c["near"], 100000
    scene.camera = cam

    def towards(name, data, direction, location=(0, 0, 0)):
        # ライトは自分の -Z へ光を出す
        d = TO_BLENDER.to_3x3() @ Vector(direction)
        return add(name, data, Matrix.Translation(TO_BLENDER @ Vector(location)) @ (-d).to_track_quat("-Z", "Y").to_matrix().to_4x4())

    def tint(data, rgb, power):
        top = max(rgb)
        data.color = [v / top for v in rgb] if top > 0 else (1, 1, 1)
        data.energy = power * top

    sun = bpy.data.lights.new("sun", "SUN")
    tint(sun, req["sun"]["irradiance"], 1.0)
    sun.angle = req["sun"]["angle"]
    towards("sun", sun, req["sun"]["direction"])
    for light in req["lights"]:
        data = bpy.data.lights.new(light["name"], "SPOT" if light["kind"] == "spot" else "POINT")
        tint(data, light["color"], light["power_w"] / 1000)
        data.shadow_soft_size = 0.02
        if light["kind"] == "spot":
            data.spot_size, data.spot_blend = math.radians(light["cone_deg"]), 0.15
        towards(light["name"], data, [-v for v in light["direction"]], light["location"])

    env = bpy.data.worlds.new("world")
    env.use_nodes = True
    nt = env.node_tree
    nt.nodes.clear()
    out, bg, tex = (nt.nodes.new("ShaderNode" + k) for k in ("OutputWorld", "Background", "TexEnvironment"))
    tex.image = bpy.data.images.load(os.path.abspath(req["sky"]))
    nt.links.new(tex.outputs["Color"], bg.inputs["Color"])
    nt.links.new(bg.outputs[0], out.inputs[0])
    scene.world = env

    r = scene.render
    r.resolution_x, r.resolution_y, r.resolution_percentage = req["width"], req["height"], 100
    device = use_cycles(scene, req["samples"], req.get("cpu", False))
    if lens is not None:
        scene.cycles.use_adaptive_sampling = False
    # 針葉の重なりで、切り抜きが黒くつぶれないようにする
    scene.cycles.transparent_max_bounces = 32
    view = scene.view_settings
    view.view_transform, view.look, view.exposure, view.gamma = "Khronos PBR Neutral", "None", req["exposure_ev"], 1.0
    progress(0.2, "レンダリング中 (%s)" % (device or "CPU"))
    r.image_settings.file_format = "PNG"
    r.filepath = os.path.abspath("render.png")
    try:
        bpy.ops.render.render(write_still=True)
    except RuntimeError as exc:
        message = str(exc).lower()
        if device and ("out of memory" in message or "out of gpu memory" in message):
            raise RuntimeError("Cycles のメモリー不足です。CPU を指定するか、別の処理が終わってから再試行してください。 " + str(exc)) from exc
        raise
    # 絞りを指定した撮影では界との比較をしない。比較時だけ露出前の値を書く。
    if lens is None:
        r.image_settings.file_format = "HDR"
        bpy.data.images["Render Result"].save_render(os.path.abspath("linear.hdr"), scene=scene)
    return {"blender": bpy.app.version_string, "device": device or "CPU", "warnings": []}


def render(req):
    clear_scene()
    progress(0.05, "モデルを読み込み中")
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(req["base"]))
    m = measure_all()
    scene = bpy.context.scene
    center = TO_BLENDER @ Vector([(a + b) / 2 for a, b in zip(m["min"], m["max"])])
    radius = max(1e-4, Vector(m["size"]).length / 2)
    yaw, pitch = math.radians(req["yaw_deg"]), math.radians(req["pitch_deg"])
    cam = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(cam)
    fov = math.radians(40)
    cam.data.sensor_fit = "VERTICAL"
    cam.data.angle = fov
    aspect = min(1.0, req["width"] / req["height"])
    distance = radius * 1.1 / math.sin(math.atan(math.tan(fov / 2) * aspect))
    cam.data.clip_start, cam.data.clip_end = radius * 0.01, radius * 1000
    scene.camera = cam
    lights = []
    for name, off, energy, size in (("key", (-1.2, -1.5, 2.2), 1.0, 1.2), ("fill", (2.0, -1.0, 1.0), 0.35, 2.0), ("rim", (0.5, 2.2, 1.6), 0.6, 1.0)):
        light = bpy.data.objects.new(name, bpy.data.lights.new(name, "AREA"))
        scene.collection.objects.link(light)
        lights.append((light, Vector(off) * radius * 2))
        # 距離の 2 乗に合わせて、モデルの大きさによらず同じ明るさにする
        light.data.energy, light.data.size = 260 * energy * radius * radius, size * radius
    bpy.ops.mesh.primitive_plane_add(size=radius * 400, location=(center.x, center.y, (TO_BLENDER @ Vector(m["min"])).z))
    bpy.context.object.data.materials.append(make_material({"name": "床", "base_color": [0.18, 0.18, 0.19, 1], "metallic": 0, "roughness": 0.6, "emissive": [0, 0, 0], "double_sided": True}))
    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    # 環境光は薄く当て、カメラから直接見える背景だけを暗くする。床の果てと空の境目を目立たせない
    nt = world.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputWorld")
    mix, path = nt.nodes.new("ShaderNodeMixShader"), nt.nodes.new("ShaderNodeLightPath")
    for i, color in ((1, (0.05, 0.055, 0.06, 1)), (2, (0.0125, 0.0135, 0.0145, 1))):
        bg = nt.nodes.new("ShaderNodeBackground")
        bg.inputs["Color"].default_value = color
        nt.links.new(bg.outputs[0], mix.inputs[i])
    nt.links.new(path.outputs["Is Camera Ray"], mix.inputs[0])
    nt.links.new(mix.outputs[0], out.inputs[0])
    scene.world = world
    r = scene.render
    r.resolution_x, r.resolution_y, r.resolution_percentage = req["width"], req["height"], 100
    device = use_cycles(scene, req["samples"])
    frames = req.get("frames", 1)
    # 全周では形が変わらないので、GPU に載せたまま使い回す
    r.use_persistent_data = frames > 1
    r.image_settings.file_format = "PNG" if frames == 1 else "WEBP"
    r.image_settings.quality = 88
    for i in range(frames):
        progress(0.2 + 0.8 * i / frames, "レンダリング中 %d/%d (%s)" % (i + 1, frames, device or "CPU"))
        a = yaw + 2 * math.pi * i / frames
        d = TO_BLENDER.to_3x3() @ Vector((math.sin(a) * math.cos(pitch), math.sin(pitch), math.cos(a) * math.cos(pitch)))
        cam.location = center + d * distance
        look_at(cam, center)
        # 全周では照明もカメラと一緒に回す。台の上で作品だけが回っているように見え、裏側も暗くならない
        for light, off in lights:
            light.location = center + (Matrix.Rotation(a - yaw, 3, "Z") @ off)
            look_at(light, center)
        r.filepath = os.path.abspath("render.png" if frames == 1 else "frame-%03d.webp" % i)
        bpy.ops.render.render(write_still=True)
    return {"blender": bpy.app.version_string, "device": device or "CPU", "warnings": []}


def movie(req):
    """界が描いた連番を、1 本の MP4 にする。頼まれたコマは、出来た動画から絵に戻して返す。"""
    clear_scene()
    scene, n = bpy.context.scene, req["count"]
    r, folder = scene.render, os.path.abspath(req["frames"])
    r.resolution_x, r.resolution_y, r.resolution_percentage = req["width"], req["height"], 100
    r.fps, r.fps_base = req["fps"], 1.0
    r.use_sequencer, r.use_compositing, r.use_file_extension = True, False, False
    scene.frame_start, scene.frame_end = 1, n
    # 絵はもう画面の色なので、もう一度変換しない
    scene.view_settings.view_transform, scene.view_settings.look = "Standard", "None"
    scene.view_settings.exposure, scene.view_settings.gamma = 0.0, 1.0
    scene.sequencer_colorspace_settings.name = "sRGB"
    editor = scene.sequence_editor_create()
    strips = editor.strips if hasattr(editor, "strips") else editor.sequences
    strip = strips.new_image("frames", os.path.join(folder, "frame-00000.png"), 1, 1)
    for i in range(1, n):
        strip.elements.append("frame-%05d.png" % i)
    strip.frame_final_duration = n
    image = r.image_settings
    if hasattr(image, "media_type"):
        image.media_type = "VIDEO"
    image.file_format = "FFMPEG"
    f = r.ffmpeg
    f.format, f.codec, f.audio_codec = "MPEG4", "H264", "NONE"
    f.constant_rate_factor = {"draft": "MEDIUM", "standard": "HIGH", "high": "PERC_LOSSLESS"}[req["quality"]]
    f.ffmpeg_preset, f.gopsize = "GOOD", req["fps"]
    r.filepath = os.path.abspath(req["out"])
    done = [0]

    def wrote(*_):
        done[0] += 1
        if done[0] % 10 == 0:
            progress(0.95 * done[0] / n, "動画に変換中 %d/%d 枚" % (done[0], n))

    bpy.app.handlers.render_write.append(wrote)
    bpy.ops.render.render(animation=True)
    bpy.app.handlers.render_write.remove(wrote)
    strips.remove(strip)
    progress(0.96, "変換した動画を読み直しています")
    strips.new_movie("movie", os.path.abspath(req["out"]), 1, 1)
    if hasattr(image, "media_type"):
        image.media_type = "IMAGE"
    image.file_format, image.color_mode, image.color_depth = "PNG", "RGB", "8"
    for k, i in enumerate(req["check"]):
        scene.frame_set(1 + i)
        r.filepath = os.path.abspath("check-%d.png" % k)
        bpy.ops.render.render(write_still=True)
    return {"blender": bpy.app.version_string, "warnings": []}


def main():
    with open(sys.argv[sys.argv.index("--") + 1], encoding="utf-8") as f:
        req = json.load(f)
    try:
        report = {"generate": generate, "convert": convert, "render": render, "world": world, "movie": movie}[req["mode"]](req)
        report["ok"] = True
    except Exception as e:  # 理由を界へ返してから失敗で終わる
        with open("report.json", "w", encoding="utf-8") as f:
            json.dump({"ok": False, "error": str(e)}, f, ensure_ascii=False)
        raise
    with open("report.json", "w", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False)
    progress(1.0, "界へ渡しています")


main()
