//! 空力の比較 (ADR 0015、契約 §12)。解くのは外から渡された `FlowSolver` で、ここは依頼の確認と結果の読み方を持つ。

use crate::{KaiError, Result};
use kai_geom::Check;
use kai_geom::flow::{Domain, Front, Wheel};
use kai_geom::measure::overall;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

pub const TIMEOUT: Duration = Duration::from_secs(900);
/// 流路を何回通り抜ける時間だけ解くか。前半は捨てる
const PASSES: f32 = 3.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AeroParams {
    pub revision_id: String,
    /// 形の前の向き
    pub front: Front,
    #[serde(default)]
    pub wheels: Vec<Wheel>,
    #[serde(default = "yes")]
    pub ground: bool,
    /// 形の長さを割る数
    #[serde(default = "cells")]
    pub cells: u32,
}
fn yes() -> bool {
    true
}
fn cells() -> u32 {
    180
}

/// ある区間の平均。形全体の値で、動圧で割った面積 (m²)。`pitch` だけは m³。
#[derive(Debug, Clone, Copy)]
pub struct FlowWindow {
    pub drag: f64,
    pub lift: f64,
    /// 床の高さ・形の中央のまわりの、前を持ち上げる回転の力
    pub pitch: f64,
    /// 入った空気と出た空気の差
    pub leak: f64,
}

pub struct FlowRun {
    pub steps: usize,
    pub windows: Vec<FlowWindow>,
    /// 面で直接測った抵抗 (m²)
    pub surface_drag: f64,
    pub device: String,
    pub png: Vec<u8>,
}

/// 気流を解くもの。GPU を知らないコアへ外から渡す。
pub trait FlowSolver: Send + Sync {
    fn solve(&self, domain: &Domain, passes: f32, progress: &mut dyn FnMut(f32), stop: &dyn Fn() -> bool) -> Result<FlowRun>;
}

pub fn run(solver: &dyn FlowSolver, d: &Domain, progress: &mut dyn FnMut(f32), cancelled: &dyn Fn() -> bool) -> Result<FlowRun> {
    let start = std::time::Instant::now();
    let late = || start.elapsed() > TIMEOUT;
    match solver.solve(d, PASSES, progress, &|| cancelled() || late()) {
        Err(e) if e.code == "cancelled" && !cancelled() && late() => {
            Err(KaiError::new("timeout", format!("気流の計算が {} 秒以内に終わらなかったため止めました", TIMEOUT.as_secs())))
        }
        r => r,
    }
}

/// 測った値を、比べられる形にまとめる。
pub fn report(d: &Domain, r: &FlowRun) -> (Value, Vec<String>) {
    let n = r.windows.len().max(1) as f64;
    let mean = |f: fn(&FlowWindow) -> f64| r.windows.iter().map(f).sum::<f64>() / n;
    let spread = |f: fn(&FlowWindow) -> f64| {
        let m = mean(f);
        (r.windows.iter().map(|w| (f(w) - m).powi(2)).sum::<f64>() / n).sqrt()
    };
    let (drag, lift, pitch, leak) = (mean(|w| w.drag), mean(|w| w.lift), mean(|w| w.pitch), mean(|w| w.leak));
    let (drag_spread, lift_spread) = (spread(|w| w.drag), spread(|w| w.lift));
    let front = f64::from(d.frontal_area);
    let differ = (drag - r.surface_drag).abs() / drag.abs().max(1.0e-9) * 100.0;
    let lost = leak.abs() / front * 100.0;
    let wander = drag_spread / drag.abs().max(1.0e-9) * 100.0;
    let checks = vec![
        Check::new(
            "aero.two_ways",
            "2 つの方法で測った抵抗が一致",
            differ <= 3.0,
            format!("離れた境界 {drag:.4} m² / 面 {:.4} m² / 差 {differ:.2}% / 許容 3%", r.surface_drag),
        ),
        Check::new("aero.mass", "空気の出入りが釣り合う", lost <= 0.5, format!("差 {lost:.3}% / 許容 0.5%")),
        Check::new("aero.settled", "抵抗が落ち着いている", wander <= 15.0, format!("ばらつき {wander:.1}% / 許容 15%")),
        // 格子が粗く、流線形では実測より大きく出る。ほかがすべて合っても合格とは言わない
        Check::unverified("aero.absolute", "実測との一致", "形どうしの比較用の値です。流線形では、抵抗が実物より大きく出ます"),
    ];
    let mut warnings = Vec::new();
    if let Some(g) = d.gap.filter(|g| *g < 4.0) {
        warnings.push(format!("床との隙間が格子 {g} 個分しかなく、床下の流れは当てになりません。cells を大きくしてください"));
    }
    if d.blockage > 0.15 {
        warnings.push(format!("形が流路の断面の {:.0}% を占めるため、抵抗が大きめに出ます", d.blockage * 100.0));
    }
    if d.repaired > 0.02 {
        warnings.push(format!("面の出入りが合わない所が {:.1}% あり、隣の形で補いました", d.repaired * 100.0));
    }
    let mut out = json!({
        "drag_area_m2": drag, "lift_area_m2": lift, "frontal_area_m2": front, "drag_coefficient": drag / front,
        "variation": {"drag_area_m2": drag_spread, "lift_area_m2": lift_spread},
        "cells": d.cells.len(), "cell_m": d.dx, "steps": r.steps, "half": d.half, "rolling_wheels": d.wheels.len(), "device": r.device,
        "verification": overall(&checks), "checks": checks,
        "meaning": "動圧で割った力 (m²)。小さい drag ほど抵抗が少なく、負の lift は路面に押し付ける。variation より小さい差は比べられない",
    });
    // 前後の車軸で支えるとしたときの、それぞれの持ち分
    let xs = d.wheels.iter().map(|w| f64::from(w[0]));
    let (rear, fore) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    if fore - rear > f64::from(d.length) * 0.2 {
        let f = (pitch - lift * rear) / (fore - rear);
        out["front_lift_area_m2"] = json!(f);
        out["rear_lift_area_m2"] = json!(lift - f);
    }
    (out, warnings)
}
