//! 一時的な計測。diffuse <置き場> <作品> <世界> <参照の親> <出力>
use kai_core::Kai;
use kai_core::world::{Atmosphere, Frame, Quality, WorldRequest};
use kai_geom::compare::{difference, luminance};
use kai_render::Headless;
use std::sync::Arc;
type Px = Vec<[f32; 3]>;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let split = std::env::var("KAI_SPLIT").is_ok();
    let kai = Kai::new(a[0].clone().into(), "cli");
    let store = kai.open_project(&a[1]).unwrap();
    let (_, s, _) = kai.world(&store, &a[2]).unwrap();
    let mut frame = Frame { haze: None, ..kai.frame(&store, &s, None).unwrap() };
    frame.batches.iter_mut().for_each(|b| b.far = None);
    let gpu = Headless::default();
    let car: std::collections::HashSet<String> = s.nodes.iter().map(|n| n.id.clone()).collect();
    let air = |sun: f32, sky: f32| {
        let o = &frame.atmosphere;
        let mut lighting = o.lighting.clone();
        lighting.sh.iter_mut().flatten().for_each(|v| *v *= sky);
        lighting.specular = lighting.specular.iter().map(|m| m.scaled(sky)).collect();
        let source = Arc::new(o.light_source.scaled(sky));
        let mut sun_ = o.sun;
        sun_.irradiance = sun_.irradiance.map(|v| v * sun);
        Arc::new(Atmosphere { key: format!("{}{sun}{sky}", o.key), background: source.clone(), lighting, sun: sun_, light_source: source })
    };
    let read =
        |m: &str, id: &str| std::fs::read(format!("{}/{m}/{id}.hdr", a[3])).ok().map(|b| kai_geom::sky::read_hdr_pixels(&b).unwrap());
    let names = ["木 日なた", "木 日陰", "地面 日なた", "地面 日陰", "車", "全体"];
    let mut sums = vec![[0.0f32; 3]; 6];
    for c in &s.cameras {
        let Some((w, h, theirs)) = read("ref", &c.id) else { continue };
        let view = c.view(None, s.environment.exposure_ev);
        let shot = |f: &Frame, q| {
            gpu.world(&WorldRequest { frame: f, view, width: w as u32, height: h as u32, quality: q, linear: true }).unwrap()
        };
        // 種類ごとに光る材質へ替えて描き、画素の種類を知る
        let mut only = Frame { id: u64::MAX - 7, lights: vec![], atmosphere: air(0.0, 0.0), ..frame.clone() };
        for b in &mut only.batches {
            let kind = if b.owners.iter().any(|o| car.contains(o)) {
                2
            } else if b.owners.iter().all(|o| o.is_empty()) {
                1
            } else {
                0
            };
            b.materials = b
                .model
                .parts
                .iter()
                .map(|p| kai_geom::Material {
                    emissive: std::array::from_fn(|k| if k == kind { 1.0 } else { 0.0 }),
                    roughness: 1.0,
                    clearcoat: 0.0,
                    ..p.material.clone()
                })
                .collect();
        }
        let ids = shot(&only, Quality::Draft).1.unwrap();
        let sun0 = read("sun0", &c.id).unwrap().2;
        let kind: Vec<usize> = ids
            .iter()
            .zip(&sun0)
            .zip(&theirs)
            .map(|((i, d), t)| {
                let lit = luminance(*d) > 0.25 * luminance(*t);
                if i[2] > 0.9 {
                    4
                } else if i[0] > 0.9 {
                    usize::from(!lit)
                } else if i[1] > 0.9 {
                    2 + usize::from(!lit)
                } else {
                    9
                }
            })
            .collect();
        let cut = |v: &Px, k: usize| -> Px { v.iter().zip(&kind).filter(|(_, x)| k == 5 || **x == k).map(|(p, _)| *p).collect() };
        let q = match std::env::var("KAI_Q").as_deref() {
            Ok("d") => Quality::Draft,
            Ok("s") => Quality::Standard,
            _ => Quality::High,
        };
        let (px, linear, _, problems) = shot(&frame, q);
        assert!(problems.is_empty(), "{problems:?}");
        let ours = linear.unwrap();
        std::fs::create_dir_all(&a[4]).unwrap();
        image::RgbaImage::from_raw(w as u32, h as u32, px).unwrap().save(format!("{}/{}.png", a[4], c.name)).unwrap();
        let mut row = String::new();
        for k in 0..6 {
            let (x, y) = (cut(&ours, k), cut(&theirs, k));
            if x.len() < 500 {
                row += " | -";
                continue;
            }
            let d = difference(&x, &y, x.len()).unwrap();
            row += &format!(" | {:.3} {:.2} {:+.2}", d.median_abs_ev, d.p95_abs_ev, d.bias_ev);
            for (s, v) in sums[k].iter_mut().zip([d.median_abs_ev, d.p95_abs_ev, d.bias_ev]) {
                *s += v / 5.0;
            }
        }
        println!("{}{row}", c.name);
        if split {
            let (sky0, sky) = (read("sky0", &c.id).unwrap().2, read("sky", &c.id).unwrap().2);
            let mine = |sun, sky| shot(&Frame { id: u64::MAX - 9, atmosphere: air(sun, sky), ..frame.clone() }, q).1.unwrap();
            let (msun, msky) = (mine(1.0, 0.0), mine(0.0, 1.0));
            for k in 0..5 {
                let m = |v: &Px| {
                    let c = cut(v, k);
                    c.iter().map(|p| luminance(*p)).sum::<f32>() / c.len().max(1) as f32 * 1000.0
                };
                let n = kind.iter().filter(|x| **x == k).count();
                if n < 500 {
                    continue;
                }
                let (f, d0, s0, s1) = (m(&theirs), m(&sun0), m(&sky0), m(&sky));
                println!(
                    "    {} {:.0}%: Cycles 計 {f:.1} = 太陽直 {d0:.1} + 空直 {s0:.1} + 空の跳ね返り {:.1} + 太陽の跳ね返り {:.1} | 界 計 {:.1} = 太陽 {:.1} + 空 {:.1}",
                    names[k],
                    n as f32 * 100.0 / kind.len() as f32,
                    s1 - s0,
                    f - s1 - d0,
                    m(&ours),
                    m(&msun),
                    m(&msky)
                );
            }
        }
    }
    println!(
        "平均 {}",
        (0..6).map(|k| format!("| {} {:.3} {:.2} {:+.2}", names[k], sums[k][0], sums[k][1], sums[k][2])).collect::<String>()
    );
}
