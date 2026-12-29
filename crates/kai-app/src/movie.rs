//! 「撮影」の、カメラの動きと動画の画面 (契約 §20)。

use crate::app::{App, MUTED};
use crate::panels::section;
use crate::world::{Pick, Studio};
use eframe::egui::{self, DragValue, RichText};
use kai_core::geom::Ease;
use kai_core::movie::{FPS, Move, MoveKind, MovieParams, frame_count};
use kai_core::service::JobOptions;
use kai_core::world::{Quality, WorldOp, WorldState};

/// 入れる動き。
#[derive(Clone)]
pub struct MoveForm {
    pub kind: MoveKind,
    pub amount: f32,
    pub seconds: f32,
    pub smooth: bool,
    /// 寄る先・回る中心にする物。None なら画面の中央
    pub around: Option<String>,
}

impl Default for MoveForm {
    fn default() -> Self {
        Self { kind: MoveKind::Dolly, amount: 3.0, seconds: 5.0, smooth: true, around: None }
    }
}

/// 動画の決めごと。
#[derive(Clone)]
pub struct MovieForm {
    pub fps: u32,
    pub size: [u32; 2],
    pub quality: Quality,
}

impl Default for MovieForm {
    fn default() -> Self {
        Self { fps: 30, size: [1920, 1080], quality: Quality::Standard }
    }
}

const SIZES: [([u32; 2], &str); 5] = [
    ([1280, 720], "1280 × 720"),
    ([1920, 1080], "1920 × 1080"),
    ([3840, 2160], "3840 × 2160"),
    ([1080, 1920], "1080 × 1920 (縦)"),
    ([1080, 1080], "1080 × 1080"),
];
const QUALITIES: [(Quality, &str); 3] = [(Quality::Draft, "下書き"), (Quality::Standard, "標準"), (Quality::High, "高品質")];
const KINDS: [(MoveKind, &str, f32); 3] =
    [(MoveKind::Dolly, "寄る", 3.0), (MoveKind::Orbit, "回り込む", 90.0), (MoveKind::Truck, "横に流す", 4.0)];

fn name_of<T: PartialEq>(list: &[(T, &'static str)], v: &T) -> &'static str {
    list.iter().find(|x| x.0 == *v).map_or("", |x| x.1)
}

impl Studio {
    /// 再生する範囲と、動画にする範囲。決めていなければ動きの全部。
    pub fn span(&self) -> [f32; 2] {
        let d = self.state().map_or(0.0, WorldState::duration);
        self.range.unwrap_or([0.0, d])
    }

    /// 再生を `dt` 秒進める。範囲の終わりまで行ったら、始まりへ戻る。
    pub fn play(&mut self, dt: f32) {
        let [a, b] = self.span();
        if b <= a {
            self.playing = false;
            return;
        }
        self.inspect_first_frame = false;
        let t = self.time + dt;
        self.time = if t < a || t > b { a + (t - b).clamp(0.0, 0.1).min(b - a) } else { t };
    }
}

impl App {
    /// 動画を書き出せない理由。
    pub fn movie_blocked(&self) -> Option<&'static str> {
        let [a, b] = self.studio.span();
        if self.shot().is_none() {
            return Some("「世界」でカメラを置くと使えます");
        }
        if b <= a {
            return Some("カメラか物の動きを付けると使えます");
        }
        if frame_count(a, b, self.studio.movie.fps).is_err() {
            return Some("長すぎます。範囲を短くしてください");
        }
        let busy = self.open.as_ref().is_some_and(|o| o.jobs.iter().any(|j| j.kind == "movie" && !j.status.is_done()));
        busy.then_some("いま書き出しています")
    }

    pub fn make_movie(&mut self) {
        let (None, Some(camera), Some(world_id)) = (self.movie_blocked(), self.shot(), self.studio.id.clone()) else { return };
        let ([start, end], m) = (self.studio.span(), self.studio.movie.clone());
        let p = MovieParams {
            world_id,
            camera_id: Some(camera),
            start,
            end: Some(end),
            fps: m.fps,
            width: m.size[0],
            height: m.size[1],
            quality: m.quality,
            head: None,
            generation: None,
        };
        if self.act("動画を書き出す", |k, s, _| k.export_movie(s, p, JobOptions::default())).is_some() {
            self.show_jobs();
        }
    }

    pub fn camera_moves(&mut self, ui: &mut egui::Ui, s: &WorldState, camera: &str) {
        section(ui, "カメラの動き");
        let mut f = self.studio.moving.clone();
        ui.horizontal_wrapped(|ui| {
            for (k, name, usual) in KINDS {
                if ui.selectable_label(f.kind == k, name).clicked() && f.kind != k {
                    (f.kind, f.amount) = (k, usual);
                }
            }
        });
        let suffix = if f.kind == MoveKind::Orbit { "°" } else { " m" };
        let hint = match f.kind {
            MoveKind::Dolly => "進む距離。負の値で離れる",
            MoveKind::Orbit => "正の値で、真上から見て反時計回り",
            MoveKind::Truck => "右への距離。負の値で左へ",
        };
        ui.horizontal(|ui| {
            let limit = if f.kind == MoveKind::Orbit { 720.0 } else { 1000.0 };
            ui.add(DragValue::new(&mut f.amount).speed(0.1).range(-limit..=limit).max_decimals(2).suffix(suffix)).on_hover_text(hint);
            ui.add(DragValue::new(&mut f.seconds).speed(0.05).range(0.1..=120.0).max_decimals(2).suffix(" 秒")).on_hover_text("動きの長さ");
        });
        if f.kind != MoveKind::Truck {
            let named = |id: &Option<String>| {
                let n = id.as_ref().and_then(|id| s.nodes.iter().find(|n| n.id == *id));
                n.map_or("画面の中央", |n| n.name.as_str())
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(if f.kind == MoveKind::Orbit { "中心" } else { "寄る先" }).color(MUTED));
                egui::ComboBox::from_id_salt("around").selected_text(named(&f.around)).width(150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.around, None, "画面の中央");
                    for n in s.nodes.iter().filter(|n| n.revision.is_some()).take(200) {
                        ui.selectable_value(&mut f.around, Some(n.id.clone()), &n.name);
                    }
                });
            });
        }
        ui.checkbox(&mut f.smooth, "滑らかな出入り");
        let start = self.studio.time;
        self.studio.moving = f.clone();
        if ui.button(format!("{start:.2} 秒から動きを付ける")).on_hover_text("キーとして入る。下の「動き」で直せて、元に戻せる").clicked()
        {
            let look_at = (f.kind != MoveKind::Truck).then(|| f.around.as_ref().and_then(|id| self.studio.center_of(id))).flatten();
            let ease = if f.smooth { Ease::Smooth } else { Ease::Linear };
            let m = Move { camera_id: camera.into(), kind: f.kind, amount: f.amount, start, seconds: f.seconds, look_at, ease };
            // 入れた動きを、下の「動き」ですぐ直せるようにする
            self.studio.pick = Pick::Camera(camera.into());
            self.world_ops("カメラの動きを付ける", vec![WorldOp::MoveCamera(m)]);
        }
    }

    pub fn movie_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "動画");
        let m = &mut self.studio.movie;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("movie-size").selected_text(name_of(&SIZES, &m.size)).show_ui(ui, |ui| {
                SIZES.iter().for_each(|(v, name)| drop(ui.selectable_value(&mut m.size, *v, *name)));
            });
            egui::ComboBox::from_id_salt("movie-fps").width(70.0).selected_text(format!("{} fps", m.fps)).show_ui(ui, |ui| {
                FPS.iter().for_each(|v| drop(ui.selectable_value(&mut m.fps, *v, format!("{v} fps"))));
            });
            egui::ComboBox::from_id_salt("movie-quality").width(70.0).selected_text(name_of(&QUALITIES, &m.quality)).show_ui(ui, |ui| {
                QUALITIES.iter().for_each(|(v, name)| drop(ui.selectable_value(&mut m.quality, *v, *name)));
            });
        });
        let (fps, [a, b]) = (m.fps, self.studio.span());
        if let Ok(n) = frame_count(a, b, fps) {
            let text = format!("{a:.2}〜{b:.2} 秒　{:.2} 秒・{n} 枚", f64::from(n) / f64::from(fps));
            ui.label(RichText::new(text).color(MUTED).size(12.0));
        }
        let why = self.movie_blocked();
        let r = ui.add_enabled(why.is_none(), egui::Button::new("動画を書き出す"));
        if r.on_hover_text("界のレンダラーで 1 枚ずつ描き、Blender の中の変換で MP4 にする")
            .on_disabled_hover_text(why.unwrap_or(""))
            .clicked()
        {
            self.make_movie();
        }
        if let Some(w) = why {
            ui.label(RichText::new(w).color(MUTED).size(12.0));
        }
    }

    /// 再生・一時停止、時刻、範囲。
    pub fn transport(&mut self, ui: &mut egui::Ui) {
        let end = self.world_duration();
        ui.horizontal(|ui| {
            let s = &mut self.studio;
            if ui.add_enabled(end > 0.0, egui::Button::new(if s.playing { "一時停止" } else { "再生" })).clicked() {
                s.playing ^= true;
            }
            let inspected = s.inspect_first_frame && s.time == 0.;
            if ui.button(if inspected { "原形へ" } else { "最初へ" }).clicked() {
                s.inspect_first_frame = false;
                s.time = if inspected { 0. } else { s.span()[0] };
                s.playing = false;
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 90.0).max(80.0);
            // 表示桁数やスライダーの上限で、検査から移った標本時刻を描画のたびに変えない。
            let mut time = s.time;
            let r = ui
                .add(egui::Slider::new(&mut time, 0.0..=end.max(5.0).max(s.time)).suffix(" 秒").custom_formatter(|v, _| format!("{v:.2}")));
            if r.dragged() || r.changed() {
                s.time = time;
                s.playing = false;
                s.inspect_first_frame = false;
            } else if s.time != 0. || s.playing {
                s.inspect_first_frame = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let s = &mut self.studio;
            let [mut a, mut b] = s.span();
            ui.label(RichText::new("範囲").color(MUTED));
            let x = ui.add(DragValue::new(&mut a).speed(0.02).range(0.0..=86_400.0).max_decimals(2).suffix(" 秒から"));
            let y = ui.add(DragValue::new(&mut b).speed(0.02).range(0.0..=86_400.0).max_decimals(2).suffix(" 秒まで"));
            if x.changed() || y.changed() {
                s.range = Some(if x.changed() { [a, b.max(a)] } else { [a.min(b), b] });
            }
            if ui.button("ここから").on_hover_text("いまの時刻を、範囲の始まりにする").clicked() {
                s.range = Some([s.time, b.max(s.time)]);
            }
            if ui.button("ここまで").on_hover_text("いまの時刻を、範囲の終わりにする").clicked() {
                s.range = Some([a.min(s.time), s.time]);
            }
            if ui.add_enabled(s.range.is_some(), egui::Button::new("動きの全部")).clicked() {
                s.range = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_stays_inside_the_chosen_range() {
        let mut s = Studio::new(Quality::Draft);
        (s.range, s.playing) = (Some([1.0, 2.0]), true);
        s.play(0.1);
        assert_eq!(s.time, 1.0, "範囲の外からは、始まりへ入る");
        for _ in 0..50 {
            s.play(0.09);
            assert!((1.0..=2.0).contains(&s.time) && s.playing, "{}", s.time);
        }
        s.range = Some([1.0, 1.0]);
        s.play(0.1);
        assert!(!s.playing, "長さの無い範囲では止まる");
    }
}
