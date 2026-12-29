//! AI と CLI に見せるツールの一覧。名前・スキーマ・処理をここ 1 か所に置く (ADR 0005)。

use crate::aero::AeroParams;
use crate::blender::outline;
use crate::job::Job;
use crate::model::{FileRole, Recipe};
use crate::service::*;
use crate::{KaiError, Result};
use kai_geom::{Keyframe, Material, Primitive, Transform};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::Duration;

const MAX_WAIT: u64 = 50;

pub struct Output {
    pub value: Value,
    pub png: Option<Vec<u8>>,
}
impl From<Value> for Output {
    fn from(value: Value) -> Self {
        Self { value, png: None }
    }
}

type Handler = fn(&Kai, Value) -> Result<Output>;

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub read_only: bool,
    pub schema: Value,
    pub(crate) run: Handler,
}

impl Tool {
    pub fn open_world(&self) -> bool {
        matches!(self.name, "review_share" | "shelf_send" | "review_shares" | "review_revoke" | "review_receive" | "world_window_send")
    }
}

pub(crate) fn args<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| KaiError::invalid(format!("引数が正しくありません: {e}")))
}

pub(crate) fn job_view(mut j: Job) -> Value {
    j.params = outline(j.params);
    json!(j)
}

pub(crate) fn obj(required: &[&str], props: Value) -> Value {
    json!({"type": "object", "additionalProperties": false, "required": required, "properties": props})
}
pub(crate) fn with(mut a: Value, b: Value) -> Value {
    for (k, v) in b.as_object().expect("object") {
        a[k] = v.clone();
    }
    a
}
pub(crate) fn s(d: &str) -> Value {
    json!({"type": "string", "description": d})
}
pub(crate) fn vec3(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": d})
}
pub(crate) fn int(d: &str, lo: u32, hi: u32) -> Value {
    json!({"type": "integer", "minimum": lo, "maximum": hi, "description": d})
}
pub(crate) fn material() -> Value {
    json!({"type": "object", "additionalProperties": false, "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
        "properties": {"name": {"type": "string"}, "base_color": {"type": "array", "items": {"type": "number", "minimum": 0, "maximum": 1}, "minItems": 4, "maxItems": 4},
            "metallic": {"type": "number", "minimum": 0, "maximum": 1}, "roughness": {"type": "number", "minimum": 0, "maximum": 1},
            "emissive": vec3("発光 (線形 RGB)"), "double_sided": {"type": "boolean"},
            "alpha_mode": {"enum": ["opaque", "mask", "blend"], "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない"},
            "clearcoat": {"type": "number", "minimum": 0, "maximum": 1, "description": "塗装の上の透明な層。世界の表示と Cycles に効く"}, "clearcoat_roughness": {"type": "number", "minimum": 0, "maximum": 1}}})
}
fn primitive() -> Value {
    json!({"description": "基本形状。原点は中心、単位は m", "oneOf": [
        obj(&["shape", "size"], json!({"shape": {"const": "box"}, "size": vec3("[x, y, z] m")})),
        obj(&["shape", "radius"], json!({"shape": {"const": "sphere"}, "radius": {"type": "number"}, "segments": int("4 の倍数", 4, 512)})),
        obj(&["shape", "radius", "height"], json!({"shape": {"const": "cylinder"}, "radius": {"type": "number"}, "height": {"type": "number", "description": "Y 方向"}, "segments": int("4 の倍数", 4, 512)})),
        obj(&["shape", "height"], json!({"shape": {"const": "conifer"}, "height": {"type": "number", "description": "先端までの高さ m。原点は根元。材質は形と一緒に決まる"}, "seed": {"type": "integer", "minimum": 0}, "snow": {"type": "number", "minimum": 0, "maximum": 1}})),
        obj(&["shape", "size"], json!({"shape": {"const": "rock"}, "size": vec3("およその大きさ [x, y, z] m"), "seed": {"type": "integer", "minimum": 0}, "snow": {"type": "number", "minimum": 0, "maximum": 1}})),
        obj(&["shape", "size"], json!({"shape": {"const": "plane"}, "size": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "[x, z] m"}})),
    ]})
}
pub(crate) fn project() -> Value {
    json!({"project": s("作品名 (project_list で確認)")})
}
pub(crate) fn request() -> Value {
    json!({"request_id": s("再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする")})
}
pub(crate) fn base() -> Value {
    json!({"base_generation": {"type": "integer", "minimum": 0, "description": "scene_inspect で見た generation。違えば conflict になる"}})
}
pub(crate) fn wait() -> Value {
    json!({"wait_seconds": int("完了を待つ秒数。過ぎたら途中の状態を返す", 0, MAX_WAIT as u32)})
}

pub fn all() -> Vec<Tool> {
    let mut list = modeling();
    list.push(crate::detail::tool());
    list.extend(crate::world_tools::all());
    list
}

fn modeling() -> Vec<Tool> {
    let t = |name, read_only, description, schema, run| Tool { name, description, read_only, schema, run };
    let part_common = json!({"size": vec3("界の軸での外形 [x, y, z] m。Y が上"), "location": vec3("中心の位置 m"), "rotation_deg": vec3("内在的 XYZ オイラー角。度"), "segments": int("丸い形の分割数。4 の倍数", 4, 256)});
    let bevel = json!({"bevel": obj(&["width"], json!({"width": {"type": "number", "description": "m"}, "segments": int("丸めの分割数。solidcraft_generate では使わない", 1, 16)}))});
    let axis = |d: &str| json!({"enum": ["x", "y", "z"], "description": d});
    let strength = json!({"type": "number", "minimum": 0, "maximum": 1, "description": "0 で滑らか、1 で角"});
    let loft = obj(
        &["sections"],
        json!({
            "sections": {"type": "array", "minItems": 2, "maxItems": 128, "description": "断面の並び。面はすべての点を通る", "items": {"type": "array", "minItems": 2, "maxItems": 128, "items": vec3("location からの位置 m"), "description": "輪を回る順の点。数はすべての断面で同じ。両端の断面は、全部同じ点にすると 1 点に閉じる"}},
            "mirror": axis("半分だけ書き、この軸の向きに折り返す。折り返す面の上に置けるのは最初と最後の点だけ"),
            "closed": {"type": "boolean", "description": "最後の断面を最初につなぐ (輪・縁取り)"},
            "creases": {"type": "array", "maxItems": 128, "description": "点の列に沿う折れ目", "items": obj(&["point", "strength"], json!({"point": int("断面の中の点の番号 (0 から)", 0, 127), "strength": strength.clone(), "first": int("効き始める断面。省くと最初から", 0, 127), "last": int("効き終わる断面。省くと最後まで", 0, 127)}))},
            "section_creases": {"type": "array", "maxItems": 128, "description": "断面に沿う折れ目", "items": obj(&["section", "strength"], json!({"section": int("断面の番号 (0 から)", 0, 127), "strength": strength}))},
            "steps": {"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "integer", "minimum": 1, "maximum": 16}, "description": "[断面の間, 点の間] の分割。既定 [4, 4]"},
            "repeat": obj(&["axis", "count"], json!({"axis": axis("部品の原点を通る軸"), "count": int("等間隔に並べる数", 2, 64)})),
        }),
    );
    // SolidCraft には曲面が無いので、loft を含まない形を見せる
    let part = |curved: bool| {
        let mut names = vec!["box", "sphere", "cylinder", "cone", "torus"];
        let mut shape = json!({"shape": {"description": "cylinder と cone の軸は Y。torus は XZ 平面に寝て、太さは size の y"}});
        let mut common = part_common.clone();
        let mut need = vec!["shape", "size"];
        if curved {
            names.push("loft");
            shape["shape"]["description"] = json!(
                "cylinder と cone の軸は Y。torus は XZ 平面に寝て、太さは size の y。loft は断面をつないだ滑らかな曲面で、size の代わりに loft を渡す。bevel は付けられない"
            );
            shape["loft"] = loft.clone();
            common["size"] = vec3("界の軸での外形 [x, y, z] m。Y が上。loft 以外では必須");
            need.pop();
        }
        shape["shape"]["enum"] = json!(names);
        let cut = obj(&need, with(shape.clone(), with(common.clone(), json!({"location": vec3("部品の中心 (loft は原点) からの位置 m")}))));
        need.insert(0, "name");
        obj(
            &need,
            with(
                with(shape, common),
                with(
                    bevel.clone(),
                    json!({"name": s("部品の名前。重複不可"), "cuts": {"type": "array", "items": cut, "description": "くり抜く形"}, "material": material()}),
                ),
            ),
        )
    };
    let edit = obj(
        &["object"],
        with(
            bevel.clone(),
            json!({"object": s("直す部品の名前 (revision_inspect の parts の object)"), "delete": {"type": "boolean"}, "size": vec3("新しい外形 m。くり抜いた部品では、穴と角の丸めも一緒に伸び縮みする (警告が付く)"), "location": vec3("新しい位置 m"), "rotation_deg": vec3("度"), "material": material()}),
        ),
    );
    vec![
        t(
            "project_create",
            false,
            "界の作品を新しく作る",
            obj(
                &["project"],
                json!({"project": s("80 文字以内の名前"), "sample": {"type": "boolean", "description": "true なら、山小屋と雪の峠の見本を入れて始める"}}),
            ),
            |k, v| {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct A {
                    project: String,
                    #[serde(default)]
                    sample: bool,
                }
                let a: A = args(v)?;
                let store = if a.sample { k.create_sample(&a.project)? } else { k.create_project(&a.project)? };
                Ok(k.inspect_scene(&store)?.into())
            },
        ),
        t("project_list", true, "作品の一覧", obj(&[], json!({})), |k, _| Ok(json!({"projects": k.list_projects()?}).into())),
        t(
            "edit_history",
            true,
            "造形または指定した世界の世代・現在の操作・直前からの履歴 (15 件まで) とやり直せる操作 (16 件まで)。保存時刻・編集元・操作名を返す",
            obj(&["project"], with(project(), json!({"world_id": s("世界の ID。省くと造形の履歴")}))),
            |k, v| {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct A {
                    project: String,
                    world_id: Option<String>,
                }
                let a: A = args(v)?;
                Ok(json!(k.edit_history(&k.open_project(&a.project)?, a.world_id.as_deref())?).into())
            },
        ),
        t(
            "scene_inspect",
            true,
            "シーンの階層・位置・寸法・使っている版と、編集に必要な generation を返す",
            obj(&["project"], project()),
            |k, v| {
                let a: ProjectArg = args(v)?;
                Ok(k.inspect_scene(&k.open_project(&a.project)?)?.into())
            },
        ),
        t(
            "mesh_create_primitive",
            false,
            "界のエンジンで基本形状を作ってシーンに置く",
            obj(
                &["project", "name", "primitive"],
                with(
                    with(project(), request()),
                    json!({"name": s("モデルの名前"), "primitive": primitive(), "material": material(), "location": vec3("m"), "rotation_deg": vec3("度"), "scale": vec3("拡大率"), "note": s("変更の説明"), "prompt": s("人の依頼文。履歴に残る")}),
                ),
            ),
            |k, v| {
                let payload = v.to_string();
                let a: CreateArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let edit = k.edit_with(&format!("{}を追加", a.name), None, a.request_id, payload);
                let t = patch_transform(Transform::default(), a.location, a.rotation_deg, a.scale);
                let made = k.create_primitive(
                    &store,
                    &edit,
                    &a.name,
                    Recipe { primitive: a.primitive, material: a.material },
                    t,
                    About { note: a.note.unwrap_or_else(|| "基本形状を作成".into()), prompt: a.prompt },
                )?;
                created(&store, made)
            },
        ),
        t(
            "mesh_revise_primitive",
            false,
            "界の基本形状の寸法・材質を変えた新しい版を作る。元の版は残る",
            obj(
                &["project", "asset_id", "primitive", "base_generation"],
                with(
                    with(project(), with(request(), base())),
                    json!({"asset_id": s("モデルの ID"), "primitive": primitive(), "material": material(), "note": s("変更の説明"), "prompt": s("人の依頼文")}),
                ),
            ),
            |k, v| {
                let payload = v.to_string();
                let a: ReviseArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let edit = k.edit_with("寸法・材質を変更", Some(a.base_generation), a.request_id, payload);
                if let Some(done) = k.replayed(&store, &edit)? {
                    return created(&store, done);
                }
                let snap = store.load()?;
                let current = store.revision(&find_asset(&snap.state, &a.asset_id)?.current)?;
                let material = a.material.or(current.recipe.map(|r| r.material)).unwrap_or_default();
                let made = k.revise_primitive(
                    &store,
                    &edit,
                    &a.asset_id,
                    Recipe { primitive: a.primitive, material },
                    About { note: a.note.unwrap_or_else(|| "寸法・材質を変更".into()), prompt: a.prompt },
                )?;
                created(&store, made)
            },
        ),
        t(
            "node_update",
            false,
            "シーンに置いたモデルの位置・回転・拡大・材質・表示・親・キーフレームを変える。指定した項目だけが変わる",
            obj(
                &["project", "node_id", "base_generation"],
                with(
                    with(project(), with(request(), base())),
                    json!({"node_id": s(""), "name": s(""), "location": vec3("m"), "rotation_deg": vec3("度"), "scale": vec3("拡大率"),
                "material": material(), "clear_material": {"type": "boolean", "description": "材質の差し替えをやめる"}, "visible": {"type": "boolean"}, "parent": s("親の配置 ID"), "clear_parent": {"type": "boolean"},
                "keyframes": {"type": "array", "maxItems": 10000, "description": "全体を置き換える。空なら動きを消す", "items": obj(&["time", "location"], json!({"time": {"type": "number", "description": "秒"}, "location": vec3("m"), "rotation_deg": vec3("度"), "scale": vec3("拡大率")}))}}),
                ),
            ),
            |k, v| {
                let payload = v.to_string();
                let a: NodeArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let mut edit = k.edit_with("", Some(a.base_generation), a.request_id, payload);
                if let Some(g) = k.replayed::<u64>(&store, &edit)? {
                    return Ok(json!({"generation": g, "scene": k.inspect_scene(&store)?}).into());
                }
                let snap = store.load()?;
                let node = snap.state.nodes.iter().find(|n| n.id == a.node_id).ok_or_else(|| KaiError::not_found("配置がありません"))?;
                let moved = a.location.is_some() || a.rotation_deg.is_some() || a.scale.is_some();
                let patch = NodePatch {
                    name: a.name,
                    transform: moved.then(|| patch_transform(node.transform, a.location, a.rotation_deg, a.scale)),
                    material: if a.clear_material { Some(None) } else { a.material.map(Some) },
                    visible: a.visible,
                    parent: if a.clear_parent { Some(None) } else { a.parent.map(Some) },
                    keyframes: a.keyframes.map(|ks| {
                        ks.into_iter()
                            .map(|f| Keyframe {
                                time: f.time,
                                transform: patch_transform(node.transform, Some(f.location), f.rotation_deg, f.scale),
                                ease: Default::default(),
                            })
                            .collect()
                    }),
                };
                edit.label = format!("{}を変更", node.name);
                let g = k.update_node(&store, &edit, &a.node_id, patch)?;
                Ok(json!({"generation": g, "scene": k.inspect_scene(&store)?}).into())
            },
        ),
        t(
            "node_remove",
            false,
            "シーンから外す。モデルと履歴は消えず、scene_undo で戻せる",
            obj(&["project", "node_id", "base_generation"], with(with(project(), with(request(), base())), json!({"node_id": s("")}))),
            |k, v| {
                let payload = v.to_string();
                let a: RemoveArg = args(v)?;
                let store = k.open_project(&a.project)?;
                Ok(json!({"generation": k.remove_node(&store, &k.edit_with("シーンから外す", Some(a.base_generation), a.request_id, payload), &a.node_id)?}).into())
            },
        ),
        t("scene_undo", false, "直前の編集を取り消す", obj(&["project", "base_generation"], with(project(), base())), |k, v| {
            let a: BaseArg = args(v)?;
            Ok(json!({"generation": k.undo(&k.open_project(&a.project)?, Some(a.base_generation))?}).into())
        }),
        t(
            "scene_redo",
            false,
            "取り消した編集をやり直す",
            obj(&["project", "base_generation"], with(project(), base())),
            |k, v| {
                let a: BaseArg = args(v)?;
                Ok(json!({"generation": k.redo(&k.open_project(&a.project)?, Some(a.base_generation))?}).into())
            },
        ),
        t(
            "asset_import",
            false,
            "作品の中 (ふつうは imports/) に置いた .glb / .blend を取り込む。作品の外は読めない。.blend は埋め込みスクリプトを実行せずに Blender で変換する処理になる",
            obj(
                &["project", "path"],
                with(
                    with(project(), with(request(), wait())),
                    json!({"path": s("例: imports/car.glb"), "source_path": s("GLB に添える編集用の原本 (.sc / .blend / .FCStd / .step)"), "solid_path": s("GLB に添える STEP"), "made_with": s("作ったソフトと版。例: SolidCraft 0.75.0"), "name": s(""), "asset_id": s("指定すると、そのモデルの新しい版になる"), "note": s(""), "prompt": s("制作時の依頼文")}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let payload = v.to_string();
                let store = take_project(k, &mut v)?;
                let p: ImportParams = args(v)?;
                let edit = k.edit_with("取り込み", None, request_id.clone(), payload);
                match k.import(&store, &edit, p, JobOptions { request_id, retry_of: None })? {
                    Imported::Done(c) => created(&store, c),
                    Imported::Job(j) => Ok(job_view(k.wait_job(&store, &j.id, wait)?).into()),
                }
            },
        ),
        t(
            "asset_export",
            false,
            "exports/ へ書き出す。同じ名前があれば上書きせず失敗する。revision_id が無ければシーン全体の GLB",
            obj(
                &["project", "file"],
                with(
                    project(),
                    json!({"file": s("例: car.glb"), "revision_id": s(""), "role": {"enum": ["display", "source", "solid"], "description": "display = GLB、source = .blend などの原本"}}),
                ),
            ),
            |k, v| {
                let a: ExportArg = args(v)?;
                let store = k.open_project(&a.project)?;
                Ok(match a.revision_id {
                    Some(id) => k.export_revision(&store, &id, a.role.unwrap_or(FileRole::Display), &a.file)?,
                    None => k.export_scene(&store, &a.file)?,
                }
                .into())
            },
        ),
        t("engine_list", true, "使えるエンジンと、それぞれの版・対応機能", obj(&[], json!({})), |k, _| {
            Ok(json!({"engines": k.engines()}).into())
        }),
        t(
            "blender_generate",
            false,
            "Blender を起動して部品を組み合わせたモデルを作り (箱などの基本の形と、断面をつないだ滑らかな曲面 loft)、原本 (.blend) と表示用 (GLB) を界に登録する処理。新しく作るときは name と parts、既存モデルの修正版は asset_id と edits (部品を足すなら parts も) を渡す。元の版は残る。新しいモデルは原点を基準に置かれるので、並べるときは node_update で動かす。wait_seconds で完了を待つか、job_status で確認する",
            obj(
                &["project"],
                with(
                    with(project(), with(request(), wait())),
                    json!({"name": s("新しいモデルの名前"), "asset_id": s("修正版を作るモデルの ID"), "parts": {"type": "array", "maxItems": 500, "items": part(true)}, "edits": {"type": "array", "maxItems": 500, "items": edit}, "note": s("変更の説明"), "prompt": s("人の依頼文。履歴に残る")}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let j = k.generate(&store, args(v)?, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "solidcraft_generate",
            false,
            "SolidCraft (CAD) で、blender_generate と同じ parts から厳密なソリッドを作り、原本 (.sc)・STEP・表示用 GLB を界に登録する処理。寸法精度の要る機械部品や、同じ形を Blender と比べたいときに使う。楕円の球・円柱、球・ドーナツの角の丸め、滑らかな曲面 (loft) は作れない。segments (bevel の中も) は使わない。新しく作るときは name と parts を渡す。部品ごとの修正 (edits) はできないので、既存モデルを直すときは asset_id と、作り直す parts の全部を渡す",
            obj(
                &["project", "parts"],
                with(
                    with(project(), with(request(), wait())),
                    json!({"name": s("新しいモデルの名前"), "asset_id": s("修正版を作るモデルの ID"), "parts": {"type": "array", "minItems": 1, "maxItems": 500, "items": part(false)}, "note": s("変更の説明"), "prompt": s("人の依頼文。履歴に残る")}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let j = k.generate_solid(&store, args(v)?, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "blender_render",
            false,
            "版を Blender の Cycles で描く処理。画像は derived/ に置く",
            obj(
                &["project", "revision_id"],
                with(
                    with(project(), with(request(), wait())),
                    json!({"revision_id": s(""), "width": int("px", 64, 4096), "height": int("px", 64, 4096), "samples": int("", 1, 1024), "yaw_deg": {"type": "number"}, "pitch_deg": {"type": "number"}}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let j = k.render(&store, args(v)?, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "blender_open",
            false,
            "原本の複製を Blender の画面で開く。人が画面で直したいときに使う",
            obj(&["project", "revision_id"], with(project(), json!({"revision_id": s("")}))),
            |k, v| {
                let a: RevArg = args(v)?;
                Ok(k.open_in_blender(&k.open_project(&a.project)?, &a.revision_id)?.into())
            },
        ),
        t(
            "aero_analyze",
            false,
            "1 つの版のまわりの気流を GPU で解き、抵抗と上下の力、空気の速さの断面図を返す処理。形どうしを比べるための値で、実物の値ではない (流線形では抵抗が大きめに出る)。比べるときは front・ground・cells をそろえる。作品は変えない。車 1 台で 1〜3 分かかるので、job_status で待つ",
            obj(
                &["project", "revision_id", "front"],
                with(
                    with(project(), with(request(), wait())),
                    json!({"revision_id": s("調べる版"), "front": {"enum": ["+x", "-x", "+z", "-z"], "description": "形の前の向き。空気は前から後ろへ流れる"},
                        "wheels": {"type": "array", "maxItems": 8, "description": "転がる車輪。前輪と後輪は別の組にし、左右は同じ組にする。省くと回さない",
                            "items": obj(&["parts"], json!({"parts": {"type": "array", "minItems": 1, "items": {"type": "string"}, "description": "一緒に回る部品の名前の始まり (例: タイヤ前, リム前)"}}))},
                        "ground": {"type": "boolean", "description": "走る床の上に置く。既定 true。false なら宙に浮かせる"},
                        "cells": int("形の長さを割る数。既定 180。大きいほど細かく遅い", 16, 240)}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let p: AeroParams = args(v)?;
                let j = k.analyze_aero(&store, p, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "job_status",
            true,
            "処理の状態・進み具合・結果・失敗の理由。job_id が無ければ新しい順の一覧",
            obj(
                &["project"],
                with(
                    with(project(), wait()),
                    json!({"job_id": s(""), "include_log": {"type": "boolean", "description": "エンジンのログの末尾も返す"}}),
                ),
            ),
            |k, v| {
                let a: JobArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let Some(id) = a.job_id else {
                    let jobs: Vec<Value> = store.jobs()?.into_iter().take(50).map(|j| json!({"job_id": j.id, "kind": j.kind, "engine": j.engine, "status": j.status, "progress": j.progress, "message": j.message, "created_at": j.created_at})).collect();
                    return Ok(json!({"jobs": jobs}).into());
                };
                let mut v = job_view(k.wait_job(&store, &id, Duration::from_secs(a.wait_seconds.min(MAX_WAIT)))?);
                if a.include_log {
                    v["log"] = json!(store.job_log(&id, 8000)?);
                }
                Ok(v.into())
            },
        ),
        t(
            "job_cancel",
            false,
            "待機中・実行中の処理を止める。界が起動したプロセスだけが止まる",
            obj(&["project", "job_id"], with(project(), json!({"job_id": s("")}))),
            |k, v| {
                let a: JobArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let id = a.job_id.ok_or_else(|| KaiError::invalid("job_id が必要です"))?;
                store.request_cancel(&id)?;
                Ok(job_view(k.wait_job(&store, &id, Duration::from_secs(10))?).into())
            },
        ),
        t(
            "job_retry",
            false,
            "失敗・中止・中断した処理を同じ内容でやり直す。新しい処理になる",
            obj(&["project", "job_id"], with(with(project(), with(request(), wait())), json!({"job_id": s("")}))),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let a: JobArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let j = k.retry(&store, &a.job_id.ok_or_else(|| KaiError::invalid("job_id が必要です"))?, request_id)?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "revision_list",
            true,
            "モデルの版の一覧。取り消した版も残っている",
            obj(&["project", "asset_id"], with(project(), json!({"asset_id": s("")}))),
            |k, v| {
                let a: AssetArg = args(v)?;
                let store = k.open_project(&a.project)?;
                let current = store.load()?.state.assets.iter().find(|x| x.id == a.asset_id).map(|x| x.current.clone());
                Ok(json!({"current": current, "revisions": store.revisions(&a.asset_id)?.iter().map(rev_summary).collect::<Vec<_>>()})
                    .into())
            },
        ),
        t(
            "revision_inspect",
            true,
            "版の由来・パラメーター・検証結果・部品。界が今測り直した値も返す",
            obj(&["project", "revision_id"], with(project(), json!({"revision_id": s("")}))),
            |k, v| {
                let a: RevArg = args(v)?;
                Ok(k.inspect_revision(&k.open_project(&a.project)?, &a.revision_id)?.into())
            },
        ),
        t(
            "revision_compare",
            true,
            "2 つの版の寸法・面積・体積・材質の差",
            obj(&["project", "a", "b"], with(project(), json!({"a": s("版 ID"), "b": s("版 ID")}))),
            |k, v| {
                let a: CompareArg = args(v)?;
                Ok(k.compare(&k.open_project(&a.project)?, &a.a, &a.b)?.into())
            },
        ),
        t(
            "revision_activate",
            false,
            "表示に使う版を切り替える",
            obj(
                &["project", "asset_id", "revision_id", "base_generation"],
                with(with(project(), with(request(), base())), json!({"asset_id": s(""), "revision_id": s("")})),
            ),
            |k, v| {
                let payload = v.to_string();
                let a: ActivateArg = args(v)?;
                let store = k.open_project(&a.project)?;
                Ok(json!({"generation": k.set_current(&store, &k.edit_with("版を切り替え", Some(a.base_generation), a.request_id, payload), &a.asset_id, &a.revision_id)?}).into())
            },
        ),
        t(
            "preview_views",
            false,
            "保存した版を同じ縮尺で正投影し、左上から正面・右、上・斜めの 2 × 2 に並べた PNG と、寸法・検査状態を返す。作品内の derived に 1 枚保存",
            obj(
                &["project", "revision_id"],
                with(
                    project(),
                    json!({"revision_id":s("保存した版の ID"),"side":int("1 枠の辺 (px)。既定 512",128,1024),"wireframe":{"type":"boolean"}}),
                ),
            ),
            |k, v| {
                let a: ViewsArg = args(v)?;
                let (value, png) = k.preview_views(&k.open_project(&a.project)?, &a.revision_id, a.side.unwrap_or(512), a.wireframe)?;
                Ok(Output { value, png: Some(png) })
            },
        ),
        t(
            "preview_capture",
            true,
            "界のエンジンでシーン、または 1 つの版を描いた画像を返す。path は作品のフォルダからの相対パス",
            obj(
                &["project"],
                with(
                    project(),
                    json!({"revision_id": s(""), "width": int("px", 64, 2048), "height": int("px", 64, 2048), "yaw_deg": {"type": "number", "description": "0 で正面 (+Z 側)、90 で +X 側から見る"}, "pitch_deg": {"type": "number", "minimum": -89, "maximum": 89}, "wireframe": {"type": "boolean"}}),
                ),
            ),
            |k, v| {
                let a: PreviewArg = args(v)?;
                let (value, png) = k.preview(
                    &k.open_project(&a.project)?,
                    a.revision_id.as_deref(),
                    Shot { width: a.width, height: a.height, yaw_deg: a.yaw_deg, pitch_deg: a.pitch_deg, wireframe: a.wireframe },
                )?;
                Ok(Output { value, png: Some(png) })
            },
        ),
        t(
            "review_export",
            false,
            "スマホ (iPhone) で見るレビュー用の HTML を 1 つ書き出す。指で回せる 3D、Cycles で全周を撮った画像、2 つの版の比較、寸法、コメント欄が入る。書き出すだけで送信はしない。人に頼まれたら、この処理の id を review_share に渡して届ける。未設定なら、path のファイルを非公開の場所 (非公開のアーティファクトなど) に置いて https のリンクを渡す。原本と依頼文は入らない",
            obj(
                &["project", "revision_ids"],
                with(
                    with(project(), with(request(), wait())),
                    json!({"revision_ids": {"type": "array", "minItems": 1, "maxItems": 2, "items": {"type": "string"}, "description": "見せる版。2 つなら切り替えて比べられる"},
                        "frames": int("全周を撮る枚数。0 なら撮らず Blender も使わない。1 は不可。既定 36", 0, 72), "width": int("px。既定 1206", 256, 2048), "height": int("px。既定 1800", 256, 2048),
                        "samples": int("既定 64", 1, 512), "pitch_deg": {"type": "number", "minimum": -80, "maximum": 80}}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let j = k.export_review(&store, args(v)?, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "review_import",
            false,
            "人がスマホの「返事をコピー」で得た文字を受け取り、レビューとして残す。作品は変わらない。判定が revise なら、コメントを読んで新しい版を作る",
            obj(&["project", "reply"], with(project(), json!({"reply": s("貼り付けられた文字をそのまま。前後の文が混ざっていてもよい")}))),
            |k, v| {
                let a: ReplyArg = args(v)?;
                Ok(json!(k.import_review(&k.open_project(&a.project)?, &a.reply)?).into())
            },
        ),
        t(
            "review_list",
            true,
            "受け取ったレビューの一覧。コメントは人の意見で、位置はモデルの座標 (m)。スマホから送られた返事は、先に review_receive で受け取る",
            obj(&["project"], project()),
            |k, v| {
                let a: ProjectArg = args(v)?;
                Ok(json!({"reviews": k.open_project(&a.project)?.reviews()?}).into())
            },
        ),
        t(
            "review_share",
            false,
            "完了した review_export を、人が設定した自分用の預かり先へ送り、登録済みのスマホで開ける https のリンクを返す。人に頼まれたときだけ使う。人が PC の画面で送信を許可していなければ not_allowed になるので、そのときは人に頼む。同じ job_id と request_id なら何度送っても 1 つ",
            obj(
                &["project", "job_id"],
                with(
                    with(project(), request()),
                    json!({"job_id": s("完了した review_export の処理の id"), "expires_days": int("見られる日数。既定 7", 1, 30)}),
                ),
            ),
            |k, v| {
                let a: ShareArg = args(v)?;
                Ok(k.share_review(&k.open_project(&a.project)?, &a.job_id, a.expires_days, a.request_id.as_deref())?.into())
            },
        ),
        t(
            "shelf_send",
            false,
            "人が PC の画面で決めた決定版を、スマホの棚へ送る。job_id は、その版を先頭にした、完了した review_export の処理の id。人に頼まれたときだけ使う。決定版を決める・外す・棚から外すことは人だけができ、ツールは無い。決定版は scene_inspect の finals で分かる。送信が許可されていなければ not_allowed、決定版でなければ not_final",
            obj(&["project", "job_id"], with(with(project(), request()), json!({"job_id": s("完了した review_export の処理の id")}))),
            |k, v| {
                let a: ShelfArg = args(v)?;
                Ok(k.send_to_shelf(&k.open_project(&a.project)?, &a.job_id, a.request_id.as_deref())?.into())
            },
        ),
        t(
            "review_shares",
            true,
            "スマホの棚にある決定版 (shelf) と、預かり先にあるレビュー (リンク・期限・状態)、登録済みの端末、まだ受け取っていない返事の数",
            obj(&[], json!({})),
            |k, v| {
                let _: NoArg = args(v)?;
                Ok(k.relay_state()?.into())
            },
        ),
        t(
            "review_revoke",
            false,
            "預けたレビューを取り消す。スマホから見られなくなる。PC の作品と、受け取り済みの返事は変わらない",
            obj(&["share_id"], json!({"share_id": s("review_share か review_shares の share_id")})),
            |k, v| {
                let a: RevokeArg = args(v)?;
                k.revoke_share(&a.share_id)?;
                Ok(json!({"share_id": a.share_id, "state": "revoked"}).into())
            },
        ),
        t(
            "review_receive",
            false,
            "スマホから送られた返事を受け取り、対象の版がある作品に残す。作品は変わらない。受け取れなかったものは waiting に理由が出る",
            obj(&[], json!({})),
            |k, v| {
                let _: NoArg = args(v)?;
                Ok(k.receive_replies(&[])?.into())
            },
        ),
    ]
}

pub fn call(kai: &Kai, name: &str, arguments: Value) -> Result<Output> {
    let tool =
        all().into_iter().find(|t| t.name == name).ok_or_else(|| KaiError::new("unknown_tool", format!("ツール {name} はありません")))?;
    (tool.run)(kai, if arguments.is_null() { json!({}) } else { arguments })
}

pub fn markdown() -> String {
    let mut o = String::from(
        "# MCP ツール\n\n`cargo xtask cargo run -p kai-cli -- tools --markdown` が生成する。手で直さない。\n\n`kai-cli call <ツール> '<JSON>'` でも同じものを呼べる。\n",
    );
    for t in all() {
        o += &format!(
            "\n## {}\n\n{}{}\n\n```json\n{}\n```\n",
            t.name,
            t.description,
            if t.read_only { " (読み取りのみ)" } else { "" },
            serde_json::to_string_pretty(&t.schema).expect("json")
        );
    }
    o
}

pub(crate) fn created(store: &crate::Store, c: Created) -> Result<Output> {
    let rev = store.revision(&c.revision_id)?;
    let mut v = json!(c);
    v["revision"] = rev_summary(&rev);
    v["checks"] = json!(rev.checks);
    Ok(v.into())
}

fn patch_transform(mut t: Transform, loc: Option<[f32; 3]>, rot: Option<[f32; 3]>, scale: Option<[f32; 3]>) -> Transform {
    if let Some(v) = loc {
        t.translation = v;
    }
    if let Some(v) = rot {
        t.set_euler_deg(v);
    }
    if let Some(v) = scale {
        t.scale = v;
    }
    t
}

/// 待ち時間と依頼 ID は依頼の中身ではないので、内容の比較に入れない。
pub(crate) fn take_job(v: &mut Value) -> Result<(Duration, Option<String>)> {
    let o = v.as_object_mut().ok_or_else(|| KaiError::invalid("引数はオブジェクトで渡してください"))?;
    let wait = match o.remove("wait_seconds") {
        None | Some(Value::Null) => 0,
        Some(w) => w.as_u64().ok_or_else(|| KaiError::invalid("wait_seconds は 0 以上の整数です"))?.min(MAX_WAIT),
    };
    let id = match o.remove("request_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.is_empty() && s.len() <= 200 => Some(s),
        _ => return Err(KaiError::invalid("request_id は 200 文字以内の文字列です")),
    };
    Ok((Duration::from_secs(wait), id))
}

pub(crate) fn take_project(k: &Kai, v: &mut Value) -> Result<crate::Store> {
    match v.as_object_mut().and_then(|o| o.remove("project")) {
        Some(Value::String(p)) => k.open_project(&p),
        _ => Err(KaiError::invalid("project が必要です")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectArg {
    project: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BaseArg {
    project: String,
    base_generation: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateArg {
    project: String,
    request_id: Option<String>,
    name: String,
    primitive: Primitive,
    #[serde(default)]
    material: Material,
    location: Option<[f32; 3]>,
    rotation_deg: Option<[f32; 3]>,
    scale: Option<[f32; 3]>,
    note: Option<String>,
    prompt: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviseArg {
    project: String,
    request_id: Option<String>,
    base_generation: u64,
    asset_id: String,
    primitive: Primitive,
    material: Option<Material>,
    note: Option<String>,
    prompt: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyArg {
    time: f32,
    location: [f32; 3],
    rotation_deg: Option<[f32; 3]>,
    scale: Option<[f32; 3]>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeArg {
    project: String,
    request_id: Option<String>,
    base_generation: u64,
    node_id: String,
    name: Option<String>,
    location: Option<[f32; 3]>,
    rotation_deg: Option<[f32; 3]>,
    scale: Option<[f32; 3]>,
    material: Option<Material>,
    #[serde(default)]
    clear_material: bool,
    visible: Option<bool>,
    parent: Option<String>,
    #[serde(default)]
    clear_parent: bool,
    keyframes: Option<Vec<KeyArg>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveArg {
    project: String,
    request_id: Option<String>,
    base_generation: u64,
    node_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportArg {
    project: String,
    file: String,
    revision_id: Option<String>,
    role: Option<FileRole>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevArg {
    project: String,
    revision_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetArg {
    project: String,
    asset_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareArg {
    project: String,
    a: String,
    b: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivateArg {
    project: String,
    request_id: Option<String>,
    base_generation: u64,
    asset_id: String,
    revision_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JobArg {
    project: String,
    job_id: Option<String>,
    #[serde(default)]
    wait_seconds: u64,
    #[serde(default)]
    include_log: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewsArg {
    project: String,
    revision_id: String,
    side: Option<u32>,
    #[serde(default)]
    wireframe: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewArg {
    project: String,
    revision_id: Option<String>,
    #[serde(default = "pw")]
    width: u32,
    #[serde(default = "ph")]
    height: u32,
    #[serde(default = "yaw")]
    yaw_deg: f32,
    #[serde(default = "pitch")]
    pitch_deg: f32,
    #[serde(default)]
    wireframe: bool,
}
fn pw() -> u32 {
    960
}
fn ph() -> u32 {
    600
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArg {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareArg {
    project: String,
    job_id: String,
    #[serde(default = "week")]
    expires_days: u32,
    request_id: Option<String>,
}
pub fn week() -> u32 {
    7
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShelfArg {
    project: String,
    job_id: String,
    request_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeArg {
    share_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyArg {
    project: String,
    reply: String,
}
