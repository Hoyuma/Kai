//! 一時的な計測 (コミットしない)。reflection <置き場> <作品> <世界> <参照の置き場> <出力>
use kai_core::Kai;
use kai_core::world::{Frame, Quality, WorldRequest};
use kai_geom::compare::{difference, ev, luminance};
use kai_render::Headless;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let kai = Kai::new(a[0].clone().into(), "cli");
    let store = kai.open_project(&a[1]).unwrap();
    let (_, s, _) = kai.world(&store, &a[2]).unwrap();
    let mut frame = Frame { haze: None, ..kai.frame(&store, &s, None).unwrap() };
    frame.batches.iter_mut().for_each(|b| b.far = None);
    let gpu = Headless::default();
    let car: std::collections::HashSet<String> = s.nodes.iter().map(|n| n.id.clone()).collect();
    for c in &s.cameras {
        let Ok(raw) = std::fs::read(format!("{}/{}.hdr", a[3], c.id)) else { continue };
        let (w, h, theirs) = kai_geom::sky::read_hdr_pixels(&raw).unwrap();
        let view = c.view(None, s.environment.exposure_ev);
        let shot = |f: &Frame, q| {
            gpu.world(&WorldRequest { frame: f, view, width: w as u32, height: h as u32, quality: q, linear: true }).unwrap()
        };
        // 車だけを、光る材質に替えて描いて、車の画素を知る
        let mut only = Frame { id: u64::MAX - 7, lights: vec![], ..frame.clone() };
        for b in &mut only.batches {
            let hit = b.owners.iter().any(|o| car.contains(o));
            b.materials = b
                .model
                .parts
                .iter()
                .map(|p| kai_geom::Material { emissive: if hit { [900.0; 3] } else { [0.0; 3] }, ..p.material.clone() })
                .collect();
        }
        let mask: Vec<bool> = shot(&only, Quality::Draft).1.unwrap().iter().map(|p| p[1] > 800.0).collect();
        for q in if std::env::var("KAI_ALL").is_ok() { vec![Quality::Draft, Quality::Standard, Quality::High] } else { vec![Quality::High] }
        {
            let (px, linear, _, problems) = shot(&frame, q);
            assert!(problems.is_empty(), "{problems:?}");
            let ours = linear.unwrap();
            let d = difference(&ours, &theirs, w).unwrap();
            let part = |want: bool| {
                let (a, b): (Vec<_>, Vec<_>) =
                    ours.iter().zip(&theirs).zip(&mask).filter(|(_, m)| **m == want).map(|((a, b), _)| (*a, *b)).unzip();
                if a.is_empty() {
                    return "-".into();
                }
                let d = difference(&a, &b, a.len()).unwrap();
                format!("{:.3} {:.2} {:+.3} ({:.4}/{:.4})", d.median_abs_ev, d.p95_abs_ev, d.bias_ev, d.mean_a, d.mean_b)
            };
            println!(
                "{} {q:?} | 全体 {:.3} {:.2} {:+.3} ({:.4}/{:.4}) | 車 {} | 他 {}",
                c.name,
                d.median_abs_ev,
                d.p95_abs_ev,
                d.bias_ev,
                d.mean_a,
                d.mean_b,
                part(true),
                part(false)
            );
            if q != Quality::Draft {
                std::fs::create_dir_all(&a[4]).unwrap();
                image::RgbaImage::from_raw(w as u32, h as u32, px).unwrap().save(format!("{}/{}-{q:?}.png", a[4], c.name)).unwrap();
            }
            if q == Quality::High {
                let heat = image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
                    let i = y as usize * w + x as usize;
                    let e = ev(ours[i], theirs[i]) / 2.0;
                    let g = (luminance(theirs[i]) * 200.0).min(90.0);
                    image::Rgb([(g + e.max(0.0) * 165.0).min(255.0) as u8, g as u8, (g + (-e).max(0.0) * 165.0).min(255.0) as u8])
                });
                heat.save(format!("{}/{}-diff.png", a[4], c.name)).unwrap();
            }
        }
    }
}
