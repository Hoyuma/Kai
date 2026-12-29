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
    if lens is not None:
        r.image_settings.color_depth = "16"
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


def alpine_relief(scene):
    """Recover a continuous upper surface from the three authored layers, in metres."""
    import numpy as np
    layers = [scene.objects["KaiMesh%06d" % i] for i in range(1, 4)]
    points = []
    for obj in layers:
        data = obj.data
        xyz = np.empty(len(data.vertices)*3, dtype=np.float32)
        data.vertices.foreach_get("co", xyz)
        points.append(xyz.reshape(-1, 3))
    # The bed has all the faces. Snow/ice are indexed subsets on the same horizontal lattice.
    bed = layers[0].data
    indices = np.empty(len(bed.loops), dtype=np.int32)
    bed.loops.foreach_get("vertex_index", indices)
    p = np.concatenate(points)
    xy, inverse = np.unique(p[:, :2], axis=0, return_inverse=True)
    inverse = inverse.ravel()
    heights = np.full(len(xy), -np.inf, dtype=np.float32)
    np.maximum.at(heights, inverse, p[:, 2])
    faces = inverse[indices].reshape(-1, 3)
    if len(xy) != 345*1024 or len(faces) != 344*2048:
        raise ValueError(("unknown ridge", len(xy), len(faces)))
    # Linear triangle split shares the midpoint between adjacent faces.
    edge = np.column_stack((faces.ravel(), np.roll(faces, -1, axis=1).ravel()))
    edge.sort(axis=1)
    pairs, index = np.unique(edge, axis=0, return_inverse=True)
    a,b,c = faces.T
    u,v,w = index.reshape(-1,3).T + len(xy)
    faces = np.vstack([np.column_stack(f) for f in ((a,u,w),(u,b,v),(w,v,c),(u,v,w))])
    xy = np.vstack((xy,xy[pairs].mean(axis=1)))
    heights = np.concatenate((heights,heights[pairs].mean(axis=1)))
    # Fractures cut obliquely across the contour, with extra relief on exposed shoulders.
    x,y = xy.T
    d = np.hypot(x,y)
    band = np.clip((d-24)/300,0,1)
    joint = x + .29*y + .24*heights + 5*np.sin(y*.064+x*.075) + 1.1*np.sin(y*.24+x*.51)
    heights += band*(7.5*(.61-abs(np.sin(.18*joint)))+2.3*(.5-abs(np.sin(.55*joint+.063*heights))))
    # Offset fracture walls sideways too. The earlier vertical-only profile made curtain folds.
    shear = np.sin(.068*x+.045*y+.17*heights)+.28*np.sin(.47*x-.55*heights)
    xy[:,0] += band*(1.32*shear+.83*np.sin(y*.33+heights*.14))
    xy[:,1] += band*(.92*shear+1.23*np.sin(x*.24-heights*.18))
    surf = bpy.data.meshes.new("SM03 summit")
    surf.vertices.add(len(xy))
    surf.vertices.foreach_set("co", np.column_stack((xy, heights)).ravel())
    surf.loops.add(faces.size)
    surf.loops.foreach_set("vertex_index", faces.ravel().astype(np.int32))
    surf.polygons.add(len(faces))
    surf.polygons.foreach_set("loop_start", np.arange(0, faces.size, 3, dtype=np.int32))
    surf.polygons.foreach_set("use_smooth", np.ones(len(faces), dtype=bool))
    surf.update()
    ridge = bpy.data.objects.new("KAI-SM03", surf)
    scene.collection.objects.link(ridge)
    for obj in layers:
        obj.hide_render = True
    # Stop displacement at the contact grid. Add progressively larger fractures out at the cirques.
    d = np.max(np.abs(xy), axis=1)
    for j, (near, far) in enumerate(((5, 11), (12, 110), (50, 300))):
        mask = ridge.vertex_groups.new(name="erosion%d" % j)
        band = np.rint(np.clip((d-near)/(far-near), 0, 1)*64)
        for k in range(1,65):
            mask.add(np.flatnonzero(band==k).tolist(), k/64, 'REPLACE')
    for j, scale, strength in ((2, 6.3, 6.7), (1, 1.7, 1.4), (0, .26, .20)):
        t = bpy.data.textures.new("gneiss", "CLOUDS")
        t.noise_type, t.noise_basis, t.noise_scale, t.noise_depth = "HARD_NOISE","IMPROVED_PERLIN",scale, 3
        mod = ridge.modifiers.new("joint", "DISPLACE")
        mod.texture, mod.texture_coords, mod.direction = t, "GLOBAL", "Z"
        mod.vertex_group, mod.strength, mod.mid_level = "erosion%d"%j, strength, .30
    alpine_drift(scene,scene.objects["KaiMesh000004"])
    seen = set()
    for j in range(5,71):
        rock = scene.objects["KaiMesh%06d"%j].data
        if rock in seen:
            continue
        seen.add(rock)
        bm = bmesh.new()
        bm.from_mesh(rock)
        bmesh.ops.remove_doubles(bm,verts=list(bm.verts),dist=.00001)
        for f in bm.faces:
            f.smooth = True
        bm.to_mesh(rock)
        bm.free()
        rock.materials.clear()
        rock.materials.append(alpine_material("岩",False))
    return ridge


def alpine_drift(scene,axe):
    import numpy as np
    snow = scene.objects["KaiMesh000000"]
    xyz = np.empty(len(snow.data.vertices)*3,dtype=np.float32)
    snow.data.vertices.foreach_get("co",xyz)
    x,y,z = xyz.reshape(-1,3).T
    r = np.hypot(x,y)
    wind = np.sin(5*y+2*x+1.4*np.sin(2.3*x)+.72*np.sin(6*y+1.7*x))
    edge = np.clip((5-np.maximum(abs(x),abs(y)))*1.6,0,1)
    z += edge*np.clip((r-.16)*1.7,0,1)*(.017*wind+.009*np.sin(13*y-4*x+wind))
    z += edge*np.clip((y-1)*.31,0,1)*(.14+.125*np.cos(x*3.2+y*2.3)+.085*np.sin(y*4.7+x))
    snow.data.vertices.foreach_set("co",xyz)
    snow.data.update()
    sub = snow.modifiers.new("fine drift", "SUBSURF")
    sub.subdivision_type, sub.render_levels = "SIMPLE", 1
    tex = bpy.data.textures.new("sastrugi","CLOUDS")
    tex.noise_scale, tex.noise_depth, tex.noise_basis = .17, 3, "IMPROVED_PERLIN"
    mod = snow.modifiers.new("drift", "DISPLACE")
    mod.direction, mod.texture, mod.texture_coords, mod.strength = "Z", tex, "GLOBAL", .043
    safe = snow.vertex_groups.new(name="away from impact")
    strength = np.clip((r-.148)*4,0,1)*edge
    strength = np.rint(64*strength*strength*(3-2*strength))
    for k in range(1,65):
        safe.add(np.flatnonzero(strength==k).tolist(),k/64,"REPLACE")
    mod.vertex_group = safe.name
    bevel = axe.modifiers.new("forged edge","BEVEL")
    bevel.width, bevel.segments = .00068, 3


def alpine_material(name, dawn, *, atmosphere=False):
    mat = bpy.data.materials.new("SM03 "+name)
    mat.use_nodes = True
    nt = mat.node_tree
    nodes, link = nt.nodes, nt.links.new
    shader = nodes.get("Principled BSDF")

    def node(kind, *args):
        n = nodes.new("ShaderNode"+kind)
        for i, val in enumerate(args):
            if isinstance(val, bpy.types.NodeSocket):
                link(val,n.inputs[i])
            else:
                n.inputs[i].default_value = val
        return n

    def calc(op,a,b):
        n = node("Math",a,b)
        n.operation = op
        return n.outputs[0]

    def mix(f,a,b):
        return node("MixRGB",f,a,b).outputs[0]

    def set_input(key, val):
        if isinstance(val,bpy.types.NodeSocket):
            link(val,shader.inputs[key])
        else:
            shader.inputs[key].default_value = val

    geo = node("NewGeometry")
    pos = geo.outputs["Position"]

    def noise(freq, depth=4, ratio=None, vector=pos):
        if ratio:
            n = node("VectorMath",vector,ratio)
            n.operation = "MULTIPLY"
            vector = n.outputs[0]
        n = node("TexNoise",vector)
        n.inputs["Scale"].default_value = freq
        n.inputs["Detail"].default_value = depth
        n.inputs["Roughness"].default_value = .63
        return n.outputs[0]

    def bump(h, strength, distance):
        n = node("Bump")
        link(h,n.inputs["Height"])
        n.inputs["Strength"].default_value = strength
        n.inputs["Distance"].default_value = distance
        link(n.outputs[0],shader.inputs["Normal"])

    def ramp(t, low, high):
        n = node("ValToRGB",t)
        n.color_ramp.elements[0].position = low
        n.color_ramp.elements[1].position = high
        return n.outputs[0]

    snow = (.78,.86,.96,1)
    if name in ("Arete","Gneiss"):
        far = name=="Arete"
        scale = 1 if far else 56
        strata = noise(.19*scale,7,(1.,1.8,4.6))
        fracture = noise(.92*scale,5,(1.8,.77,1.14))
        coordinates = node("SeparateXYZ",pos)
        x,y,z = coordinates.outputs[:3]
        band = calc("ADD",z,calc("ADD",calc("MULTIPLY",x,.7),calc("MULTIPLY",y,-.38)))
        band = calc("ADD",calc("MULTIPLY",band,.68*scale),calc("MULTIPLY",strata,5.8))
        line = calc("ABSOLUTE",calc("SINE",band,0),0)
        v = node("TexVoronoi")
        v.feature = 'DISTANCE_TO_EDGE'
        coord = node("VectorMath",pos,(1.4,.62,1))
        coord.operation = 'MULTIPLY'
        link(coord.outputs[0],v.inputs[0])
        v.inputs["Scale"].default_value = .103*scale
        fault = ramp(v.outputs["Distance"],.005,.037)
        vein = ramp(calc("ADD",strata,calc("MULTIPLY",fracture,.46)),.51,.91)
        body = mix(vein,(.016,.016,.021,1),(.195,.14,.108,1))
        shade = calc("MULTIPLY",fault,ramp(line,.01,.24))
        rock = mix(shade,(.012,.010,.012,1),body)
        height = calc("ADD",calc("MULTIPLY",shade,.28),calc("MULTIPLY",strata,.45))
        height = calc("ADD",height,calc("MULTIPLY",fracture,.34))
        frost = mix(fracture,(.5,.6,.74,1),(.94,.97,1,1))
        up = node("SeparateXYZ",geo.outputs["Normal"]).outputs[2]
        if far:
            uv = node("SeparateXYZ",node("TexCoord").outputs["UV"]).outputs[0]
            ledge = noise(.051,6,(1.1,2,.62))
            t = calc("ADD",calc("MULTIPLY",up,.57),calc("MULTIPLY",uv,.21))
            facets = noise(.025,6,(2.9,.76,1.45))
            for factor,amount in ((strata,.53),(fracture,.34),(ledge,.69),(facets,.83)):
                t = calc("ADD",t,calc("MULTIPLY",calc("SUBTRACT",factor,.5),amount))
            cover = ramp(t,.484,.53)
        else:
            cover = ramp(calc("ADD",up,calc("MULTIPLY",strata,.73)),1-0.02,1.)
        set_input("Base Color",mix(cover,rock,frost))
        set_input("Roughness",mix(vein,(.46,)*3+(1,),(.82,)*3+(1,)))
        bump(mix(cover,height,calc("MULTIPLY",strata,.21)),.87,2.2/scale)
    elif name in ("Enamel","Grip","Pick"):
        local = node("TexCoord").outputs["Object"]
        scratch = noise(319,3,(.08,3,3.4),local)
        pit = noise(80,5,(1.9,2.8,.77),local)
        ice = ramp(calc("ADD",pit,calc("MULTIPLY",scratch,.41)),.87,.92)
        if name=="Enamel":
            paint = mix(ramp(pit,.25,.64),(.18,.018,.002,1),(.93,.16,.017,1))
            chipped = ramp(scratch,.64,.71)
            base = mix(chipped,paint,(.24,.24,.23,1))
            set_input("Metallic",chipped)
        elif name=="Grip":
            base = mix(scratch,(.006,.005,.007,1),(.048,.031,.025,1))
        else:
            set_input("Metallic",calc("SUBTRACT",1,ice))
            base = mix(pit,(.125,.115,.13,1),(.49,.5,.53,1))
        set_input("Base Color",mix(ice,base,snow))
        set_input("Roughness",mix(scratch,(.12,)*3+(1,),(.54,)*3+(1,)))
        bump(calc("ADD",scratch,ice),.69,.00034)
    elif name == "massif" or name.startswith("岩"):
        far = name=="massif"
        scale = 1 if far else 64
        strata = noise(.39*scale,6,(1,1.7,4))
        joint = noise(1.8*scale,4,(2,1,.55))
        vein = ramp(calc("ADD",calc("MULTIPLY",joint,.36),strata),.52,.86)
        stone = mix(vein,(.014,.013,.015,1),(.16,.135,.115,1))
        up = node("SeparateXYZ",geo.outputs["Normal"]).outputs[2]
        cover = calc("ADD",up,calc("MULTIPLY",strata,.72))
        cover = calc("ADD",cover,calc("MULTIPLY",joint,.52))
        if far:
            ribs = noise(.096,5,(1.8,1.3,.4))
            cover = calc("ADD",cover,calc("MULTIPLY",calc("SUBTRACT",ribs,.5),1.05))
        cover = ramp(calc("MULTIPLY",cover,.5),.579 if far else .611,.61 if far else .662)
        set_input("Base Color",mix(cover,stone,snow))
        set_input("Roughness",.72)
        bump(mix(cover,vein,calc("MULTIPLY",strata,.34)),.78,.78/scale)
    elif name in ("地表","雪","雪粒"):
        drift = noise(23,5,(.6,1.9,1))
        grain = noise(590,2)
        h = calc("ADD",drift,calc("MULTIPLY",grain,.31))
        set_input("Base Color",mix(drift,(.47,.65,.83,1),(.95,.97,1,1)))
        set_input("Roughness",mix(grain,(.24,)*3+(1,),(.88,)*3+(1,)))
        set_input("IOR",1.31)
        set_input("Subsurface Weight",.105)
        set_input("Subsurface Scale",.006)
        set_input("Subsurface Radius",(.45,.74,1))
        bump(h,.86,.013)
    elif name.startswith(("Merino","Fleece")):
        f = noise(510,2,(1,1,3))
        base = (.53,.018,.005,1) if name.startswith("Merino") else (.96,.58,.19,1)
        set_input("Base Color",mix(f,tuple(v*.28 for v in base),base))
        set_input("Roughness",.85)
        set_input("Sheen Weight",.48)
        bump(f,.88,.00095)
    elif name=="Nickel steel":
        f = noise(222,3,(.16,3,5),node("TexCoord").outputs["Object"])
        set_input("Base Color",(.29,.315,.35,1))
        set_input("Metallic",1)
        set_input("Roughness",mix(f,(.09,.09,.09,1),(.47,.47,.47,1)))
        bump(f,.45,.00012)
    elif name=="Serac":
        set_input("Base Color",(.28,.64,.81,1))
        set_input("IOR",1.31)
        set_input("Transmission Weight",.68)
        set_input("Roughness",.23)
        bump(noise(60,3),.7,.003)
    else:
        raise ValueError(name)
    # Beer extinction along the primary ray only. No tint on the reflected light.
    if name=="massif":
        ray = node("LightPath")
        trans = calc("POWER", math.e,calc("MULTIPLY",ray.outputs["Ray Length"],-3.912/(6500 if dawn else 4000)))
        haze = calc("MULTIPLY",ray.outputs["Is Camera Ray"],calc("SUBTRACT",1,trans))
        scatter = node("Emission",(.43,.37,.53,1) if dawn else (.36,.49,.76,1),.34 if dawn else .78)
        out = node("MixShader",haze,shader.outputs[0],scatter.outputs[0])
        link(out.outputs[0],nodes.get("Material Output").inputs[0])
    return mat


def alpine_fibres(sc):
    """Seeded fine ribbon tufts attached to the actual wool faces, in local coordinates."""
    import numpy as np
    cap = sc.objects["KaiMesh000071"]
    data = cap.data
    xyz = np.empty(len(data.vertices)*3, np.float32)
    data.vertices.foreach_get("co",xyz)
    xyz = xyz.reshape(-1,3)
    faces = np.array([p.vertices[:] for p in data.polygons
                      if data.materials[p.material_index].name.startswith("SM03 Merino")])
    a,b,c = xyz[faces.T]
    normals = np.cross(b-a,c-a)
    area = np.linalg.norm(normals,axis=1)
    rng = np.random.default_rng(3357)
    count = 87000
    ix = rng.choice(len(a),count,p=area/area.sum())
    n = normals[ix]/area[ix,None]
    u = (b-a)[ix]
    u /= np.maximum(1e-8,np.linalg.norm(u,axis=1,keepdims=True))
    v = np.cross(n,u)
    p = (xyz[faces[ix]]*rng.dirichlet([1.,1.,1.],count)[:,:,None]).sum(axis=1)
    angle = rng.uniform(0,2*math.pi,(count,1))
    across = (.00004 + .00006*rng.random((count,1)))*(np.cos(angle)*u+np.sin(angle)*v)
    length = rng.uniform(.0003,.0027,(count,1))
    tip = p+length*(np.sin(angle)*u-np.cos(angle)*v+.48*n)
    strands = np.stack((p-across,p+across,tip),axis=1).astype(np.float32)
    mesh = bpy.data.meshes.new("Nap")
    mesh.vertices.add(count*3)
    mesh.vertices.foreach_set("co",strands.ravel())
    mesh.loops.add(count*3)
    mesh.loops.foreach_set("vertex_index",np.arange(3*count,dtype=np.int32))
    mesh.polygons.add(count)
    mesh.polygons.foreach_set("loop_start",np.arange(0,count*3,3,dtype=np.int32))
    mesh.update()
    mesh.materials.append(data.materials[0])
    wool = bpy.data.objects.new("Nap",mesh)
    sc.collection.objects.link(wool)
    wool.parent = cap


def alpine_motion(sc, meta, strip, axe):
    # Positions in Kai metres. Particle geometry is a shared unit sphere.
    land = sc.objects["KaiMesh000000"]
    land.shape_key_add(name="Imprint")
    clean = land.shape_key_add(name="Before impact")
    normal = meta["effects"]["impacts"][0]["event"]["normal"]
    for v in clean.data:
        x,y,z = v.co
        if x*x+y*y <= .145**2:
            v.co.z = (normal[2]*y-normal[0]*x)/normal[1]
    grains = {}
    source = None
    for a in meta["actors"]:
        if a["owner"]=="@grain":
            particle = sc.objects[a["label"]]
            particle.hide_render = True
            source = particle.data
    if source is None:
        raise ValueError("grain mesh missing")
    for slot in {row[0] for f in strip for row in f["grains"]}:
        particle = bpy.data.objects.new("Particle %d"%slot,source)
        sc.collection.objects.link(particle)
        grains[slot] = particle

    def move(o, pose, camera):
        xyz, (x,y,z,w) = pose
        local = TO_BLENDER @ Matrix.LocRotScale(Vector(xyz),Quaternion((w,x,y,z)),None)
        o.matrix_world = local if camera else local @ TO_KAI

    def apply(i,k):
        frame = strip[k]
        mound = sc.objects.get("Heave")
        if mound:
            mound.hide_render = not frame["marked"]
        if sc.objects.get("Spindrift"):
            advect_snow(sc,meta,frame["t"])
        move(sc.camera,frame["cameras"][i],True)
        move(axe,frame["axe"],False)
        value = 0 if frame["marked"] else 1
        if clean.value != value:
            clean.value = value
        active = set()
        for slot,(x,y,z),radius in frame["grains"]:
            p = grains[slot]
            p.location = (x,-z,y)
            p.scale = (radius,)*3
            active.add(slot)
        for slot,p in grains.items():
            if p.hide_render == (slot in active):
                p.hide_render = slot not in active
        bpy.context.view_layer.update()

    return apply


def arete_crag(data):
    """Split along two families of joints. Retain a closed lip below each snow cap."""
    import numpy as np
    bm = bmesh.new()
    bm.from_mesh(data)
    cap = bm.copy()
    bmesh.ops.delete(cap,geom=[f for f in cap.faces if f.material_index!=1],context='FACES')
    bmesh.ops.delete(bm,geom=[f for f in bm.faces if f.material_index!=0],context='FACES')
    if not cap.faces or not bm.faces:
        raise ValueError("Missing rock or snow cap")
    bmesh.ops.remove_doubles(cap,verts=list(cap.verts),dist=.00001)
    bmesh.ops.remove_doubles(bm,verts=list(bm.verts),dist=.00001)
    bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces))
    while len(bm.faces)<14000:
        bmesh.ops.subdivide_edges(bm,edges=list(bm.edges),cuts=1,use_grid_fill=True)
    bm.to_mesh(data)
    bm.free()
    data.update()
    xyz = np.empty(len(data.vertices)*3,dtype=np.float32)
    nor = np.empty_like(xyz)
    data.vertices.foreach_get("co",xyz)
    data.vertices.foreach_get("normal",nor)
    x,y,z = xyz.reshape(-1,3).T
    v = x+.45*y-.51*z
    a = 17*v+1.6*np.sin(8*y+11*z)+.12*np.sin(36*x+37*z)
    b = 27*(z+.28*x-.19*y)+.56*np.sin(9*x-7*y)
    knap = .014*np.tanh(6*np.sin(a))+.007*np.tanh(5*np.sin(b))
    knap -= .015*np.exp(-38*np.sin(a)**2)+.009*np.exp(-18*np.sin(b)**2)
    knap += .004*np.sin(104*x-54*y)*np.cos(83*z+19*x)
    xyz.reshape(-1,3)[:] += nor.reshape(-1,3)*knap[:,None]
    data.vertices.foreach_set("co",xyz)
    data.update()
    bm = bmesh.new()
    bm.from_mesh(data)
    bm.normal_update()
    for f in bm.faces:
        f.smooth = True
    for _ in range(5):
        bmesh.ops.smooth_vert(cap,verts=list(cap.verts),factor=.65,use_axis_x=True,use_axis_y=True,use_axis_z=True)
    for v in cap.verts:
        x,y,z = v.co
        v.co.z -= .031+.016*math.sin(13*x+7*y)+.009*math.sin(15*y-4*x)
        v.co.x += .012
    bmesh.ops.solidify(cap,geom=list(cap.faces),thickness=-.095)
    bmesh.ops.recalc_face_normals(cap,faces=list(cap.faces))
    for _ in range(3):
        bmesh.ops.smooth_vert(cap,verts=list(cap.verts),factor=.55,use_axis_x=True,use_axis_y=True,use_axis_z=True)
    for f in cap.faces:
        f.material_index = 1
        f.smooth = True
    # Both surfaces share the same mesh across placements.
    cap.to_mesh(data)
    cap.free()
    bm.from_mesh(data)
    bm.to_mesh(data)
    bm.free()
    data.update()


def arete_grit(sc,name,centres,radii,material,rng,parent=None):
    import numpy as np
    # Each broken crystal is a separate polyhedron. All grains share one mesh.
    unit = np.array([[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]])
    tri = np.array([[0,2,4],[2,1,4],[1,3,4],[3,0,4],[2,0,5],[1,2,5],[3,1,5],[0,3,5]])
    count = len(centres)
    cloud = centres[:,None,:]+radii[:,None,None]*(unit+rng.uniform(-.48,.48,(count,6,3)))
    indices = (tri.ravel()+6*np.arange(count)[:,None]).astype(np.int32)
    mesh = bpy.data.meshes.new(name)
    mesh.vertices.add(6*count)
    mesh.vertices.foreach_set("co",cloud.astype(np.float32).ravel())
    mesh.loops.add(indices.size)
    mesh.loops.foreach_set("vertex_index",indices.ravel())
    mesh.polygons.add(indices.size//3)
    mesh.polygons.foreach_set("loop_start",np.arange(0,indices.size,3,dtype=np.int32))
    mesh.update()
    mesh.materials.append(material)
    obj = bpy.data.objects.new(name,mesh)
    sc.collection.objects.link(obj)
    obj.parent = parent
    return obj


def arete_detail(sc,mountain,axe,snow):
    import numpy as np
    rng = np.random.default_rng(7103)
    mesh = mountain.data
    xyz = np.empty(len(mesh.vertices)*3,dtype=np.float32)
    mesh.vertices.foreach_get("co",xyz)
    x,y,z = xyz.reshape(-1,3).T
    r = np.hypot(x,y)
    # Large-scale fluting. Carve long near-vertical couloirs, branched faults, then bedding.
    lut = rng.uniform(-1.,1.,(317,317)).astype(np.float32)
    def fissure(p,q):
        i,j = np.floor(p).astype(np.int32),np.floor(q).astype(np.int32)
        u,v = p-i,q-j
        def row(k):
            return lut[k%317,i%317]*(1-u)+lut[k%317,(i+1)%317]*u
        return row(j)*(1-v)+row(j+1)*v

    for scale,amp in ((125,76),(67,52),(28,24),(12,8.5),(4,2.6),(1,.47)):
        weight = np.clip((r-5)/scale*.072,0,1)*np.clip(2.6-r/(scale*72),0,1)
        u = (x+.23*y+.28*z)/scale
        v = (y-.38*x-.21*z)/scale
        shear = fissure(u*.77+5,v*1.26)
        gully = fissure(u+.64*shear,v*.69+.24*shear)
        joint = fissure(u*2.12+13.5,v*1.14)
        gash = np.abs(gully)+.46*np.abs(joint)
        z += amp*weight*(.42-gash)
        y += amp*.24*weight*(gully-.6*joint)
    for scale,amp in ((73,6),(17,2.4),(2.6,.46)):
        w = np.clip((r-8)/scale*.52,0,1)*np.clip(2.1-r/(scale*68),0,1)
        u = (x+.22*y+.17*z)/scale+np.sin((x+.67*y)/scale*.7)*.95
        u += 1.8*np.sin(1.03*y/scale+.86*u)+.39*np.cos(2.25*(x-y)/scale)
        v = (z-.46*x+.16*y)/scale+.35*np.sin(u*2)+.72*fissure(y/scale,x/scale)
        z += w*amp*(.45-np.abs(np.sin(u*2.6))+.36*np.tanh(4*np.cos(v*4.5)))
        x += w*amp*.41*np.sin(v*2.8+u)
    mesh.vertices.foreach_set("co",xyz)
    for field in (mesh,sc.objects["KaiMesh000000"].data):
        # Imported normals refer to the uncut surface.
        if field.attributes.get("custom_normal"):
            field.attributes.remove(field.attributes["custom_normal"])
        field.update()
    mesh.update()
    land = sc.objects["KaiMesh000000"].data
    land.polygons.foreach_set("use_smooth",np.ones(len(land.polygons),dtype=bool))
    for v in land.vertices:
        x,y,z = v.co
        d = math.hypot(x,y)
        if .009<d<.145:
            t = math.sin(math.pi*(d-.009)/.136)
            v.co.z += t*(.019+.006*math.sin(110*x+80*y)+.007*math.sin(56*y-14*x))
    land.update()
    # Heave around the true contact. Coarse clasts and fines distributed in clusters.
    theta = rng.uniform(0,2*math.pi,240)
    radius = rng.uniform(.017,.129,len(theta))
    cx,cy = radius*np.cos(theta),radius*np.sin(theta)
    centres = np.column_stack((cx,cy,.09*cy+.011+.011*np.sin(theta*3+radius*49)))
    clasts = np.repeat(centres,38,axis=0)+rng.normal(0,.007,(38*len(theta),3))
    grit = np.concatenate([centres,clasts])
    sizes = np.r_[rng.uniform(.003,.016,len(centres)),rng.uniform(.00035,.0037,len(clasts))]
    arete_grit(sc,"Heave",grit,sizes,snow,rng)
    # Spindrift catches along the upper edge and on worn paint in local coordinates.
    points = []
    for face in axe.data.polygons:
        if face.center.z>.13 and (face.normal.z>.22 or face.center.z>.19):
            area = face.area
            verts = np.array([axe.data.vertices[i].co[:] for i in face.vertices])
            points.extend(rng.dirichlet([1.]*len(verts),rng.poisson(area*(172000 if face.normal.z>.2 else 20000)))@verts)
    points = np.asarray(points)
    arete_grit(sc,"Rime",points,rng.uniform(.00028,.0022,len(points)),snow,rng,axe)


def arete_world(sc,meta,axe,style):
    mountain = sc.objects["KaiMesh000001"]
    if len(mountain.data.vertices)!=1206016:
        raise ValueError("Unexpected ridge")
    alpine_drift(sc,axe)
    stone = alpine_material("Gneiss",True)
    snow = alpine_material("雪",True)
    arete_detail(sc,mountain,axe,snow)
    seen = set()
    for j in range(2,71):
        obj = sc.objects["KaiMesh%06d"%j]
        if obj==axe or obj.data in seen:
            continue
        seen.add(obj.data)
        obj.data.materials[0] = stone
        obj.data.materials[1] = snow
        arete_crag(obj.data)
    if len(seen)!=3:
        raise ValueError(("unexpected rocks",len(seen)))
    if style=="clay":
        clay = bpy.data.materials.new("Kaolin")
        clay.use_nodes = True
        shader = clay.node_tree.nodes.get("Principled BSDF")
        shader.inputs["Base Color"].default_value = (.45,.45,.45,1)
        shader.inputs["Roughness"].default_value = .84
        sc.view_layers[0].material_override = clay
    else:
        mountain.data.materials[0] = alpine_material("Arete",True,atmosphere=style=="master")
        if len(meta["nodes"])==72:
            spur = sc.objects["KaiMesh000072"]
            if not spur.data.materials[0].name.startswith("Serration"):
                raise ValueError("unexpected spur")
            spur.data.materials[0] = mountain.data.materials[0]
        sc.objects["KaiMesh000000"].data.materials[0] = snow
        for slot in axe.material_slots:
            name = slot.material.name
            slot.material = alpine_material("Pick" if name=="Nickel steel" else name,True)
        for slot in sc.objects["KaiMesh000071"].material_slots:
            slot.material = alpine_material(slot.material.name,True)
        alpine_fibres(sc)
        if style=="master":
            import numpy as np
            rng = np.random.default_rng(3195)
            x = rng.uniform(-3.4,3.4,27000)
            y = rng.uniform(.5,3.45,len(x))
            z = np.abs(rng.normal(0,.093,len(x)))+.058+.09*y+.034*np.sin(x*2+y*6)
            radii = .00019+.00136*rng.random(len(x))**4
            keep = rng.random(len(x)) < (.53+.42*np.sin(5*y+np.sin(3*x)+1.7*np.cos(9*z)))
            arete_grit(sc,"Spindrift",np.column_stack((x,y,z))[keep],radii[keep],snow,rng)
            advect_snow(sc,meta,meta["time"])


def advect_snow(sc,meta,t):
    x,y,z = meta["effects"]["weather"]["wind_m_s"]
    # Saltation lags the free wind, over a sloping bed.
    u = .46*(t-1.5)
    sc.objects["Spindrift"].location = (x*u,-z*u,(y-.09*z)*u+.026*math.sin(6.3*t))


def arete_atmosphere(sc,nt,bg,sky,sun,env):
    """Sky streaks use directions. Valley mist scatters actual scene illumination."""
    def make(kind,*args):
        n = tree.nodes.new("ShaderNode"+kind)
        for i,x in enumerate(args):
            if isinstance(x,bpy.types.NodeSocket):
                tree.links.new(x,n.inputs[i])
            else:
                n.inputs[i].default_value = x
        return n

    def calc(op,a,b):
        n = make("Math",a,b)
        n.operation = op
        return n.outputs[0]

    def fbm(p,k,scale,detail):
        coord = make("VectorMath",p,k)
        coord.operation = 'MULTIPLY'
        n = make("TexNoise",coord.outputs[0])
        n.inputs["Scale"].default_value = scale
        n.inputs["Detail"].default_value = detail
        n.inputs["Roughness"].default_value = .58
        return n.outputs[0]

    def smooth(v,lo,hi):
        n = make("MapRange",v,lo,hi,0,1)
        n.clamp = True
        n.interpolation_type = 'SMOOTHSTEP'
        return n.outputs[0]

    tree = nt
    direction = make("TexCoord").outputs["Generated"]
    z = make("SeparateXYZ",direction).outputs["Z"]
    clouds = fbm(direction,(.54,1.2,7.2),9,7)
    f = smooth(clouds,.49,.79)
    g = make("ValToRGB",z)
    grad = g.color_ramp
    grad.elements[0].color = (2.8,.93,.37,1)
    grad.elements[1].color = (.067,.16,.38,1)
    for i,color in [(.107,(1.55,.57,.36,1)),(.224,(.365,.256,.36,1)),(.403,(.076,.101,.194,1))]:
        grad.elements.new(i).color = color
    streaks = make("MixRGB",smooth(z,.08,.5),(2.05,.74,.56,1),(.33,.24,.38,1)).outputs[0]
    color = make("MixRGB",f,g.outputs[0],streaks).outputs[0]
    # Preserve physical sky radiance for diffuse bounce; mix the cloud dome into reflections.
    path = make("LightPath")
    weight = calc("MAXIMUM",path.outputs["Is Camera Ray"],calc("MULTIPLY",path.outputs["Is Glossy Ray"],.65))
    original = make("MixRGB",.18,sky.outputs[0],color).outputs[0]
    sky_mix = make("MixRGB",weight,original,color).outputs[0]
    tree.links.new(sky_mix,bg.inputs[0])
    tree.links.new(calc("ADD",.17,calc("MULTIPLY",weight,.74)),bg.inputs["Strength"])
    sun.energy,sun.color = 13.5,(1.,.475,.292)
    bpy.ops.mesh.primitive_cube_add(size=2,location=(0,0,710))
    fog = bpy.context.object
    fog.name = "Katabatic mist"
    fog.scale = (16000,16000,1340)
    mat = bpy.data.materials.new("Wind scoured inversion")
    mat.use_nodes = True
    tree = mat.node_tree
    tree.nodes.remove(tree.nodes.get("Principled BSDF"))
    xyz = make("NewGeometry").outputs["Position"]
    z = make("SeparateXYZ",xyz).outputs["Z"]
    wave = fbm(xyz,(.5,1.45,1.6),.0021,4)
    axis = calc("ADD",z,calc("MULTIPLY",calc("SUBTRACT",wave,.5),385))
    dist = calc("ABSOLUTE",calc("SUBTRACT",axis,60),0)
    bank = calc("SUBTRACT",1,smooth(dist,3,31))
    veil = calc("SUBTRACT",1,smooth(z,-35,env["haze"]["height_m"]))
    density = calc("MULTIPLY",veil,calc("ADD",.000085,calc("MULTIPLY",bank,.0021)))
    density = calc("ADD",density,.46/(env["haze"]["visibility_km"]*1000))
    scatter = make("VolumeScatter")
    scatter.inputs["Color"].default_value = (.69,.79,.99,1)
    scatter.inputs["Anisotropy"].default_value = .21
    tree.links.new(density,scatter.inputs["Density"])
    tree.links.new(scatter.outputs[0],tree.nodes.get("Material Output").inputs["Volume"])
    fog.data.materials.append(mat)


def alpine(req):
    from pathlib import Path
    import hashlib
    import shutil
    import time

    def digest(path):
        with path.open("rb") as f:
            return hashlib.file_digest(f,"sha256").hexdigest()

    if os.environ.get("KAI_TURN_HELD")!="1" or not os.environ.get("KAI_LAB_LOCK"):
        raise ValueError("Use cargo xtask alpine")
    plan_hash = digest(Path("plan.json"))
    if digest(Path(__file__))!=req["worker"] or digest(Path(bpy.app.binary_path))!=req["blender"]:
        raise ValueError("Worker changed")
    path = Path(req["base"])
    meta = json.loads(path.read_bytes())
    glb = path.with_name("scene.glb")
    if digest(path)!=req["transfer"] or digest(glb)!=meta["glb_sha256"]:
        raise ValueError("manifest")
    clear_scene()
    bpy.ops.import_scene.gltf(filepath=str(glb))
    sc = bpy.context.scene
    env = meta["environment"]
    dawn = env["sun_elevation_deg"] < 10
    arete = req.get("arete",False)
    owner = meta["nodes"][3]["id"]
    axe = sc.objects[next(a["label"] for a in meta["actors"] if a["owner"]==owner)]
    if arete and req["style"]!="raw":
        arete_world(sc,meta,axe,req["style"])
    elif req["style"]!="raw":
        ridge = alpine_relief(sc)
        ridge.data.materials.append(alpine_material("massif",dawn))
        mats = {}
        for obj in sc.objects:
            if obj.type!="MESH" or obj.hide_render:
                continue
            for slot in obj.material_slots:
                name = slot.material.name
                if name.startswith("Merino") or name in ("地表","雪","雪粒","Nickel steel","Serac","Fleece"):
                    if name not in mats:
                        mats[name] = alpine_material(name,dawn)
                    slot.material = mats[name]
        if dawn:
            alpine_fibres(sc)
    if not dawn:
        # Photograph the original composition before the SM02 accessory was placed.
        sc.objects["KaiMesh000071"].hide_render = True
    motion = None
    if req.get("tracks"):
        tracks = Path(req["tracks"])
        if digest(tracks)!=req["strip_sha"]:
            raise ValueError("Motion strip changed")
        strip = json.loads(tracks.read_bytes())
        if strip["transfer"]!=req["transfer"] or strip["fps"]!=24:
            raise ValueError("Different shot")
        motion = alpine_motion(sc,meta,strip["frames"],axe)
    tex = bpy.data.worlds.new("Alpine sky")
    sc.world = tex
    tex.use_nodes = True
    nt = tex.node_tree
    sky = nt.nodes.new("ShaderNodeTexSky")
    el, az = map(math.radians,(env["sun_elevation_deg"],env["sun_azimuth_deg"]))
    sky.sun_disc = False
    sky.sun_elevation, sky.sun_rotation, sky.altitude = el, math.pi-az, env["altitude_m"]
    sky.aerosol_density = env["aerosol"]
    bg = nt.nodes.get("Background")
    nt.links.new(sky.outputs[0],bg.inputs[0])
    bg.inputs[1].default_value = (.115 if dawn else .19)*env["sky_intensity"]
    sun = bpy.data.lights.new("Sun","SUN")
    sun.energy, sun.angle = (10 if dawn else 9)*env["sun_intensity"], math.radians(.53)
    sun.color = (1,.445,.19) if dawn else (1,.896,.77)
    ob = bpy.data.objects.new("Sun",sun)
    sc.collection.objects.link(ob)
    direction = Vector((math.sin(az)*math.cos(el),-math.cos(az)*math.cos(el),math.sin(el)))
    ob.rotation_euler = (-direction).to_track_quat("-Z","Y").to_euler()
    if arete and req["style"]=="master":
        arete_atmosphere(sc,nt,bg,sky,sun,env)
    r = sc.render
    r.resolution_x, r.resolution_y, r.resolution_percentage = req["width"],req["height"],100
    r.image_settings.file_format = "PNG"
    r.image_settings.color_depth = "16"
    r.image_settings.color_mode = "RGB"
    r.image_settings.compression = 15
    r.use_persistent_data = True
    device = use_cycles(sc,req["samples"])
    if not device or "OPTIX" not in device:
        raise ValueError("OptiX required")
    hardware = Path("device.json")
    hardware_id = dict(device=device,version=bpy.app.version_string,build=bpy.app.build_hash.decode())
    if hardware.exists():
        if json.loads(hardware.read_bytes())!=hardware_id:
            raise ValueError("Different renderer")
    else:
        with hardware.open("x",encoding="utf8") as f:
            json.dump(hardware_id,f)
    sc.cycles.use_adaptive_sampling = False
    sc.cycles.max_bounces, sc.cycles.diffuse_bounces = 8, 4
    sc.view_settings.view_transform = "AgX"
    sc.view_settings.look = "AgX - Medium High Contrast"
    focus = {6:.74,7:.49,8:.64,9:1.00,12:.61}
    if arete:
        focus.update({4:.86,5:2.62})
    r.fps = 24
    for i in req["cameras"]:
        cam = sc.objects["KaiCamera%06d"%i]
        sc.camera = cam
        c = meta["cameras"][i]
        cam.data.sensor_fit = "VERTICAL"
        cam.data.sensor_height, cam.data.lens = c["sensor_height_mm"], c["focal_length_mm"]
        cam.data.clip_start, cam.data.clip_end = c["near_m"], 25000 if arete else 10000
        cam.data.dof.use_dof = i in focus
        cam.data.dof.focus_distance = focus.get(i,150)
        cam.data.dof.aperture_fstop = 14 if i in (7,9) else 8
        sc.view_settings.exposure = c["exposure_ev"] - (2.95 if dawn else 2.65)
        for k in range(*req["ranges"][str(i)]):
            key = "%02d-%04d"%(i,k)
            record = Path(key+".json")
            if record.exists():
                previous = json.loads(record.read_bytes())
                if digest(Path(previous["file"]))!=previous["sha256"]:
                    raise ValueError("frame damaged "+key)
                continue
            if Path("STOP").exists():
                raise InterruptedError(key)
            if shutil.disk_usage(".").free < 10*2**30 + 12*req["width"]*req["height"]:
                raise OSError("space")
            if motion is not None:
                motion(i,k)
            start = time.monotonic()
            target = Path(key+"-%d.png"%time.time_ns())
            r.filepath = str(target.absolute())
            bpy.ops.render.render(write_still=True)
            result = dict(file=target.name,plan=plan_hash,sha256=digest(target),seconds=time.monotonic()-start,
                          camera=i,frame=k,position=list(cam.location),lens=cam.data.lens,
                          device=device,samples=sc.cycles.samples,exposure=sc.view_settings.exposure)
            temp = target.with_suffix(".part")
            temp.write_text(json.dumps(result),encoding="utf8")
            temp.rename(record)
            print(result,flush=True)
    return {"device":device}


def main():
    with open(sys.argv[sys.argv.index("--") + 1], encoding="utf-8") as f:
        req = json.load(f)
    try:
        report = {"alpine": alpine, "generate": generate, "convert": convert, "render": render, "world": world, "movie": movie}[req["mode"]](req)
        report["ok"] = True
    except Exception as e:  # 理由を界へ返してから失敗で終わる
        with open("report.json", "w", encoding="utf-8") as f:
            json.dump({"ok": False, "error": str(e)}, f, ensure_ascii=False)
        raise
    with open("report.json", "w", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False)
    progress(1.0, "界へ渡しています")


main()
