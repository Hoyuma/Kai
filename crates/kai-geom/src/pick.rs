use crate::{Model, measure::bounds_of};
use glam::{Mat4, Vec3};

/// 光線とモデルの最も近い交点までの距離。`dir` はワールドの向き。
pub fn raycast(model: &Model, world: Mat4, origin: Vec3, dir: Vec3) -> Option<f32> {
    let inv = world.inverse();
    if !inv.is_finite() {
        return None;
    }
    let (o, d) = (inv.transform_point3(origin), inv.transform_vector3(dir));
    let mut best: Option<f32> = None;
    for part in &model.parts {
        let Some(b) = bounds_of(&part.mesh, Mat4::IDENTITY) else { continue };
        if !hits_box(o, d, b.min.into(), b.max.into()) {
            continue;
        }
        let p = &part.mesh.positions;
        for t in part.mesh.indices.as_chunks::<3>().0 {
            let (Some(a), Some(b), Some(c)) = (p.get(t[0] as usize), p.get(t[1] as usize), p.get(t[2] as usize)) else { continue };
            if let Some(h) = triangle(o, d, Vec3::from(*a), Vec3::from(*b), Vec3::from(*c))
                && best.is_none_or(|x| h < x)
            {
                best = Some(h);
            }
        }
    }
    best
}

fn hits_box(o: Vec3, d: Vec3, min: Vec3, max: Vec3) -> bool {
    let inv = d.recip();
    let pad = Vec3::splat(1.0e-4);
    let (a, b) = ((min - pad - o) * inv, (max + pad - o) * inv);
    let near = a.min(b).max_element();
    let far = a.max(b).min_element();
    far >= near.max(0.0)
}

fn triangle(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det == 0.0 {
        return None;
    }
    let s = (o - a) / det;
    let u = s.dot(p);
    let q = s.cross(e1);
    let v = d.dot(q);
    let t = e2.dot(q);
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
}
