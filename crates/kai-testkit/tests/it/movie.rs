//! カメラの動きと、動画の処理 (契約 §20)。
use crate::{Bench, bench};
use kai_core::job::{Job, JobStatus};
use kai_core::movie::{Sequence, Shot};
use kai_core::world::{WorldImage, WorldRequest};
use kai_core::{Kai, KaiError, PreviewRenderer, PreviewRequest, Result, Store, geom, tools};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 受け取ったカメラの位置を覚え、それを色にした絵を返す。
#[derive(Default)]
struct Film {
    seen: Mutex<Vec<[f32; 3]>>,
    /// 1 枚にかける時間 (ミリ秒)
    slow: u64,
}

impl PreviewRenderer for Film {
    fn render(&self, _: &PreviewRequest) -> Result<Vec<u8>> {
        unreachable!()
    }
    fn render_world(&self, _: &WorldRequest) -> Result<WorldImage> {
        unreachable!()
    }
    fn shader(&self) -> &'static str {
        ""
    }
    fn sequence(&self, s: Sequence) -> Result<()> {
        self.seen.lock().unwrap().clear();
        for i in 0..s.count {
            let (_, view) = (s.next)(i)?;
            let at = view.pose.w_axis.truncate().to_array();
            self.seen.lock().unwrap().push(at);
            std::thread::sleep(Duration::from_millis(self.slow));
            let px = [(at[0] * 20.0) as u8, i as u8, 90, 255].repeat((s.size[0] * s.size[1]) as usize);
            let png = geom::Image::new(s.size[0], s.size[1], px).encode().unwrap().1;
            (s.done)(i, Shot { png, problems: vec![] })?;
        }
        Ok(())
    }
}

fn film(slow: u64) -> (Bench, Arc<Film>, String, String) {
    let mut b = bench();
    let film = Arc::new(Film { slow, ..Default::default() });
    b.kai = b.kai.clone().with_renderer(film.clone());
    let w = call(&b.kai, "world_create", json!({"name": "峠"})).unwrap()["world_id"].as_str().unwrap().to_string();
    let ops = json!([{"op": "set_camera", "name": "横", "location": [0, 2, 8], "look_at": [0, 2, 0], "keyframes": [
        {"time": 0, "location": [0, 2, 8]}, {"time": 1, "location": [10, 2, 8]}]}]);
    let cam = edit(&b.kai, &w, 1, ops).unwrap()["ids"][0].as_str().unwrap().to_string();
    (b, film, w, cam)
}
fn call(k: &Kai, name: &str, mut v: Value) -> Result<Value> {
    v["project"] = json!("試作");
    tools::call(k, name, v).map(|o| o.value)
}
fn edit(k: &Kai, w: &str, g: u64, ops: Value) -> Result<Value> {
    call(k, "world_edit", json!({"world_id": w, "base_generation": g, "operations": ops}))
}
fn ask(k: &Kai, w: &str, more: Value) -> Result<Value> {
    let mut v = json!({"world_id": w, "width": 64, "height": 64, "fps": 24});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    call(k, "world_movie", v)
}
fn done(b: &Bench, j: &Value) -> Job {
    let j = b.kai.wait_job(&b.store, j["id"].as_str().unwrap(), Duration::from_secs(30)).unwrap();
    assert!(j.status.is_done(), "{j:?}");
    j
}
fn exports(b: &Bench) -> Vec<String> {
    let mut v: Vec<_> =
        std::fs::read_dir(b.store.root().join("exports")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
/// 処理のフォルダに、描きかけが残っていないか
fn tidy(b: &Bench, j: &Job) -> bool {
    let dir = b.store.root().join("jobs").join(&j.id);
    !["frames", "movie.mp4", "check-0.png"].iter().any(|f| dir.join(f).exists())
}

// Integrity: INV-022
#[test]
fn a_movie_is_the_requested_version_at_the_requested_times_and_is_made_once() {
    let (b, film, w, cam) = film(0);
    // ほかの処理の順番を待っている間に、カメラを別の場所へ動かす
    let turn = std::fs::File::options().create(true).truncate(false).write(true).open(b.dir.path().join("heavy.lock")).unwrap();
    turn.lock().unwrap();
    let j = ask(&b.kai, &w, json!({"request_id": "a"})).unwrap();
    edit(&b.kai, &w, 2, json!([{"op": "remove", "id": cam}])).unwrap();
    assert_eq!(ask(&b.kai, &w, json!({"request_id": "a"})).unwrap()["id"], j["id"], "編集の後の送り直しでも、同じ処理");
    assert_eq!(ask(&b.kai, &w, json!({"request_id": "a", "fps": 30})).unwrap_err().code, "idempotency_mismatch");
    turn.unlock().unwrap();
    let j = done(&b, &j);
    assert_eq!(j.status, JobStatus::Succeeded, "{j:?}");

    let seen = film.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 24);
    for (i, p) in seen.iter().enumerate() {
        assert!((p[0] - 10.0 * i as f32 / 24.0).abs() < 1e-4 && p[2] == 8.0, "{i}: {p:?}");
    }
    let r = j.result.clone().unwrap();
    assert_eq!((&r["format"], &r["frames"], &r["fps"], &r["seconds"]), (&json!("mp4"), &json!(24), &json!(24), &json!(1.0)));
    assert_eq!((&r["width"], &r["height"], &r["generation"], &r["camera_id"]), (&json!(64), &json!(64), &json!(2), &json!(cam)));
    assert_eq!((&r["conversion"]["frames"], &r["conversion"]["mean"]), (&json!([0, 12, 23]), &json!(0.0)));
    let path = r["path"].as_str().unwrap();
    let bytes = std::fs::read(b.store.root().join(path)).unwrap();
    assert_eq!((&r["sha256"], &r["bytes"]), (&json!(kai_core::store::sha256(&bytes)), &json!(bytes.len())));
    assert_eq!(exports(&b), [path.strip_prefix("exports/").unwrap()], "1 本だけ");
    assert!(tidy(&b, &j));
}

// Integrity: INV-022
#[test]
fn a_movie_that_did_not_finish_leaves_nothing_and_can_be_made_again() {
    let (b, film, w, _) = film(0);
    // 変換の失敗と、枚数の足りない変換
    for (width, code) in [(66, "engine_failed"), (70, "engine_failed")] {
        let j = done(&b, &ask(&b.kai, &w, json!({"width": width})).unwrap());
        assert_eq!((j.status, j.error.as_ref().unwrap().code.as_str()), (JobStatus::Failed, code), "{j:?}");
        assert!(exports(&b).is_empty() && tidy(&b, &j));
        if width == 70 {
            // やり直しは、世界を編集した後でも、頼んだときの版を描く
            edit(&b.kai, &w, 2, json!([{"op": "rename", "name": "別の名前"}])).unwrap();
            let again = done(&b, &json!(b.kai.retry(&b.store, &j.id, None).unwrap()));
            assert_eq!((again.retry_of.as_ref(), &again.params), (Some(&j.id), &j.params));
            assert_eq!(film.seen.lock().unwrap().len(), 24);
        }
    }
    // 変換の途中での中止
    let j = ask(&b.kai, &w, json!({"width": 68})).unwrap();
    let id = j["id"].as_str().unwrap();
    let part = b.store.root().join("jobs").join(id).join("movie.mp4");
    let until = Instant::now() + Duration::from_secs(20);
    while !part.exists() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    b.store.request_cancel(id).unwrap();
    let j = done(&b, &j);
    assert!(j.status == JobStatus::Cancelled && exports(&b).is_empty() && tidy(&b, &j), "{j:?}");
}

#[test]
fn drawing_stops_when_asked_and_tells_how_far_it_got() {
    let (b, _, w, _) = film(60);
    let j = ask(&b.kai, &w, json!({"end": 10})).unwrap();
    let id = j["id"].as_str().unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while !b.store.job(id).is_ok_and(|j| j.message.ends_with("/240 枚") && !j.message.contains(" 0/")) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    b.store.request_cancel(id).unwrap();
    let j = done(&b, &j);
    assert!(j.status == JobStatus::Cancelled && exports(&b).is_empty() && tidy(&b, &j), "{j:?}");
    assert!(j.elapsed_ms.unwrap() < 14_000, "最後まで描いてしまっている");
}

// Integrity: INV-022
#[test]
fn a_movie_whose_owner_died_is_cleaned_up() {
    let (b, _, w, _) = film(0);
    let j = done(&b, &ask(&b.kai, &w, json!({})).unwrap());
    let mut dead = Job { status: JobStatus::Running, finished_at: None, result: None, ..j.clone() };
    dead.id = format!("job_{}", "b".repeat(32));
    let dir = b.store.root().join("jobs").join(&dead.id);
    std::fs::create_dir_all(dir.join("frames")).unwrap();
    for f in ["frames/frame-00000.png", "movie.mp4", "owner.lock"] {
        std::fs::write(dir.join(f), b"half").unwrap();
    }
    std::fs::write(dir.join("job.json"), serde_json::to_vec(&dead).unwrap()).unwrap();
    let all = Store::open(b.store.root()).unwrap().jobs().unwrap();
    assert_eq!(all.iter().find(|j| j.id == dead.id).unwrap().status, JobStatus::Interrupted);
    assert!(tidy(&b, &dead) && dir.join("job.json").exists());
    assert_eq!(exports(&b).len(), 1, "出来上がっているものには触らない");
}

#[test]
fn without_blender_the_pictures_are_kept_in_order() {
    let (mut b, _, w, _) = film(0);
    b.kai = b.kai.clone().with_blender(Err(KaiError::new("disabled", "Blender がありません")));
    let j = done(&b, &ask(&b.kai, &w, json!({"end": 0.5})).unwrap());
    assert_eq!(j.status, JobStatus::Succeeded, "{j:?}");
    assert!(j.warnings.iter().any(|w| w.contains("連番の画像 (12 枚)")), "{:?}", j.warnings);
    let r = j.result.clone().unwrap();
    assert_eq!((&r["format"], &r["frames"], &r["conversion"]), (&json!("png_sequence"), &json!(12), &Value::Null));
    let first = b.store.root().join(r["path"].as_str().unwrap());
    let dir = first.parent().unwrap();
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 12);
    for i in 0..12u32 {
        let img = geom::Image::decode(&std::fs::read(dir.join(format!("frame-{i:05}.png"))).unwrap(), u64::MAX).unwrap();
        assert_eq!(u32::from(img.rgba[1]), i);
    }
    assert!(tidy(&b, &j));
}

#[test]
fn impossible_movies_are_refused_before_anything_is_made() {
    let (b, _, w, cam) = film(0);
    for (more, code) in [
        (json!({"fps": 25}), "invalid_argument"),
        (json!({"width": 65}), "invalid_argument"),
        (json!({"start": 1}), "invalid_argument"),
        (json!({"start": 2, "end": 1}), "invalid_argument"),
        (json!({"end": 200}), "limit_exceeded"),
        (json!({"camera_id": "cam_x"}), "not_found"),
        (json!({"generation": 1}), "invalid_argument"),
        // 5 秒の 60 倍でも入りきらない大きさ
        (json!({"end": 60, "fps": 60, "width": 4096, "height": 4096}), "limit_exceeded"),
    ] {
        assert_eq!(ask(&b.kai, &w, more.clone()).unwrap_err().code, code, "{more}");
    }
    edit(&b.kai, &w, 2, json!([{"op": "set_camera", "id": cam, "name": "横", "location": [0, 2, 8]}])).unwrap();
    assert_eq!(ask(&b.kai, &w, json!({})).unwrap_err().code, "invalid_argument", "動きが無ければ、終わりを決められない");
    assert!(b.store.jobs().unwrap().is_empty());
}

// Integrity: INV-001
#[test]
fn camera_moves_become_keys_that_can_be_changed_and_undone() {
    let (b, _, w, cam) = film(0);
    let keys = |g: Option<u64>| {
        let v = call(&b.kai, "world_inspect", json!({"world_id": w, "include_keyframes": true})).unwrap();
        assert!(g.is_none_or(|g| v["generation"] == g));
        v["motions"][&cam].as_array().cloned().unwrap_or_default()
    };
    let at = |k: &Value| -> [f64; 3] { serde_json::from_value(k["location"].clone()).unwrap() };
    let format = || {
        let v: Value = serde_json::from_slice(&std::fs::read(b.store.root().join("project.json")).unwrap()).unwrap();
        v["format_version"].as_u64().unwrap()
    };
    let before = keys(Some(2));
    assert_eq!((before.len(), format()), (2, 2), "一定の速さだけなら、前の形式のまま");

    // 後ろに続ける。前のキーは残る
    let step = |g, op: Value| {
        let mut op = op;
        (op["op"], op["camera_id"]) = (json!("move_camera"), json!(cam));
        edit(&b.kai, &w, g, json!([op]))
    };
    step(2, json!({"kind": "orbit", "amount": 90, "start": 1, "seconds": 3, "look_at": [10, 2, 0]})).unwrap();
    let orbit = keys(Some(3));
    assert_eq!((orbit.len(), format()), (11, 3));
    assert_eq!(orbit[0], before[0]);
    for k in &orbit[1..] {
        let [x, y, z] = at(k);
        assert!(((x - 10.0).hypot(z) - 8.0).abs() < 1e-3 && (y - 2.0).abs() < 1e-3 && k["ease"] != "linear", "{k}");
    }
    assert!(orbit[1]["ease"] == "smooth_stop" && orbit[2]["ease"] == "smooth" && orbit[10]["ease"] == "smooth_stop");
    assert!((at(&orbit[10])[0] - 18.0).abs() < 1e-3 && orbit[10]["time"] == 4.0, "正の角度は、上から見て反時計回り: {}", orbit[10]);

    // 1 つだけ直せて、1 回で戻る
    call(&b.kai, "world_undo", json!({"world_id": w, "base_generation": 3})).unwrap();
    assert_eq!(keys(Some(4)), before);

    // 重なる区間は置き換える。正面へ寄る・右へ流す
    step(4, json!({"kind": "dolly", "amount": 3, "seconds": 2})).unwrap();
    let k = keys(Some(5));
    assert_eq!((k.len(), at(&k[0]), at(&k[1])), (2, [0.0, 2.0, 8.0], [0.0, 2.0, 5.0]));
    step(5, json!({"kind": "truck", "amount": -4, "start": 2, "seconds": 1, "ease": "linear"})).unwrap();
    let k = keys(Some(6));
    assert_eq!((k.len(), at(&k[2]), &k[1]["ease"]), (3, [-4.0, 2.0, 5.0], &json!("linear")));

    // 中心を省くと、画面の中央に見えている物の周りを回る
    let v = call(&b.kai, "mesh_create_primitive", json!({"name": "箱", "primitive": {"shape": "box", "size": [2, 4, 2]}})).unwrap();
    let place = json!([{"op": "place", "asset_id": v["asset_id"], "location": [0.5, 2, 0]}]);
    edit(&b.kai, &w, 6, place).unwrap();
    step(7, json!({"kind": "orbit", "amount": 180, "seconds": 2})).unwrap();
    let k = keys(Some(8));
    assert!((at(&k[18])[0] - 1.0).abs() < 1e-3 && (at(&k[18])[2] + 8.0).abs() < 1e-3, "{}", k[18]);
    call(&b.kai, "world_undo", json!({"world_id": w, "base_generation": 8})).unwrap();
    let k = keys(Some(9));

    for bad in [
        json!({"kind": "dolly", "amount": 9, "seconds": 1, "look_at": [0, 2, 0]}),
        json!({"kind": "orbit", "amount": 90, "seconds": 1, "look_at": [0, 0, 8]}),
        json!({"kind": "truck", "amount": 0, "seconds": 1}),
        json!({"kind": "truck", "amount": 1, "seconds": 0}),
    ] {
        assert_eq!(step(9, bad.clone()).unwrap_err().code, "invalid_argument", "{bad}");
    }
    assert_eq!(keys(Some(9)), k);
}

#[test]
fn an_orbit_keeps_its_distance_whatever_the_angle() {
    let (b, _, w, cam) = film(0);
    let store = &b.store;
    for (i, (deg, ease)) in
        [(3, "smooth"), (30, "smooth"), (45, "smooth"), (-75, "smooth"), (300, "smooth"), (12, "linear"), (200, "linear")]
            .into_iter()
            .enumerate()
    {
        let op = json!([{"op": "move_camera", "camera_id": cam, "kind": "orbit", "amount": deg, "seconds": 2, "look_at": [0, 2, 0], "ease": ease}]);
        edit(&b.kai, &w, 2 + 2 * i as u64, op).unwrap();
        let c = b.kai.world(store, &w).unwrap().1.cameras[0].clone();
        for k in 0..=200 {
            let [x, _, z] = c.pose(Some(k as f32 / 100.0)).translation;
            let off = (x.hypot(z) / 8.0 - 1.0).abs();
            assert!(off <= 0.002, "{deg} 度 ({ease}) の {k}: {:.3}%", off * 100.0);
        }
        call(&b.kai, "world_undo", json!({"world_id": w, "base_generation": 3 + 2 * i})).unwrap();
    }
}

#[test]
fn an_orbit_keeps_its_distance_between_other_smooth_moves() {
    let (b, _, w, cam) = film(0);
    let key = |time: f32, z: f32| json!({"time": time, "location": [0, 2, z], "ease": "smooth"});
    let camera = |keys: Value| json!([{"op": "set_camera", "id": cam, "name": "横", "location": [0, 2, 16], "keyframes": keys}]);
    // 前にも後ろにも、速く動く滑らかなキーがある
    edit(&b.kai, &w, 2, camera(json!([key(0.0, 16.0), key(1.0, 8.0), key(4.0, 8.0), key(5.0, 30.0)]))).unwrap();
    let op =
        json!([{"op": "move_camera", "camera_id": cam, "kind": "orbit", "amount": 90, "start": 1, "seconds": 3, "look_at": [0, 2, 0]}]);
    edit(&b.kai, &w, 3, op).unwrap();
    let c = b.kai.world(&b.store, &w).unwrap().1.cameras[0].clone();
    assert_eq!((c.keyframes[0].time, c.keyframes.last().unwrap().time), (0.0, 5.0), "前後のキーは残る");
    for k in 100..=400 {
        let [x, _, z] = c.pose(Some(k as f32 / 100.0)).translation;
        let off = (x.hypot(z) / 8.0 - 1.0).abs();
        assert!(off <= 0.002, "{k}: {:.3}%", off * 100.0);
    }
}

#[test]
fn moves_late_in_the_timeline_keep_their_shape_or_are_refused() {
    let (b, _, w, cam) = film(0);
    let orbit = |start: f32, seconds: f32, deg: f32| json!([{"op": "move_camera", "camera_id": cam, "kind": "orbit", "amount": deg, "start": start, "seconds": seconds, "look_at": [10, 2, 0]}]);
    // 時刻の細かさが足りず、隣のキーと重なる動きは、形を変えて受け付けずに断る
    for (start, seconds, deg) in [(80_000.0, 0.1, 720.0), (80_000.0, 1.0, 90.0), (5_000.0, 0.1, 360.0)] {
        assert_eq!(edit(&b.kai, &w, 2, orbit(start, seconds, deg)).unwrap_err().code, "invalid_argument", "{start} {seconds} {deg}");
    }
    // 受け付けたものは、全部のキーが残り、距離も保つ
    let mut g = 2;
    for (start, seconds, deg) in [(1.0, 0.1, 720.0), (2_000.0, 5.0, 90.0), (80_000.0, 20.0, 90.0)] {
        edit(&b.kai, &w, g, orbit(start, seconds, deg)).unwrap();
        let c = b.kai.world(&b.store, &w).unwrap().1.cameras[0].clone();
        let made: Vec<_> = c.keyframes.iter().filter(|k| k.time >= start && k.time <= start + seconds).collect();
        assert_eq!(made.len(), (deg / 10.0) as usize + 1, "{start}");
        for k in 0..=400 {
            let [x, _, z] = c.pose(Some(start + seconds * k as f32 / 400.0)).translation;
            let off = ((x - 10.0).hypot(z) / 8.0 - 1.0).abs();
            assert!(off <= 0.002, "{start} の {k}: {:.3}%", off * 100.0);
        }
        call(&b.kai, "world_undo", json!({"world_id": w, "base_generation": g + 1})).unwrap();
        g += 2;
    }
    // 遅い時刻でも、終わりのキーを見分けて、そこで止まる
    let key = |time: f32| json!({"time": time, "location": [10, 2, 8], "ease": "smooth"});
    let keys = json!([{"op": "set_camera", "id": cam, "name": "横", "location": [10, 2, 8], "keyframes": [key(2_000.0), key(2_005.0), key(2_010.0)]}]);
    edit(&b.kai, &w, g, keys).unwrap();
    edit(&b.kai, &w, g + 1, orbit(2_000.0, 5.0, 90.0)).unwrap();
    let c = b.kai.world(&b.store, &w).unwrap().1.cameras[0].clone();
    let ease: Vec<_> = c.keyframes.iter().map(|k| k.ease).collect();
    use geom::Ease::{Smooth, SmoothStop};
    assert_eq!((c.keyframes.len(), ease[0], ease[8], ease[9]), (11, SmoothStop, Smooth, SmoothStop));
}

// Integrity: INV-022
#[test]
fn stopping_during_the_last_picture_leaves_nothing() {
    let (mut b, film, w, _) = film(700);
    b.kai = b.kai.clone().with_blender(Err(KaiError::new("disabled", "Blender がありません")));
    // 1 枚だけの動画。描き始めたら、次の 1 枚を取りに行く所はもう無い
    let j = ask(&b.kai, &w, json!({"end": 0.04})).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while film.seen.lock().unwrap().is_empty() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    b.store.request_cancel(j["id"].as_str().unwrap()).unwrap();
    let j = done(&b, &j);
    assert!(j.status == JobStatus::Cancelled && exports(&b).is_empty() && tidy(&b, &j), "{j:?}");
}
