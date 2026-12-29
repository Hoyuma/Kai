//! カメラの動きのひな型と、動画の書き出し (ADR 0025、契約 §20)。

use crate::job::{Job, Owner};
use crate::model::HeadRef;
use crate::service::{JobOptions, Kai, from_params};
use crate::store::{Store, sha256};
use crate::world::{Frame, Quality, ShotCamera, View, check_size, look_at};
use crate::{KaiError, Result, blender, process};
use glam::{Quat, Vec3};
use kai_geom::terrain::Ground;
use kai_geom::{Bounds, Ease, Keyframe, Transform};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub const MAX_FRAMES: u32 = 3600;
pub const FPS: [u32; 3] = [24, 30, 60];
/// 描いている間も空けておく置き場所
const KEEP_FREE: u64 = 2 << 30;
/// 描きかけの絵の置き場所 (処理のフォルダの中)
pub(crate) const PARTS: &str = "frames";
pub(crate) const PART_MOVIE: &str = "movie.mp4";

// ---- カメラの動き ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveKind {
    /// 寄る。amount は進む距離 (m)。負なら離れる
    Dolly,
    /// 回り込む。amount は角度 (度)。正なら、真上から見て反時計回り
    Orbit,
    /// 横に流す。amount は右への距離 (m)
    Truck,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub camera_id: String,
    pub kind: MoveKind,
    pub amount: f32,
    #[serde(default)]
    pub start: f32,
    pub seconds: f32,
    /// 寄る先・回る中心。省くと、寄るときは正面、回るときは画面の中央に見える物か地面
    pub look_at: Option<[f32; 3]>,
    #[serde(default = "smooth")]
    pub ease: Ease,
}

fn smooth() -> Ease {
    Ease::Smooth
}

/// 向き `forward` の線が箱に入る所までの距離。中から見ている箱は数えない。
fn enters(from: Vec3, forward: Vec3, b: &Bounds) -> Option<f32> {
    let (a, z) = ((Vec3::from(b.min) - from) / forward, (Vec3::from(b.max) - from) / forward);
    let (near, far) = (a.min(z).max_element(), a.max(z).min_element());
    (near > 0.0 && near <= far).then_some(near)
}

/// 画面の中央に見えるもの: 置いた物ならその中心、地面ならその場所。どちらも無ければ 10 m 先。
fn seen(from: Vec3, forward: Vec3, ground: &Ground, things: &[Bounds]) -> Vec3 {
    let land = on_ground(from, forward, ground);
    let hit = things.iter().filter_map(|b| Some((enters(from, forward, b)?, b))).min_by(|a, b| a.0.total_cmp(&b.0));
    match (hit, land) {
        (Some((d, b)), land) if land.is_none_or(|p| d < from.distance(p)) => {
            // 床や建物のように大きい物では、中心が見えている所から遠いので、当たった所にする
            if b.radius() < 10.0 { b.center() } else { from + forward * d }
        }
        (_, Some(p)) => p,
        _ => from + forward * 10.0,
    }
}

fn on_ground(from: Vec3, forward: Vec3, ground: &Ground) -> Option<Vec3> {
    let gap = |d: f32| {
        let p = from + forward * d;
        p.y - ground.height(p.x, p.z)
    };
    let (mut near, mut step) = (0.0, 0.25);
    while near < 2000.0 {
        let far = near + step;
        if gap(near) > 0.0 && gap(far) <= 0.0 {
            let (mut a, mut b) = (near, far);
            for _ in 0..24 {
                let m = (a + b) / 2.0;
                if gap(m) > 0.0 { a = m } else { b = m }
            }
            return Some(from + forward * b);
        }
        near = far;
        step = (near * 0.03).max(0.25);
    }
    None
}

impl Move {
    /// 動きを入れた後の、カメラの全部のキー。
    pub(crate) fn keys(&self, camera: &ShotCamera, ground: &Ground, things: &[Bounds]) -> Result<Vec<Keyframe>> {
        let limit = if self.kind == MoveKind::Orbit { 720.0 } else { 10_000.0 };
        if !self.amount.is_finite() || self.amount.abs() < 1.0e-3 || self.amount.abs() > limit {
            return Err(KaiError::invalid("動かす量は、0 でない 10,000 m 以内か 720 度以内で指定してください"));
        }
        if !(0.1..=3600.0).contains(&self.seconds) || !(0.0..=80_000.0).contains(&self.start) {
            return Err(KaiError::invalid("動きの長さは 0.1〜3600 秒、始まりは 0〜80000 秒で指定してください"));
        }
        if self.look_at.is_some_and(|p| !p.iter().all(|v| v.is_finite() && v.abs() <= 1.0e6)) {
            return Err(KaiError::invalid("look_at の値が不正です"));
        }
        let from = Transform { scale: [1.0; 3], ..camera.pose(Some(self.start)) };
        let (at, turn) = (Vec3::from(from.translation), from.quat());
        let forward = turn * Vec3::NEG_Z;
        let target = self.look_at.map(Vec3::from);
        let end = self.start + self.seconds;
        let key = |time, p: Vec3, r: Quat| Keyframe {
            time,
            transform: Transform { translation: p.to_array(), rotation: r.to_array(), ..from },
            // 間のキーでは止まらない
            ease: if self.ease == Ease::Linear { Ease::Linear } else { Ease::Smooth },
        };
        let mut made = match self.kind {
            MoveKind::Dolly => {
                let (dir, aimed) = match target {
                    Some(t) => {
                        let r = look_at(at, t).ok_or_else(|| KaiError::invalid("カメラの位置と look_at が同じです"))?;
                        if self.amount >= at.distance(t) {
                            return Err(KaiError::invalid(format!(
                                "寄る先まで {:.2} m です。それより短く指定してください",
                                at.distance(t)
                            )));
                        }
                        (r * Vec3::NEG_Z, r)
                    }
                    None => (forward, turn),
                };
                vec![key(self.start, at, aimed), key(end, at + dir * self.amount, aimed)]
            }
            MoveKind::Truck => {
                let right = Vec3::new(1.0, 0.0, 1.0) * (turn * Vec3::X);
                let right = right.try_normalize().ok_or_else(|| KaiError::invalid("真横に倒れたカメラは、横に流せません"))?;
                vec![key(self.start, at, turn), key(end, at + right * self.amount, turn)]
            }
            MoveKind::Orbit => {
                let center = target.unwrap_or_else(|| seen(at, forward, ground, things));
                let arm = at - center;
                if Vec3::new(arm.x, 0.0, arm.z).length() < 1.0e-3 {
                    return Err(KaiError::invalid("中心の真上からは回り込めません"));
                }
                // 画面の中央に中心が来る向きから始める。look_at を省いたときは、もう中央にある
                let first = look_at(at, center).ok_or_else(|| KaiError::invalid("カメラの位置と look_at が同じです"))?;
                let first = if target.is_none() { turn } else { first };
                // 滑らかな動きは、区間が 6 つ以上なら、どの角度でも中心までの距離のずれが 0.2% に収まる (契約 §20)
                let (step, least) = if self.ease == Ease::Linear { (5.0, 2.0) } else { (10.0, 6.0) };
                let n = (self.amount.abs() / step).ceil().max(least) as u32;
                (0..=n)
                    .map(|i| {
                        let u = i as f32 / n as f32;
                        let done = if self.ease == Ease::Linear { u } else { u * u * (3.0 - 2.0 * u) };
                        let r = Quat::from_rotation_y((self.amount * done).to_radians());
                        key(self.start + self.seconds * u, center + r * arm, r * first)
                    })
                    .collect()
            }
        };
        // 遅い時刻ほど f32 の刻みは粗い。キーの間隔が足りなければ、違う動きにせず断る
        let grain = f64::from(end.next_up() - end);
        if made.windows(2).any(|k| f64::from(k[1].time) - f64::from(k[0].time) < 16.0 * grain) {
            return Err(KaiError::invalid("この時刻では、動きが短すぎて正しく記録できません。長くするか、始まりを早くしてください"));
        }
        // 前後に滑らかな動きがあっても、その勢いをひな型の中へ持ち込まない
        let stop = |e: Ease| if e == Ease::Linear { e } else { Ease::SmoothStop };
        let ends = [0, made.len() - 1];
        ends.iter().for_each(|i| made[*i].ease = stop(made[*i].ease));
        // 重なる区間のキーだけを置き換える。前後の動きは残る
        let after = |t: f32| f64::from(t) >= f64::from(end) + 1.0e-4;
        let near = |t: f32| f64::from(t) > f64::from(self.start) - 1.0e-4 && !after(t);
        let mut keys: Vec<_> = camera.keyframes.iter().filter(|k| !near(k.time)).copied().collect();
        // 後に続く動きがあれば、終わりのキーがつないでいた進み方を残す
        let more = camera.keyframes.iter().any(|k| after(k.time));
        let last = camera.keyframes.iter().rfind(|k| more && !after(k.time)).map(|k| k.ease);
        keys.extend(made);
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        if let (Some(e), Some(k)) = (last, keys.iter_mut().rfind(|k| !after(k.time))) {
            k.ease = stop(e);
        }
        Ok(keys)
    }
}

// ---- 動画 ----

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovieParams {
    pub world_id: String,
    /// 省くと、使用中のカメラ
    pub camera_id: Option<String>,
    #[serde(default)]
    pub start: f32,
    /// 省くと、動きの終わり
    pub end: Option<f32>,
    #[serde(default = "fps")]
    pub fps: u32,
    #[serde(default = "width")]
    pub width: u32,
    #[serde(default = "height")]
    pub height: u32,
    #[serde(default)]
    pub quality: Quality,
    /// 頼んだときの世界の版と世代。待っている間に編集されても、この版を描く
    #[serde(default)]
    pub head: Option<HeadRef>,
    #[serde(default)]
    pub generation: Option<u64>,
}

fn fps() -> u32 {
    30
}
fn width() -> u32 {
    1920
}
fn height() -> u32 {
    1080
}

/// `i` 枚目の時刻 (秒)。
pub fn time_of(start: f32, fps: u32, i: u32) -> f32 {
    (f64::from(start) + f64::from(i) / f64::from(fps)) as f32
}

/// 「長さ × fps」を丸めた枚数。
pub fn frame_count(start: f32, end: f32, fps: u32) -> Result<u32> {
    if !FPS.contains(&fps) {
        return Err(KaiError::invalid("fps は 24・30・60 のどれかで指定してください"));
    }
    if !(0.0..=86_400.0).contains(&start) || !(0.0..=86_400.0).contains(&end) || end <= start {
        return Err(KaiError::invalid("終わりは、始まりより後の時刻 (秒) で指定してください"));
    }
    let n = ((f64::from(end) - f64::from(start)) * f64::from(fps)).round().max(1.0);
    if n > f64::from(MAX_FRAMES) {
        return Err(KaiError::new("limit_exceeded", format!("動画は {MAX_FRAMES} 枚までです (いまの指定は {n} 枚)")));
    }
    Ok(n as u32)
}

/// 出来上がった動画の情報。処理の結果に入る。スマホへ足すときも、これを読む。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Movie {
    /// mp4 / png_sequence
    pub format: String,
    /// 動画。連番なら 1 枚目
    pub path: String,
    /// 動画の SHA-256。連番なら、各ファイルの SHA-256 を順に並べた文字の SHA-256
    pub sha256: String,
    pub bytes: u64,
    pub frames: u32,
    pub fps: u32,
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    pub start: f32,
    pub quality: Quality,
    pub world_id: String,
    pub generation: u64,
    pub camera_id: String,
    pub camera: String,
    /// 変換した後の絵と、元の絵の差 (0〜255)。連番なら無い
    pub conversion: Option<Conversion>,
    pub render_ms: u64,
    pub encode_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversion {
    /// 比べたコマ (0 から)
    pub frames: Vec<u32>,
    /// 差の大きさの平均
    pub mean: f64,
    /// 明るさのかたより (変換後 − 元)
    pub bias: [f64; 3],
    /// 99% の画素が、これ以下の差
    pub p99: u32,
}

/// 続けて描いた 1 枚。
pub struct Shot {
    pub png: Vec<u8>,
    /// GPU に載らず、描けなかったもの
    pub problems: Vec<String>,
}

/// 1 枚ずつ、描くものを受け取り、描いた絵を渡す。
pub struct Sequence<'a> {
    pub count: u32,
    pub size: [u32; 2],
    pub quality: Quality,
    pub next: &'a mut dyn FnMut(u32) -> Result<(Frame, View)>,
    pub done: &'a mut dyn FnMut(u32, Shot) -> Result<()>,
}

/// MP4 の映像の、枚数・長さ・大きさ。
#[derive(Debug, PartialEq)]
pub struct Track {
    pub codec: String,
    pub frames: u32,
    pub seconds: f64,
    pub size: [u32; 2],
}

/// MP4 の箱 (大きさ・名前・中身) を順に読む。
fn boxes(b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut left = b;
    std::iter::from_fn(move || {
        let head = left.get(..8)?;
        let n = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        let (from, n) = match n {
            0 => (8, left.len()),
            1 => (16, usize::try_from(u64::from_be_bytes(left.get(8..16)?.try_into().ok()?)).ok()?),
            n => (8, n),
        };
        let body = left.get(from..n)?;
        left = &left[n..];
        Some((&head[4..], body))
    })
}

fn inside<'a>(b: &'a [u8], path: &[&[u8]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, name| boxes(b).find(|x| x.0 == *name).map(|x| x.1))
}

/// 映像が 1 本だけの MP4 を読む。
pub fn read_mp4(bytes: &[u8]) -> Option<Track> {
    let int = |b: &[u8], at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let media = inside(bytes, &[b"moov", b"trak", b"mdia"])?;
    let head = inside(media, &[b"mdhd"])?;
    let scale = int(head, if head.first()? == &1 { 20 } else { 12 })?;
    let table = inside(media, &[b"minf", b"stbl"])?;
    let (codec, entry) = boxes(inside(table, &[b"stsd"])?.get(8..)?).next()?;
    let side = |at: usize| Some(u32::from(u16::from_be_bytes(entry.get(at..at + 2)?.try_into().ok()?)));
    let steps = inside(table, &[b"stts"])?;
    let mut ticks = 0u64;
    let mut frames = 0u32;
    for r in steps.get(8..)?.as_chunks::<8>().0.iter().take(int(steps, 4)? as usize) {
        let (n, d) = (int(r, 0)?, int(r, 4)?);
        frames = frames.checked_add(n)?;
        ticks += u64::from(n) * u64::from(d);
    }
    // 時刻の表と、実際に入っている絵の数
    if int(inside(table, &[b"stsz"])?, 8)? != frames || scale == 0 {
        return None;
    }
    Some(Track {
        codec: String::from_utf8_lossy(codec).into_owned(),
        frames,
        seconds: ticks as f64 / f64::from(scale),
        size: [side(24)?, side(26)?],
    })
}

/// 変換の前と後の絵を比べる。
fn compare(pairs: &[(u32, Vec<u8>, Vec<u8>)]) -> Result<Conversion> {
    let bad = |_| KaiError::new("engine_failed", "変換した後の絵を読めません");
    let mut seen = [0u64; 256];
    let mut bias = [0i64; 3];
    for (_, a, b) in pairs {
        let (a, b) = (kai_geom::Image::decode(a, u64::MAX).map_err(bad)?, kai_geom::Image::decode(b, u64::MAX).map_err(bad)?);
        if (a.width, a.height) != (b.width, b.height) {
            return Err(KaiError::new("engine_failed", "変換した後の絵の大きさが違います"));
        }
        for (p, q) in a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0) {
            for k in 0..3 {
                seen[usize::from(p[k].abs_diff(q[k]))] += 1;
                bias[k] += i64::from(q[k]) - i64::from(p[k]);
            }
        }
    }
    let all: u64 = seen.iter().sum::<u64>().max(1);
    let mut upto = 0;
    let p99 = seen.iter().position(|n| {
        upto += n;
        upto * 100 >= all * 99
    });
    Ok(Conversion {
        frames: pairs.iter().map(|p| p.0).collect(),
        mean: seen.iter().enumerate().map(|(d, n)| d as f64 * *n as f64).sum::<f64>() / all as f64,
        bias: bias.map(|b| b as f64 * 3.0 / all as f64),
        p99: p99.unwrap_or(255) as u32,
    })
}

fn part_name(i: u32) -> String {
    format!("frame-{i:05}.png")
}

pub(crate) fn check_space(at: &Path, need: u64) -> Result<()> {
    let Some(free) = process::free_space(at) else { return Ok(()) };
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    if free < need.saturating_add(KEEP_FREE) {
        return Err(KaiError::new(
            "limit_exceeded",
            format!(
                "置き場所の空きが足りません (空き {:.1} GB、要る量は最大 {:.1} GB)。短くするか、小さくしてください",
                gb(free),
                gb(need + KEEP_FREE)
            ),
        ));
    }
    Ok(())
}

/// 描きかけの絵と動画を消す。処理のフォルダの中だけ。
pub(crate) fn clear_parts(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(PARTS));
    let _ = std::fs::remove_file(dir.join(PART_MOVIE));
    for i in 0..3 {
        let _ = std::fs::remove_file(dir.join(format!("check-{i}.png")));
    }
}

impl Kai {
    /// 出来た動画を、いつもの再生アプリで開く。連番なら、その場所を開く。
    pub fn open_movie(&self, store: &Store, id: &str) -> Result<()> {
        let job = store.job(id)?;
        let made = job.result.as_ref().filter(|_| job.kind == "movie");
        let m: Movie = from_params(made.ok_or_else(|| KaiError::not_found("この処理に動画はありません"))?)?;
        let path = store.path(&m.path)?;
        if !path.is_file() {
            return Err(KaiError::not_found(format!("{} がありません", m.path)));
        }
        if m.format == "mp4" { process::open_file(&path) } else { self.show_file(store, &m.path) }
    }

    /// 動く世界を、動画にする処理を始める。
    pub fn export_movie(&self, store: &Store, mut p: MovieParams, opt: JobOptions) -> Result<Job> {
        (p.head, p.generation) = (None, None);
        if let Some(job) = opt.request_id.as_deref().map(|id| replayed(store, id, &p)).transpose()?.flatten() {
            return Ok(job);
        }
        if self.renderer.is_none() {
            return Err(KaiError::new("unsupported", "この起動方法では描けません"));
        }
        check_size(p.width, p.height)?;
        if p.width % 2 == 1 || p.height % 2 == 1 {
            return Err(KaiError::invalid("動画の幅と高さは偶数で指定してください"));
        }
        let (r, s) = Self::shot_world(store, &p.world_id)?;
        p.camera_id = Some(s.camera(p.camera_id.as_deref())?.id.clone());
        let end = p.end.unwrap_or_else(|| s.duration());
        if p.end.is_none() && end <= p.start {
            return Err(KaiError::invalid("始まりより後に動きがありません。カメラの動きを付けるか、end を指定してください"));
        }
        let n = frame_count(p.start, end, p.fps)?;
        check_space(store.root(), need(&p, n))?;
        (p.end, p.head, p.generation) = (Some(end), Some(r.head), Some(r.generation));
        self.start_job(store, "kai", "movie", json!(p), None, opt)
    }

    pub(crate) fn run_movie(&self, store: &Store, owner: &mut Owner, job: &Job, dir: &Path) -> Result<Value> {
        let made = self.make_movie(store, owner, job, dir);
        clear_parts(dir);
        made.map(|m| json!(m))
    }

    fn make_movie(&self, store: &Store, owner: &mut Owner, job: &Job, dir: &Path) -> Result<Movie> {
        let p: MovieParams = from_params(&job.params)?;
        let lost = || KaiError::corrupt("描く版の記録がありません");
        let (head, generation, end) = (p.head.as_ref().ok_or_else(lost)?, p.generation.ok_or_else(lost)?, p.end.ok_or_else(lost)?);
        let renderer = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では描けません"))?;
        let s = store.world_version(&p.world_id, head)?;
        let camera = s.camera(p.camera_id.as_deref())?;
        let n = frame_count(p.start, end, p.fps)?;
        check_space(store.root(), need(&p, n))?;
        let parts = dir.join(PARTS);
        std::fs::create_dir_all(&parts)?;
        let (cancel, stop) = (dir.join("cancel"), self.stopping.clone());
        let halted = || cancel.exists() || stop.load(Ordering::Relaxed);
        let go_on = || if halted() { Err(KaiError::new("cancelled", "中止しました")) } else { Ok(()) };

        let begun = Instant::now();
        let (mut notes, mut hashes, mut bytes) = (Vec::<String>::new(), String::new(), 0u64);
        let mut told = begun;
        let mut found = Vec::new();
        owner.progress(Some(0.01), &format!("描いています 0/{n} 枚"));
        renderer.sequence(Sequence {
            count: n,
            size: [p.width, p.height],
            quality: p.quality,
            next: &mut |i| {
                go_on()?;
                let time = Some(time_of(p.start, p.fps, i));
                let mut frame = self.frame(store, &s, time)?;
                found.append(&mut frame.warnings);
                found.sort();
                found.dedup();
                let view = camera.view(time, frame.exposure_ev);
                Ok((frame, view))
            },
            done: &mut |i, shot| {
                check_space(&parts, 0)?;
                std::fs::write(parts.join(part_name(i)), &shot.png)?;
                hashes += &sha256(&shot.png);
                bytes += shot.png.len() as u64;
                notes.extend(shot.problems);
                notes.sort();
                notes.dedup();
                // 記録はファイルに書くので、間をあける
                if told.elapsed() > Duration::from_millis(400) || i + 1 == n {
                    told = Instant::now();
                    owner.progress(Some(0.01 + 0.84 * (i + 1) as f32 / n as f32), &format!("描いています {}/{n} 枚", i + 1));
                }
                Ok(())
            },
        })?;
        // 最後の 1 枚を描いている間の中止
        go_on()?;
        notes.splice(0..0, found);
        let render_ms = begun.elapsed().as_millis() as u64;
        let short = &job.id[4..];
        let mut movie = Movie {
            format: "png_sequence".into(),
            path: format!("exports/movie-{short}/{}", part_name(0)),
            sha256: sha256(hashes.as_bytes()),
            bytes,
            frames: n,
            fps: p.fps,
            seconds: f64::from(n) / f64::from(p.fps),
            width: p.width,
            height: p.height,
            start: p.start,
            quality: p.quality,
            world_id: p.world_id.clone(),
            generation,
            camera_id: camera.id.clone(),
            camera: camera.name.clone(),
            conversion: None,
            render_ms,
            encode_ms: 0,
        };
        let install = match self.blender() {
            Ok(b) => b,
            Err(e) => {
                // 描いた時間を捨てず、連番を成果物にする
                publish(&parts, &store.path(&format!("exports/movie-{short}"))?)?;
                notes.push(format!("動画への変換はできなかったので、連番の画像 ({n} 枚) を残しました: {}", e.message));
                owner.job.warnings = notes;
                return Ok(movie);
            }
        };
        let begun = Instant::now();
        owner.progress(Some(0.86), "Blender で 1 本の動画にしています");
        let mut check = vec![0, n / 2, n - 1];
        check.dedup();
        let request = json!({"mode": "movie", "frames": PARTS, "count": n, "fps": p.fps, "width": p.width, "height": p.height,
            "quality": p.quality, "out": PART_MOVIE, "check": check});
        let report = blender::run_worker(
            &install,
            dir,
            &request,
            Duration::from_secs(900 + u64::from(n)),
            |x, m| owner.progress(x.map(|x| 0.86 + x * 0.12), m),
            halted,
        )?;
        notes.extend(report.warnings);
        let file = std::fs::read(dir.join(PART_MOVIE)).map_err(|_| KaiError::new("engine_failed", "変換した動画がありません"))?;
        let track = read_mp4(&file).ok_or_else(|| KaiError::new("engine_failed", "変換した動画を読めません"))?;
        if (track.frames, track.size) != (n, [p.width, p.height]) || (track.seconds - movie.seconds).abs() > 0.5 / f64::from(p.fps) {
            return Err(KaiError::new(
                "engine_failed",
                format!("変換した動画が、頼んだものと違います ({} 枚、{:.3} 秒、{:?})", track.frames, track.seconds, track.size),
            ));
        }
        owner.progress(Some(0.98), "変換の前後の色を比べています");
        let read = |f: std::path::PathBuf| std::fs::read(f).map_err(|_| KaiError::new("engine_failed", "変換した後の絵がありません"));
        let pairs =
            check.iter().enumerate().map(|(k, i)| Ok((*i, read(parts.join(part_name(*i)))?, read(dir.join(format!("check-{k}.png")))?)));
        let conversion = compare(&pairs.collect::<Result<Vec<_>>>()?)?;
        // 細かい模様の圧縮では 3〜4 になる。これは、別の絵や壊れた絵を見分けるための大まかな線
        if conversion.mean > 16.0 {
            return Err(KaiError::new(
                "engine_failed",
                format!("変換した動画の絵が、元の絵と違います (平均の差 {:.1}/255)", conversion.mean),
            ));
        }
        let path = format!("exports/movie-{short}.mp4");
        go_on()?;
        publish(&dir.join(PART_MOVIE), &store.path(&path)?)?;
        movie = Movie {
            format: "mp4".into(),
            path,
            sha256: sha256(&file),
            bytes: file.len() as u64,
            conversion: Some(conversion),
            encode_ms: begun.elapsed().as_millis() as u64,
            ..movie
        };
        owner.job.warnings = notes;
        Ok(movie)
    }
}

/// 出来上がりを、名前の変更だけで置く。あるものは上書きしない。
fn publish(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        return Err(KaiError::new("already_exists", "書き出し先に同じ名前のものがあります"));
    }
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    // 書いた直後は、ウイルス対策などが少しの間つかんでいることがある
    let mut left = 20;
    loop {
        match std::fs::rename(from, to) {
            Err(_) if left > 0 => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            r => return Ok(r?),
        }
    }
}

/// 圧縮が全く効かないときの、連番の大きさ。
fn need(p: &MovieParams, frames: u32) -> u64 {
    u64::from(p.width) * u64::from(p.height) * 3 * u64::from(frames)
}

/// 同じ request_id の再送か。始めるときに決めた値 (版・カメラ・終わり) は、頼む側が省いたなら比べない。
fn replayed(store: &Store, id: &str, p: &MovieParams) -> Result<Option<Job>> {
    let Some(old) = store.requested_job("kai", "movie", id)? else { return Ok(None) };
    let same = from_params::<MovieParams>(&old.params).is_ok_and(|mut q| {
        (q.head, q.generation) = (None, None);
        if p.camera_id.is_none() {
            q.camera_id = None;
        }
        if p.end.is_none() {
            q.end = None;
        }
        json!(q) == json!(p)
    });
    if same {
        Ok(Some(old))
    } else {
        Err(KaiError::new("idempotency_mismatch", "同じ request_id で内容の違う依頼が届きました。新しい request_id を使ってください"))
    }
}
