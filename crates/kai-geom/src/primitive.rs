use crate::{GeomError, Material, Mesh, Part};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// 界が自分で作る基本形状。原点は中心、単位はメートル。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Primitive {
    Box {
        size: [f32; 3],
    },
    Sphere {
        radius: f32,
        #[serde(default = "seg")]
        segments: u32,
    },
    Cylinder {
        radius: f32,
        height: f32,
        #[serde(default = "seg")]
        segments: u32,
    },
    /// XZ 平面。表は +Y
    Plane {
        size: [f32; 2],
    },
    /// 針葉樹。原点は根元。材質は形と一緒に決まる (形式 2)
    Conifer {
        height: f32,
        #[serde(default)]
        seed: u32,
        #[serde(default)]
        snow: f32,
    },
    /// 岩。原点は中心で、寸法はおよその値 (形式 2)
    Rock {
        size: [f32; 3],
        #[serde(default)]
        seed: u32,
        #[serde(default)]
        snow: f32,
    },
}

fn seg() -> u32 {
    48
}

impl Primitive {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Box { .. } => "箱",
            Self::Sphere { .. } => "球",
            Self::Cylinder { .. } => "円柱",
            Self::Plane { .. } => "平面",
            Self::Conifer { .. } => "針葉樹",
            Self::Rock { .. } => "岩",
        }
    }

    /// 形が自然物で、外形が式から正確には決まらないもの。
    pub fn is_natural(&self) -> bool {
        matches!(self, Self::Conifer { .. } | Self::Rock { .. })
    }

    /// 理論上の外形寸法。自然物ではおよその値。
    pub fn nominal_size(&self) -> [f32; 3] {
        match *self {
            Self::Conifer { height, .. } => [height * 0.45, height, height * 0.45],
            Self::Rock { size, .. } => size,
            Self::Box { size } => size,
            Self::Sphere { radius, .. } => [radius * 2.0; 3],
            Self::Cylinder { radius, height, .. } => [radius * 2.0, height, radius * 2.0],
            Self::Plane { size } => [size[0], 0.0, size[1]],
        }
    }

    pub fn check(&self) -> Result<(), GeomError> {
        let len = |v: f32| v.is_finite() && (1.0e-5..=1.0e5).contains(&v);
        let (dims, segments): (Vec<f32>, u32) = match *self {
            Self::Box { size } => (size.to_vec(), 48),
            Self::Sphere { radius, segments } => (vec![radius], segments),
            Self::Cylinder { radius, height, segments } => (vec![radius, height], segments),
            Self::Plane { size } => (size.to_vec(), 48),
            Self::Conifer { height, .. } => (vec![height], 48),
            Self::Rock { size, .. } => (size.to_vec(), 48),
        };
        if let Self::Conifer { snow, .. } | Self::Rock { snow, .. } = self
            && !(0.0..=1.0).contains(snow)
        {
            return Err(GeomError::new("invalid_argument", "雪の量は 0〜1 で指定してください"));
        }
        if !dims.into_iter().all(len) {
            return Err(GeomError::new("invalid_argument", "寸法は 0.00001〜100000 m で指定してください"));
        }
        // 4 の倍数なら頂点が軸の上に乗り、外形寸法が半径と正確に一致する
        if !(4..=512).contains(&segments) || segments % 4 != 0 {
            return Err(GeomError::new("invalid_argument", "分割数は 4〜512 の 4 の倍数で指定してください"));
        }
        Ok(())
    }

    /// 部品に分かれた形。自然物は自分の材質を持ち、ほかは `material` を使う。
    pub fn parts(&self, material: &Material) -> Result<Vec<Part>, GeomError> {
        self.check()?;
        Ok(match *self {
            Self::Conifer { height, seed, snow } => crate::nature::conifer(height, seed, snow),
            Self::Rock { size, seed, snow } => crate::nature::rock(size, seed, snow),
            _ => vec![Part {
                name: self.label().into(),
                parent: None,
                object: None,
                mesh: self.build()?,
                material: material.clone(),
                textures: Default::default(),
            }],
        })
    }

    /// 1 つの面でできた形。自然物は `parts` を使う。
    pub fn build(&self) -> Result<Mesh, GeomError> {
        self.check()?;
        Ok(match *self {
            Self::Conifer { .. } | Self::Rock { .. } => {
                return Err(GeomError::new("unsupported", "この形は、材質の違う部品に分かれます"));
            }
            Self::Box { size } => cuboid(size),
            Self::Sphere { radius, segments } => sphere(radius, segments),
            Self::Cylinder { radius, height, segments } => cylinder(radius, height, segments),
            Self::Plane { size } => plane(size),
        })
    }
}

fn quad(m: &mut Mesh, corners: [[f32; 3]; 4], n: [f32; 3]) {
    let b = m.positions.len() as u32;
    m.positions.extend(corners);
    m.normals.extend([n; 4]);
    m.uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    m.indices.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
}

fn cuboid(s: [f32; 3]) -> Mesh {
    let [x, y, z] = s.map(|v| v * 0.5);
    let mut m = Mesh::default();
    quad(&mut m, [[-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]], [0.0, 0.0, 1.0]);
    quad(&mut m, [[x, -y, -z], [-x, -y, -z], [-x, y, -z], [x, y, -z]], [0.0, 0.0, -1.0]);
    quad(&mut m, [[x, -y, z], [x, -y, -z], [x, y, -z], [x, y, z]], [1.0, 0.0, 0.0]);
    quad(&mut m, [[-x, -y, -z], [-x, -y, z], [-x, y, z], [-x, y, -z]], [-1.0, 0.0, 0.0]);
    quad(&mut m, [[-x, y, z], [x, y, z], [x, y, -z], [-x, y, -z]], [0.0, 1.0, 0.0]);
    quad(&mut m, [[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]], [0.0, -1.0, 0.0]);
    m
}

fn plane(s: [f32; 2]) -> Mesh {
    let [x, z] = s.map(|v| v * 0.5);
    let mut m = Mesh::default();
    quad(&mut m, [[-x, 0.0, z], [x, 0.0, z], [x, 0.0, -z], [-x, 0.0, -z]], [0.0, 1.0, 0.0]);
    m
}

/// i 番目の分割の (cos, sin)。軸の上では丸め誤差の無い 0 と ±1 を返す。
fn circle(i: u32, n: u32) -> (f32, f32) {
    match (i % n) * 4 {
        0 => (1.0, 0.0),
        q if q == n => (0.0, 1.0),
        q if q == 2 * n => (-1.0, 0.0),
        q if q == 3 * n => (0.0, -1.0),
        _ => {
            let (s, c) = (i as f32 / n as f32 * TAU).sin_cos();
            (c, s)
        }
    }
}

fn sphere(r: f32, seg: u32) -> Mesh {
    let rings = seg / 2;
    let mut m = Mesh::default();
    for j in 0..=rings {
        let (ring, y) = if j == 0 {
            (0.0, 1.0)
        } else if j == rings {
            (0.0, -1.0)
        } else if j * 2 == rings {
            (1.0, 0.0)
        } else {
            (j as f32 / rings as f32 * PI).sin_cos()
        };
        for i in 0..=seg {
            let (c, s) = circle(i, seg);
            let n = [ring * c, y, -ring * s];
            m.positions.push(n.map(|v| v * r));
            m.normals.push(n);
            m.uvs.push([i as f32 / seg as f32, j as f32 / rings as f32]);
        }
    }
    let w = seg + 1;
    for j in 0..rings {
        for i in 0..seg {
            let a = j * w + i;
            let b = a + w;
            // 極では 1 枚だけ張り、縮退面を作らない
            if j != rings - 1 {
                m.indices.extend([a, b, b + 1]);
            }
            if j != 0 {
                m.indices.extend(if j == rings - 1 { [a, b, a + 1] } else { [a, b + 1, a + 1] });
            }
        }
    }
    m
}

fn cylinder(r: f32, h: f32, seg: u32) -> Mesh {
    let y = h * 0.5;
    let mut m = Mesh::default();
    for i in 0..=seg {
        let (c, s) = circle(i, seg);
        for (yy, v) in [(-y, 1.0), (y, 0.0)] {
            m.positions.push([r * c, yy, -r * s]);
            m.normals.push([c, 0.0, -s]);
            m.uvs.push([i as f32 / seg as f32, v]);
        }
    }
    for i in 0..seg {
        let a = i * 2;
        m.indices.extend([a, a + 2, a + 3, a, a + 3, a + 1]);
    }
    for (yy, ny) in [(y, 1.0), (-y, -1.0)] {
        let base = m.positions.len() as u32;
        m.positions.push([0.0, yy, 0.0]);
        m.normals.push([0.0, ny, 0.0]);
        m.uvs.push([0.5, 0.5]);
        for i in 0..seg {
            let (c, s) = circle(i, seg);
            m.positions.push([r * c, yy, -r * s]);
            m.normals.push([0.0, ny, 0.0]);
            m.uvs.push([0.5 + c * 0.5, 0.5 - s * 0.5]);
        }
        for i in 0..seg {
            let (p, q) = (base + 1 + i, base + 1 + (i + 1) % seg);
            m.indices.extend(if ny > 0.0 { [base, p, q] } else { [base, q, p] });
        }
    }
    m
}
