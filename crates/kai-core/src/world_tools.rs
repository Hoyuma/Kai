//! 世界を作り、直し、見るためのツール。

use crate::KaiError;
use crate::movie::MovieParams;
use crate::service::JobOptions;
use crate::tools::*;
use crate::world::{CaptureParams, WorldOp, WorldRenderParams};
use serde::Deserialize;
use serde_json::{Value, json};

fn num(d: &str, lo: f64, hi: f64) -> Value {
    json!({"type": "number", "minimum": lo, "maximum": hi, "description": d})
}
fn flag(d: &str) -> Value {
    json!({"type": "boolean", "description": d})
}
fn pair(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": d})
}
fn color(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "number", "minimum": 0, "maximum": 1}, "minItems": 3, "maxItems": 3, "description": d})
}
fn world() -> Value {
    json!({"world_id": s("世界の ID (world_list で確認)")})
}
fn world_base() -> Value {
    json!({"base_generation": {"type": "integer", "minimum": 0, "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる"}})
}
fn op(name: &str, need: &[&str], props: Value) -> Value {
    let mut all = vec!["op"];
    all.extend(need);
    obj(&all, with(json!({"op": {"const": name}}), props))
}

const CLIP_REQUIRED: &[&str] = &["node_id", "revision_id", "animation", "source_node", "seconds"];
fn clip_fields() -> Value {
    json!({"node_id":s("適用先の配置 ID"),"revision_id":s("元の GLB の版 ID"),"animation":int("アニメーション番号",0,u32::MAX),"source_node":int("元のノード番号",0,u32::MAX),
 "seconds":num("全体の長さ",0.1,3600.),"start":num("開始秒",0.,86400.),"repeats":int("閉じた列の繰り返し回数",1,120),
 "axis_deg":{"type":"array","minItems":3,"maxItems":3,"items":num("XYZ 軸の合わせ方、度",-360.,360.)},"overlay":flag("既存のキーに重ねる場合だけ true")})
}

fn motion_fields() -> Value {
    json!({"node_id":s("配置の ID"),"clip":{"enum":["flap","sweep","sway","reuse"],"description":"羽ばたき・尾振り・風揺れ・別の部位から相対回転を転用"},
        "seconds":num("全体の秒数",0.1,3600.), "start":num("開始秒",0.,86400.),
        "degrees":num("角度。負で反転、0 不可。reuse では省略",-120.,120.), "cycles":int("回数。reuse では省略",1,120),
        "source_id":s("reuse のときだけ。元の配置 ID。ローカル軸が合うことを確認する"),
        "overlay":flag("既存の動きに重ねる場合だけ true。隣接区間の補間も変わりうる")})
}

fn terrain() -> Value {
    let unit = |d: &str| num(d, 0.0, 1.0);
    obj(
        &["size_m", "relief"],
        json!({
            "generator": int("計算の版。既定1。平地・斜面で2は外側にも粒の法線を使用", 1, 2), "seed": {"type": "integer", "minimum": 0}, "size_m": num("1 辺 m。中心は原点", 10.0, 20000.0),
            "cells": int("1 辺の区切り。偶数。既定 512", 16, 1024), "focus": num("中心の細かさ。1 で等間隔、小さいほど中心に集める。既定 0.15", 0.05, 1.0),
            "relief": {"oneOf": [
                obj(&["kind"], json!({"kind": {"const": "flat"}})),
                obj(&["kind", "grade_percent", "direction_deg"], json!({"kind": {"const": "slope"}, "grade_percent": num("勾配 %", -200.0, 200.0), "direction_deg": num("登る向き。0 が +Z、90 が +X", -360.0, 360.0)})),
                obj(&["kind", "height_m", "feature_m", "valley_m", "rolling_m"], json!({"kind": {"const": "mountains"}, "height_m": num("山の高さの目安", 0.0, 6000.0), "feature_m": num("山 1 つの広さ", 10.0, 20000.0), "valley_m": num("道から山の裾まで", 0.0, 10000.0), "rolling_m": num("谷の中のなだらかな起伏", 0.0, 200.0)})),
                obj(&["kind", "resource", "low_m", "high_m"], json!({"kind": {"const": "height_map"}, "resource": s("world_resource_import が返した名前"), "low_m": {"type": "number"}, "high_m": {"type": "number"}})),
            ]},
            "surface": obj(&[], json!({"snow": unit("雪の量"), "snow_line_m": {"type": "number", "description": "これより高いと雪が増える"}, "rock_slope_deg": num("岩が出始める傾き", 0.0, 90.0), "soil": color("線形 RGB"), "rock": color("線形 RGB"), "snow_color": color("線形 RGB")})),
        }),
    )
}

fn rules() -> Value {
    obj(
        &["size", "spacing_m"],
        json!({
            "seed": {"type": "integer", "minimum": 0}, "center": pair("[x, z] m"), "size": pair("[x, z] の広さ m"), "spacing_m": num("隣との最短の間隔", 0.05, 1000.0),
            "max_count": int("既定 5000", 1, 20000), "slope_deg": pair("置く傾きの範囲。既定 [0, 35]"), "height_m": pair("置く標高の範囲"), "road_distance_m": pair("舗装の端からの距離の範囲。既定 [3, 100000]"),
            "clump": num("0 で一様、1 で群れになる", 0.0, 1.0), "scale": pair("拡大率の範囲。既定 [0.8, 1.2]"), "align": num("0 で真上、1 で斜面に垂直", 0.0, 1.0), "sink_m": num("埋める深さ", -100.0, 100.0),
            "along_road": obj(&["offset_m", "side"], json!({"road": int("道路の番号 (0 から)", 0, 15), "offset_m": num("舗装の端から外へ", -100.0, 100.0), "side": {"enum": ["left", "right", "both"]}})),
        }),
    )
}

fn contact_fields() -> Value {
    json!({"node_id":s("対象の配置"),"start":num("開始秒",0.,86400.),"end":num("終了秒",0.,86400.),"fps":{"enum":crate::movie::FPS},"plane_y_m":num("原点での面の高さ m",-10000.,10000.),"slope_x":num("X の勾配。25% は 0.25。既定0",-2.,2.),"slope_z":num("Z の勾配。既定0",-2.,2.)})
}
fn operations() -> Value {
    let place = json!({"location": vec3("m。snap を使うなら y は地面からの高さ"), "rotation_deg": vec3("内在的 XYZ。度"), "scale": vec3("拡大率"),
        "snap": {"enum": ["ground", "align"], "description": "ground = 一番低い所を地面に合わせる。align = さらに地面の傾きに合わせる"}, "parent": s("まとまりの配置 ID")});
    let key = |extra: Value| {
        json!({"type": "array", "maxItems": 10000, "items": obj(&["time", "location"], with(json!({"time": {"type": "number", "description": "秒"}, "location": vec3("m"), "rotation_deg": vec3("度"),
        "ease": {"enum": ["linear", "smooth", "smooth_stop"], "description": "次のキーまでの進み方。既定は linear。smooth は滑らかな出入りで、続く smooth の間では止まらない。smooth_stop は、このキーでいったん止まってから滑らかに出る"}}), extra))})
    };
    let mut environment = json!({
        "sun_elevation_deg": num("太陽の高度", -10.0, 90.0), "sun_azimuth_deg": num("0 が +Z (南)、90 が +X (東)", -360.0, 360.0),
        "time": obj(&["latitude_deg", "day_of_year", "hour"], json!({"latitude_deg": num("", -90.0, 90.0), "day_of_year": int("", 1, 366), "hour": num("太陽時。12 が南中", 0.0, 24.0)})),
        "sun_intensity": num("実際の太陽を 1 とする倍率", 0.0, 1000.0), "sky_intensity": num("空の倍率", 0.0, 1000.0), "aerosol": num("塵の量。1 が澄んだ大気", 0.0, 20.0), "altitude_m": num("標高", 0.0, 8000.0),
        "ground_albedo": color("地平線の下の地面の反射率"),
        "hdri": obj(&["resource", "mode"], json!({"resource": s("world_resource_import が返した名前"), "mode": {"enum": ["lighting", "backdrop"], "description": "lighting = 照明と反射に使う。backdrop = 背景に見えるだけ"}, "rotation_deg": {"type": "number"}, "intensity": num("", 0.0, 1000.0)})),
        "haze": obj(&["visibility_km"], json!({"visibility_km": num("見通せる距離", 0.05, 1000.0), "height_m": num("霞の高さ", 1.0, 20000.0)})),
        "exposure_ev": num("2 の累乗の露出。昼の空の下で 1 前後", -16.0, 24.0),
    });
    for k in ["time", "hdri", "haze"] {
        environment[k] = json!({"anyOf": [environment[k], {"type": "null"}], "description": "null で外す"});
    }
    json!({"type": "array", "minItems": 1, "maxItems": 200, "description": "上から順に適用する。1 つでも失敗すれば、何も変わらない", "items": {"oneOf": [
        op("rename", &["name"], json!({"name": s("世界の名前")})),
        op("place", &["asset_id"], with(place.clone(), json!({"asset_id": s("置くモデル"), "revision_id": s("固定する版。省くと、造形でいま使っている版"), "name": s("")}))),
        op("group", &["name"], json!({"name": s(""), "location": vec3("m"), "children": {"type": "array", "items": {"type": "string"}}})),
        op("update", &["node_id"], with(place, json!({"node_id": s(""), "name": s(""), "visible": {"type": "boolean"}, "clear_parent": {"type": "boolean"}, "revision_id": s("置いたモデルの版を替える"),
            "materials": {"type": "array", "maxItems": 256, "items": material(), "description": "名前の合う材質だけを差し替える。全体を置き換え、空なら元に戻す"}, "keyframes": key(json!({"scale": vec3("拡大率")}))}))),
        op("duplicate", &["node_id"], json!({"node_id": s(""), "offset": vec3("m")})),
        op("remove", &["id"], json!({"id": s("配置・道路・散布・ライト・カメラの ID。モデルと履歴は消えない")})),
        op("set_terrain", &["terrain"], json!({"terrain": terrain()})),
        op("clear_terrain", &[], json!({})),
        op("set_road", &["name", "road"], json!({"id": s("直すときだけ"), "name": s(""), "road": obj(&["points"], json!({"points": {"type": "array", "minItems": 2, "maxItems": 200, "items": pair("[x, z] m"), "description": "中心線が通る点"},
            "width_m": num("既定 7", 1.0, 60.0), "shoulder_m": num("元の地形に戻るまで。既定 12", 0.5, 200.0), "snow": num("残る雪", 0.0, 1.0), "markings": flag("白線")}))})),
        op("set_scatter", &["name", "asset_id", "rules"], json!({"id": s("直すときだけ"), "name": s(""), "asset_id": s(""), "revision_id": s("省くと、新しい散布ではいまの版、直すときは固定済みの版"), "visible": {"type": "boolean"}, "rules": rules()})),
        op("set_environment", &["environment"], json!({"environment": obj(&[], environment)})),
        op("set_light", &["light"], json!({"light": obj(&["name", "kind", "location", "power_w"], json!({"id": s("直すときだけ"), "name": s(""), "kind": {"enum": ["point", "spot"]}, "location": vec3("m"), "direction": vec3("スポットの向き"),
            "color": color("線形 RGB"), "power_w": num("放射束 W (Blender と同じ)。表示中で光を出す先頭 8 灯が影を落とす", 0.0, 1.0e9), "cone_deg": num("スポットの全角", 1.0, 179.0), "visible": {"type": "boolean"}}))})),
        op("set_camera", &["name", "location"], json!({"id": s("直すときだけ"), "name": s(""), "location": vec3("m"), "rotation_deg": vec3("度。向きは look_at でも指定できる"), "look_at": vec3("見る点 m"),
            "focal_length_mm": num("既定 35", 1.0, 2000.0), "sensor_height_mm": num("既定 24", 1.0, 200.0), "near_m": num("既定 0.1", 0.001, 100.0), "exposure_ev": num("省くと環境の露出", -16.0, 24.0), "keyframes": key(json!({"look_at": vec3("見る点 m")}))})),
        op("use_camera", &["camera_id"], json!({"camera_id": s("")})),
        op("simulate_body",&["node_id","seconds","velocity_m_s","mass_kg","drag_kg_s","friction","restitution","particles","seed","preset"],json!({
            "node_id":s("親子とキーのない配置を地形上で並進。単独操作で時刻0から240Hz。回転固定"),"seconds":num("秒",0.1,10.),
            "velocity_m_s":vec3("初速 XYZ 各 ±100 m/s"),"mass_kg":num("質量 kg",0.01,10000.),"drag_kg_s":num("線形抵抗 kg/s",0.,100.),
            "friction":num("摩擦係数",0.,2.),"restitution":num("反発係数",0.,1.),"particles":int("最初の接触での飛散数",0,128),
            "seed":int("固定乱数",0,u32::MAX),"preset":{"enum":["snow","powder","sand","soil"]}
        })),
        op("set_weather",&["wind_m_s","gravity_m_s2","temperature_c","snowfall","seed"],json!({
        "wind_m_s":vec3("世界風 XYZ 各 ±30 m/s"),"gravity_m_s2":num("重力 m/s²",0.1,30.),"temperature_c":num("気温 °C 記録のみ",-100.,100.),"snowfall":int("原点周辺の降雪。0で停止",0,256),"seed":int("固定乱数",0,u32::MAX)})),
        op("set_usage",&["node_id","role","partial","baked_light"],json!({"node_id":s("配置 ID"),"role":{"enum":["solid","backdrop","foliage"],"description":"接触可・遠景・風揺れ専用"},"partial":flag("未観測部分あり"),"baked_light":flag("照明焼込済み")})),
        op("clear_impacts",&[],json!({})),
        op("bake_contact",&["node_id","start","end","fps","plane_y_m","pin","preset","radius_m","depth_m","particles","seed"],with(contact_fields(),json!({
            "pin":flag("単独操作。接触区間を拘束しキーを置換。計測・ベイクは600コマまで"),"preset":{"enum":["snow","powder","sand","soil"]},
            "depth_m":num("押し込み m。0で変形なし",0.,0.2),"radius_m":num("跡の半径 m",0.02,2.),
            "particles":int("飛散数。跡と飛散には同じ傾きの地形が必要",0,128),"seed":int("固定乱数",0,u32::MAX),"wind_m_s":vec3("世界風に足す局所風 各 ±30 m/s。既定0")
        }))),
        op("apply_clip",CLIP_REQUIRED,clip_fields()),
        op("apply_motion", &["node_id","clip","seconds"], motion_fields()),
        op("move_camera", &["camera_id", "kind", "amount", "seconds"], json!({"camera_id": s(""), "kind": {"enum": ["dolly", "orbit", "truck"], "description": "寄る・回り込む・横に流す。直せるキーとして入り、重なる区間のキーを置き換える"},
            "amount": {"type": "number", "description": "dolly は進む m、orbit は度 (正なら真上から見て反時計回り)、truck は右へ m。負なら逆"}, "start": num("始まる時刻 (秒)。既定 0", 0.0, 80000.0), "seconds": num("動きの長さ", 0.1, 3600.0),
            "look_at": vec3("寄る先・回る中心 m。省くと、dolly は正面、orbit は画面の中央に見える物か地面"), "ease": {"enum": ["smooth", "linear"], "description": "既定は smooth"}})),
    ]}})
}

pub(crate) fn all() -> Vec<Tool> {
    let t = |name, read_only, description, schema, run| Tool { name, description, read_only, schema, run };
    let size = json!({"width": int("px", 64, 4096), "height": int("px", 64, 4096), "time": num("動きの時刻 (秒)", 0.0, 86400.0)});
    let window = with(
        with(project(), world()),
        with(
            world_base(),
            json!({
                "camera_ids":{"type":"array","items":s("本人が指定したカメラ ID"),"uniqueItems":true,"minItems":1,"maxItems":crate::window::MAX_PLACES},
                "device_id":{"type":"string","pattern":"^dev_[0-9a-f]{32}$","description":"本人の受信端末 ID"}
            }),
        ),
    );
    let lens = obj(
        &["f_stop", "focus_distance_m"],
        json!({
            "f_stop": num("絞り値。小さいほどぼけが強い", 0.5, 64.0),
            "focus_distance_m": num("光軸に沿った合焦距離 m。近面と焦点距離より遠く", 0.001, 100000.0),
            "aperture_blades": {"type": "integer", "enum": [0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], "description": "絞り羽根の枚数。0 または省略で円形"}
        }),
    );
    vec![
        t(
            "world_window_plan",
            true,
            "通信せずに窓の対象を固定。本人が指定した端末と視点だけを指定し、本人に ticket と照合用の target を提示。scope は PC 内に留める。本人がその端末で内容を確認して依頼するまで送れない",
            obj(&["project", "world_id", "base_generation", "camera_ids", "device_id"], window.clone()),
            |k, mut v| {
                let store = take_project(k, &mut v)?;
                Ok(k.plan_window(&store, &args(v)?)?.into())
            },
        ),
        t(
            "world_window_send",
            false,
            "本人が明示依頼し、指定端末で確認して発行した未使用の番号がある場合に限り、その端末に指定した窓だけを送る。PC の AI 送信許可も必要。代理操作・独断の送信・再送は禁止。棚や他端末への追加、原本・動画送信は不可",
            obj(
                &["project", "world_id", "base_generation", "camera_ids", "device_id", "ticket", "grant_id"],
                with(
                    window,
                    json!({
                        "ticket":s("world_window_plan の依頼文そのまま"),
                        "grant_id":{"type":"string","pattern":"^win_[0-9a-f]{32}$","description":"本人の端末で発行した一回の依頼番号"}
                    }),
                ),
            ),
            |k, mut v| {
                let store = take_project(k, &mut v)?;
                let mut take = |key: &str| {
                    v.as_object_mut()
                        .and_then(|o| o.remove(key))
                        .ok_or_else(|| KaiError::invalid(format!("{key} が必要です")))
                        .and_then(args::<String>)
                };
                let ticket = take("ticket")?;
                let id = take("grant_id")?;
                Ok(k.send_requested_window(&store, &args(v)?, &ticket, &id)?.into())
            },
        ),
        t(
            "world_create",
            false,
            "作品の中に、新しい世界 (モデルを並べ、地形・空・光・カメラを持つシーン) を作る。造形のモデルと履歴は変わらない",
            obj(&["project", "name"], with(with(project(), request()), json!({"name": s("世界の名前")}))),
            |k, v| {
                let payload = v.to_string();
                let a: CreateWorld = args(v)?;
                let store = k.open_project(&a.project)?;
                let edit = k.edit_with(&format!("世界「{}」を作成", a.name), None, a.request_id, payload);
                let made = k.create_world(&store, &edit, &a.name)?;
                Ok(k.inspect_world(&store, &made.world_id)?.into())
            },
        ),
        t("world_list", true, "作品の中の世界の一覧", obj(&["project"], project()), |k, v| {
            let a: ProjectOnly = args(v)?;
            Ok(json!({"worlds": k.list_worlds(&k.open_project(&a.project)?)?}).into())
        }),
        t(
            "world_inspect",
            true,
            "世界の配置・固定している版・地面との隙間・地形・道路・散布・光・カメラと、編集に必要な generation。設定済みなら weather・usage・impacts・bodies と、include_keyframes で動きのキーも返す",
            obj(
                &["project", "world_id"],
                with(
                    with(project(), world()),
                    json!({"include_keyframes": flag("動きのキーを motions に ID ごとに返す。動きを直す前に読む")}),
                ),
            ),
            |k, mut v| {
                let keys = v.as_object_mut().and_then(|o| o.remove("include_keyframes"));
                let keys: bool = keys.map_or(Ok(false), args)?;
                let a: WorldArg = args(v)?;
                let store = k.open_project(&a.project)?;
                Ok(k.inspect_world_with_keys(&store, &a.world_id, keys)?.into())
            },
        ),
        t(
            "world_contact",
            true,
            "選んだ固定版の配置と指定平面（既定は水平）を動画のコマごとに検査。最低点が面の上下1 mm以内なら接触。drift_m は同一頂点の連続接触中の最大面内変位、測れなければ null。時刻は秒。地形と子部品を含まない",
            obj(
                &["project", "world_id", "base_generation", "node_id", "start", "end", "fps", "plane_y_m"],
                with(
                    with(with(project(), world()), world_base()),
                    with(
                        contact_fields(),
                        json!({"trace":flag("時刻・隙間・最下点・最大変位の列。跡のある地形内では最下点と変形格子の鉛直差 surface_gap_y_m も返す。600コマまで")}),
                    ),
                ),
            ),
            |k, mut v| {
                let project: String = args(v.as_object_mut().and_then(|o| o.remove("project")).unwrap_or(Value::Null))?;
                let params: crate::motion::Contact = args(v)?;
                Ok(json!(k.world_contact(&k.open_project(&project)?, &params)?).into())
            },
        ),
        t(
            "world_clips",
            true,
            "取り込んだ GLB の版から LINEAR のローカル回転を探す。preview で別の部位に試算。同じ引数と返された世代で world_edit の apply_clip に渡す。スキンや位置は移さない",
            obj(
                &["project", "world_id", "revision_id"],
                with(with(project(), world()), json!({"revision_id":s("元の GLB の版 ID"),"preview":obj(CLIP_REQUIRED,clip_fields())})),
            ),
            |k, v| {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Query {
                    project: String,
                    world_id: String,
                    revision_id: String,
                    preview: Option<crate::motion::Transfer>,
                }
                let q: Query = args(v)?;
                let store = k.open_project(&q.project)?;
                let (at, state) = crate::Kai::shot_world(&store, &q.world_id)?;
                let library = k.clip_library(&store, &q.revision_id)?;
                let mut out = library.catalog();
                out["generation"] = json!(at.generation);
                if let Some(t) = q.preview {
                    out["preview"] = library.preview(&state, &t)?;
                }
                Ok(out.into())
            },
        ),
        t(
            "world_motion",
            true,
            "部位の動きと転用元を探す。preview で変更後の区間を試算。返った世代で world_edit の apply_motion に同じ指定を渡す。複数操作は順に適用する",
            obj(
                &["project", "world_id"],
                with(with(project(), world()), json!({"preview":obj(&["node_id","clip","seconds"],motion_fields())})),
            ),
            |k, mut v| {
                let m: Option<crate::motion::Motion> = v.as_object_mut().and_then(|o| o.remove("preview")).map(args).transpose()?;
                let a: WorldArg = args(v)?;
                let (at, state) = crate::Kai::shot_world(&k.open_project(&a.project)?, &a.world_id)?;
                let mut out = crate::motion::catalog(&state);
                out["generation"] = json!(at.generation);
                if let Some(m) = m {
                    out["preview"] = m.preview(&state)?;
                }
                Ok(out.into())
            },
        ),
        t(
            "world_edit",
            false,
            "世界を直す。操作の列をまとめて適用し、1 つでも失敗すれば何も変わらない。列全体が 1 回の取り消しで戻る。結果の ids は、操作ごとの対象の ID",
            obj(
                &["project", "world_id", "base_generation", "operations"],
                with(
                    with(project(), world()),
                    with(with(request(), world_base()), json!({"label": s("履歴に残す説明"), "operations": operations()})),
                ),
            ),
            |k, v| {
                let payload = v.to_string();
                let a: EditWorld = args(v)?;
                let store = k.open_project(&a.project)?;
                let label = a.label.unwrap_or_else(|| format!("世界を編集 ({} 件)", a.operations.len()));
                let edit = k.edit_with(&label, Some(a.base_generation), a.request_id, payload);
                Ok(json!(k.edit_world(&store, &edit, &a.world_id, &a.operations)?).into())
            },
        ),
        t(
            "world_undo",
            false,
            "この世界の直前の編集を取り消す。ほかの世界と造形は変わらない",
            obj(&["project", "world_id", "base_generation"], with(with(project(), world()), world_base())),
            |k, v| {
                let a: StepWorld = args(v)?;
                Ok(json!({"generation": k.step_world(&k.open_project(&a.project)?, &a.world_id, Some(a.base_generation), false)?}).into())
            },
        ),
        t(
            "world_redo",
            false,
            "取り消したこの世界の編集をやり直す",
            obj(&["project", "world_id", "base_generation"], with(with(project(), world()), world_base())),
            |k, v| {
                let a: StepWorld = args(v)?;
                Ok(json!({"generation": k.step_world(&k.open_project(&a.project)?, &a.world_id, Some(a.base_generation), true)?}).into())
            },
        ),
        t(
            "world_probe",
            true,
            "地面の高さ・傾き・法線・乗っている道路を、指定した点で調べる",
            obj(
                &["project", "world_id", "points"],
                with(
                    with(project(), world()),
                    json!({"points": {"type": "array", "minItems": 1, "maxItems": 1000, "items": pair("[x, z] m")}}),
                ),
            ),
            |k, v| {
                let a: ProbeWorld = args(v)?;
                Ok(k.probe_world(&k.open_project(&a.project)?, &a.world_id, &a.points)?.into())
            },
        ),
        t(
            "world_capture",
            true,
            "界のレンダラーで世界を描いた画像を返す。camera_id が無ければ使用中のカメラ。eye と look_at で、カメラを置かずに見ることもできる",
            obj(
                &["project", "world_id"],
                with(
                    with(project(), world()),
                    with(
                        with(size.clone(), world_base()),
                        json!({"camera_id": s(""), "eye": vec3("見る位置 m"), "look_at": vec3("見る点 m"), "quality": {"enum": ["draft", "standard", "high"]}}),
                    ),
                ),
            ),
            |k, mut v| {
                let store = take_project(k, &mut v)?;
                let p: CaptureParams = args(v)?;
                let (value, png) = k.capture_world(&store, &p)?;
                Ok(Output { value, png: Some(png) })
            },
        ),
        t(
            "world_plan_shot",
            true,
            "world_inspect で見たカメラと世界の一点で構図を試算。寄りや別角度の候補を横縦画角・画枠内の位置・ぼけ径で選ぶ。遮蔽は world_capture の絵で確認。ピント送りは time ごとの結果 lens を同じ版・カメラ・時刻・サイズの world_render に渡す。シャッターは計画のみ",
            obj(
                &["project", "world_id", "base_generation", "camera_id", "width", "height", "lens", "target_m", "fps", "shutter_deg"],
                with(
                    with(with(project(), world()), with(size.clone(), world_base())),
                    json!({
                        "camera_id":s("撮影カメラ ID"),"lens":lens.clone(),
                        "target_m":{"type":"array","items":num("世界座標 XYZ m",-100000.,100000.),"minItems":3,"maxItems":3},
                        "fps":{"enum":crate::movie::FPS},"shutter_deg":num("シャッター角。180度で1コマの半分",1.,360.),
                        "rack":obj(&["start","end","to_m"],json!({"start":num("開始秒。time 必須",0.,86400.),"end":num("終了秒",0.,86400.),"to_m":num("送り先の合焦距離 m",0.001,100000.)}))
                    }),
                ),
            ),
            |k, mut v| {
                let store = take_project(k, &mut v)?;
                Ok(json!(k.plan_shot(&store, args(v)?)?).into())
            },
        ),
        t(
            "world_render",
            false,
            "世界を Blender の Cycles で描く。lens 指定時はカメラの焦点距離とセンサー高を使い、被写界深度を付けた PNG 1 枚を exports/ へ。絞りと露出は独立。霞は未対応。省略時は界と同条件で比べて 2 枚を derived/ へ置く。時刻を変えて連続撮影する時は毎回同じ base_generation と camera_id を指定",
            obj(
                &["project", "world_id"],
                with(
                    with(with(project(), world()), with(request(), wait())),
                    with(
                        with(size, world_base()),
                        json!({
                            "camera_id": s("省くと使用中のカメラ"), "samples": int("既定 128", 1, 4096),
                            "cpu": flag("Cycles を CPU で動かす。省略時は GPU 優先。比較時の界の描画には GPU が要る"),
                            "lens": lens
                        }),
                    ),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let p: WorldRenderParams = args(v)?;
                if p.head.is_some() {
                    return Err(KaiError::invalid("head は指定できません"));
                }
                let j = k.render_world(&store, p, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "world_movie",
            false,
            "動く世界を、1 本の動画 (MP4) にして exports/ へ書く処理。界のレンダラーで 1 枚ずつ描き、Blender の中の変換でまとめる。Blender が無ければ連番の画像を残す。頼んだときの世界の版を描き、後の編集は入らない。5 秒の 1080p で 20〜30 秒かかるので、job_status で待つ。結果に、枚数・長さ・SHA-256・世界の世代が入る",
            obj(
                &["project", "world_id"],
                with(
                    with(with(project(), world()), with(request(), wait())),
                    json!({"camera_id": s("省くと使用中のカメラ"), "start": num("始まり (秒)。既定 0", 0.0, 86400.0), "end": num("終わり (秒)。省くと動きの終わり。枚数は (終わり − 始まり) × fps で、3,600 枚まで", 0.0, 86400.0),
                        "fps": {"enum": crate::movie::FPS, "description": "既定 30"}, "width": int("偶数。既定 1920", 64, 4096), "height": int("偶数。既定 1080", 64, 4096), "quality": {"enum": ["draft", "standard", "high"], "description": "描く細かさと、動画の圧縮の弱さ"}}),
                ),
            ),
            |k, mut v| {
                let (wait, request_id) = take_job(&mut v)?;
                let store = take_project(k, &mut v)?;
                let p: MovieParams = args(v)?;
                if p.head.is_some() || p.generation.is_some() {
                    return Err(KaiError::invalid("head と generation は指定できません"));
                }
                let j = k.export_movie(&store, p, JobOptions { request_id, retry_of: None })?;
                Ok(job_view(k.wait_job(&store, &j.id, wait)?).into())
            },
        ),
        t(
            "world_unreal_export",
            false,
            "Unreal 用に世代を固定し GLB と台帳を新規出力。動的効果は time を指定した1コマの変形と粒だけ。効果のない sequence はカメラと動く配置を毎コマ記録。Editor の起動・送信はしない。transfer_id は検査に使う",
            obj(
                &["project", "world_id", "base_generation"],
                with(
                    with(with(project(), world()), world_base()),
                    json!({"time": num("秒。sequenceと併用不可", 0.0, 86400.0),"sequence":obj(&["camera_id","start","end","fps"],json!({"camera_id":s("Sequencer の撮影カメラ"),"start":num("開始秒",0.,86400.),"end":num("終了秒",0.,86400.),"fps":{"enum":[24,30,60]}}))}),
                ),
            ),
            |k, v| {
                let a: ExportUnreal = args(v)?;
                Ok(k.export_shot(&k.open_project(&a.project)?, &a.world_id, a.base_generation, a.time, a.sequence.as_ref())?.into())
            },
        ),
        t(
            "world_unreal_inspect",
            true,
            "Unreal 側の result.json と元の世界を照合し、位置・外接箱の差と未照合数、カメラの方向と画角差を返す。作品には反映しない",
            obj(
                &["project", "world_id", "transfer_id"],
                with(with(project(), world()), json!({"transfer_id": s("world_unreal_export で返った ID")})),
            ),
            |k, v| {
                let a: InspectUnreal = args(v)?;
                Ok(k.inspect_unreal(&k.open_project(&a.project)?, &a.world_id, &a.transfer_id)?.into())
            },
        ),
        t(
            "world_export",
            false,
            "世界の形・材質・テクスチャ・カメラを 1 つの GLB にして exports/ へ書く。空と光は入らない。同じ名前があれば上書きせず失敗する",
            obj(&["project", "world_id", "file"], with(with(project(), world()), json!({"file": s("例: world.glb")}))),
            |k, v| {
                let a: ExportWorld = args(v)?;
                Ok(k.export_world(&k.open_project(&a.project)?, &a.world_id, &a.file)?.into())
            },
        ),
        t(
            "world_resource_import",
            false,
            "imports/ に置いた HDRI (.hdr、横縦 2:1) か高さマップ (.png) を、世界で使えるように登録する。返った resource を world_edit に渡す",
            obj(&["project", "path"], with(project(), json!({"path": s("例: imports/sky.hdr")}))),
            |k, v| {
                let a: ImportResource = args(v)?;
                Ok(k.import_resource(&k.open_project(&a.project)?, &a.path)?.into())
            },
        ),
        t(
            "asset_copy",
            false,
            "同じ保存先にある別の作品から、モデルの 1 つの版を原本ごと複製する。元の作品は変わらない。由来と SHA-256 が残る",
            obj(
                &["project", "from_project", "asset_id"],
                with(
                    with(project(), request()),
                    json!({"from_project": s("複製元の作品"), "asset_id": s("複製元のモデル"), "revision_id": s("省くと、複製元でいま使っている版")}),
                ),
            ),
            |k, v| {
                let payload = v.to_string();
                let a: CopyAsset = args(v)?;
                let (store, from) = (k.open_project(&a.project)?, k.open_project(&a.from_project)?);
                let edit = k.edit_with(&format!("「{}」から複製", a.from_project), None, a.request_id, payload);
                let made = k.copy_asset(&store, &edit, &from, &a.asset_id, a.revision_id.as_deref())?;
                created(&store, made)
            },
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectOnly {
    project: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateWorld {
    project: String,
    name: String,
    request_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldArg {
    project: String,
    world_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditWorld {
    project: String,
    world_id: String,
    base_generation: u64,
    request_id: Option<String>,
    label: Option<String>,
    operations: Vec<WorldOp>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepWorld {
    project: String,
    world_id: String,
    base_generation: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeWorld {
    project: String,
    world_id: String,
    points: Vec<[f32; 2]>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportUnreal {
    project: String,
    world_id: String,
    base_generation: u64,
    time: Option<f32>,
    sequence: Option<crate::unreal::Shot>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectUnreal {
    project: String,
    world_id: String,
    transfer_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportWorld {
    project: String,
    world_id: String,
    file: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportResource {
    project: String,
    path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyAsset {
    project: String,
    from_project: String,
    asset_id: String,
    revision_id: Option<String>,
    request_id: Option<String>,
}
