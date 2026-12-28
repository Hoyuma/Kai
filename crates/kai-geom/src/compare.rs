//! 2 枚の画像の比べ方。露出や色の変換をする前の、線形の値で比べる。

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Region {
    /// 画像の中の範囲 [左, 上, 右, 下] (0〜1)
    pub area: [f32; 4],
    pub mean_a: f32,
    pub mean_b: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Difference {
    /// 平均の明るさ (線形の輝度)
    pub mean_a: f32,
    pub mean_b: f32,
    /// 明るさの差の中央値と 95% (EV。1 は 2 倍の違い)
    pub median_abs_ev: f32,
    pub p95_abs_ev: f32,
    /// a が b より明るい・暗いほうへの偏り (EV の平均)
    pub bias_ev: f32,
    /// 平均の色 (a / b)
    pub color_ratio: [f32; 3],
    pub regions: Vec<Region>,
}

pub fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// 画素ごとの差 (EV)。暗い所の雑音で値が暴れないよう、下限を置く。
pub fn ev(a: [f32; 3], b: [f32; 3]) -> f32 {
    const FLOOR: f32 = 1.0e-3;
    ((luminance(a).max(0.0) + FLOOR) / (luminance(b).max(0.0) + FLOOR)).log2()
}

/// 同じ大きさの 2 枚。`None` は大きさが合わないとき。
pub fn difference(a: &[[f32; 3]], b: &[[f32; 3]], width: usize) -> Option<Difference> {
    if a.len() != b.len() || a.is_empty() || width == 0 || !a.len().is_multiple_of(width) {
        return None;
    }
    let height = a.len() / width;
    let mean = |v: &[[f32; 3]]| -> [f32; 3] {
        let s = v.iter().fold([0.0f64; 3], |s, c| std::array::from_fn(|k| s[k] + f64::from(c[k])));
        s.map(|x| (x / v.len() as f64) as f32)
    };
    let (ma, mb) = (mean(a), mean(b));
    let signed: Vec<f32> = a.iter().zip(b).map(|(a, b)| ev(*a, *b)).collect();
    let mut abs: Vec<f32> = signed.iter().map(|v| v.abs()).collect();
    abs.sort_by(f32::total_cmp);
    let (cols, rows) = (4, 3);
    let mut regions = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let (x0, x1, y0, y1) = (width * c / cols, width * (c + 1) / cols, height * r / rows, height * (r + 1) / rows);
            let cut = |v: &[[f32; 3]]| -> f32 {
                let px: Vec<[f32; 3]> = (y0..y1).flat_map(|y| v[y * width + x0..y * width + x1].iter().copied()).collect();
                if px.is_empty() { 0.0 } else { luminance(mean(&px)) }
            };
            regions.push(Region {
                area: [c as f32 / cols as f32, r as f32 / rows as f32, (c + 1) as f32 / cols as f32, (r + 1) as f32 / rows as f32],
                mean_a: cut(a),
                mean_b: cut(b),
            });
        }
    }
    Some(Difference {
        mean_a: luminance(ma),
        mean_b: luminance(mb),
        median_abs_ev: abs[abs.len() / 2],
        p95_abs_ev: abs[(abs.len() * 95 / 100).min(abs.len() - 1)],
        bias_ev: (signed.iter().map(|v| f64::from(*v)).sum::<f64>() / signed.len() as f64) as f32,
        color_ratio: std::array::from_fn(|k| ma[k] / mb[k].max(1.0e-9)),
        regions,
    })
}
