// 世界の描画 (ADR 0013)。式の出典:
//   GGX / Smith / Schlick、split-sum と環境の段: Karis 2013
//   反射の多重散乱: Fdez-Agüera 2019 の近似 / 遮蔽: Jimenez ほか 2016 (GTAO) 式 7・10
//   色の変換: Khronos PBR Neutral / クリアコート: KHR_materials_clearcoat
const PI = 3.14159265;

// 写しの中を進む刻み。6 cm から始めて、12 回で 130 m 先まで
const STEPS = 12;
const GROW = 1.9;

struct Frame {
  view_proj: mat4x4f,
  cascades: array<mat4x4f, 4>,
  // 段ごとの (終わりの距離, 1 画素の大きさ m, 0, 0)
  splits: array<vec4f, 4>,
  eye: vec4f,
  right: vec4f,   // w: 横の画角の tan
  up: vec4f,      // w: 縦の画角の tan
  forward: vec4f, // w: 手前の限界
  sun_dir: vec4f, // w: 太陽の円盤を描くか
  sun: vec4f,     // w: 露出の倍率
  sh: array<vec4f, 9>,
  haze: vec4f,    // 地上の濃さ 1/m, 高さ m, 使うか, 反射の段の数 - 1
  size: vec4f,    // 幅, 高さ, AO を使うか, ライトの数
};
struct Light { place: vec4f, color: vec4f, dir: vec4f };
struct Instance { world: mat4x4f, normal: mat3x3f };
struct Material {
  base: vec4f,
  emissive: vec4f, // w: 透け方 (0 不透明, 1 切り抜き, 2 半透明)
  params: vec4f,   // 金属, 粗さ, クリアコート, その粗さ
  maps: vec4f,     // 法線の強さ, occlusion の効き, 透過の近似アルファ (0 は使わない), 0
  sets: vec4u,     // テクスチャごとに UV1 を使うか (ビット)、テクスチャがあるか (ビット)
};
@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read> visible: array<u32>;
@group(3) @binding(0) var<uniform> m: Material;
@group(1) @binding(1) var t_base: texture_2d<f32>;
@group(1) @binding(2) var s_base: sampler;
@group(1) @binding(3) var t_rough: texture_2d<f32>;
@group(1) @binding(4) var s_rough: sampler;
@group(1) @binding(5) var t_normal: texture_2d<f32>;
@group(1) @binding(6) var s_normal: sampler;
@group(1) @binding(7) var t_occlusion: texture_2d<f32>;
@group(1) @binding(8) var s_occlusion: sampler;
@group(1) @binding(9) var t_emissive: texture_2d<f32>;
@group(1) @binding(10) var s_emissive: sampler;
@group(2) @binding(0) var shadow_map: texture_depth_2d_array;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(2) @binding(2) var env: texture_2d<f32>;
@group(2) @binding(3) var background: texture_2d<f32>;
@group(2) @binding(4) var env_sampler: sampler;
@group(2) @binding(5) var brdf: texture_2d<f32>;
@group(2) @binding(6) var brdf_sampler: sampler;
@group(2) @binding(7) var<uniform> lights: array<Light, 64>;
@group(2) @binding(8) var ao_map: texture_2d<f32>;
// 近くの写し: xyz は撮った位置、w は効かせる割合
@group(2) @binding(9) var<uniform> probes: array<vec4f, 8>;
// 色と、撮った位置からの距離の逆数。粗さごとの段を持つ
@group(2) @binding(10) var near_map: texture_cube_array<f32>;
// 空の見え方を数えた、拡散の環境光。w は奥行き
@group(2) @binding(11) var open_map: texture_2d<f32>;
@group(2) @binding(12) var lamp_map: texture_depth_cube_array;
// 影のパスだけが使う
@group(2) @binding(0) var<uniform> cascade: vec4u;

struct V {
  @builtin(position) clip: vec4f,
  @location(0) world: vec3f,
  @location(1) normal: vec3f,
  @location(2) uv0: vec2f,
  @location(3) uv1: vec2f,
  // 使う写しの番号 + 1。0 は無し
  @location(4) @interpolate(flat) probe: u32,
};
struct In { @location(0) p: vec3f, @location(1) n: vec3f, @location(2) uv0: vec2f, @location(3) uv1: vec2f };

@vertex fn vs_mesh(v: In, @builtin(instance_index) i: u32) -> V {
  let o = instances[visible[i] & 0xffffffu];
  let w = o.world * vec4f(v.p, 1.0);
  return V(f.view_proj * w, w.xyz, o.normal * v.n, v.uv0, v.uv1, visible[i] >> 24u);
}
struct S { @builtin(position) clip: vec4f, @location(0) uv0: vec2f, @location(1) uv1: vec2f };
@vertex fn vs_lamp(v: In, @builtin(instance_index) i: u32) -> S {
  var c = f.view_proj * instances[visible[i] & 0xffffffu].world * vec4f(v.p, 1.0);
  c.z = c.w - c.z;
  return S(c, v.uv0, v.uv1);
}

// 立方体の各面で奥行きになる成分を使う。地図の 1 画素分、法線の側へ寄せる。
fn lamp_visible(slot: f32, to: vec3f, normal: vec3f) -> f32 {
  let offset = 2.0 * length(to) / f32(textureDimensions(lamp_map).x);
  let ray = normal * offset - to;
  let d = max(abs(ray.x), max(abs(ray.y), abs(ray.z)));
  if (d <= 0.05) { return 1.0; }
  return textureSampleCompareLevel(lamp_map, shadow_sampler, ray * vec3f(1.0, 1.0, -1.0), i32(slot) - 1, 1.0 - 0.05 / d);
}

@vertex fn vs_shadow(v: In, @builtin(instance_index) i: u32) -> S {
  var c = f.cascades[cascade.x] * instances[visible[i] & 0xffffffu].world * vec4f(v.p, 1.0);
  // 範囲より手前にある物の影も落とす
  c.z = max(c.z, 0.0);
  return S(c, v.uv0, v.uv1);
}

fn pick(k: u32, uv0: vec2f, uv1: vec2f) -> vec2f { return select(uv0, uv1, ((m.sets.x >> k) & 1u) == 1u); }
fn has(k: u32) -> bool { return ((m.sets.y >> k) & 1u) == 1u; }

@fragment fn fs_shadow_mask(v: S) {
  if (textureSample(t_base, s_base, pick(0u, v.uv0, v.uv1)).a * m.base.a < 0.5) { discard; }
}

// ---- AO の下ごしらえ: 法線と奥行き ----
@fragment fn fs_depth(v: V, @builtin(front_facing) front: bool) -> @location(0) vec4f {
  let a = textureSample(t_base, s_base, pick(0u, v.uv0, v.uv1)).a * m.base.a;
  if (m.emissive.w > 0.5 && m.emissive.w < 1.5 && a < 0.5) { discard; }
  var n = normalize(v.normal);
  if (!front) { n = -n; }
  return vec4f(n, dot(v.world - f.eye.xyz, f.forward.xyz));
}

fn to_env(d: vec3f) -> vec2f { return vec2f(atan2(d.z, d.x) / (2.0 * PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI); }
fn env_at(d: vec3f, rough: f32) -> vec3f { return textureSampleLevel(env, env_sampler, to_env(d), rough * f.haze.w).rgb; }
// 写しの中を光線に沿って進み、映る点を探す。写しは距離も持つので、撮った位置と違う所からでもずれない。
// 返すのは (写しの中で見る向き, 信じてよい割合)
fn near_hit(k: u32, world: vec3f, r: vec3f) -> vec4f {
  let x = world - probes[k].xyz;
  var a = 0.0;
  var b = 0.0;
  var t = 0.06;
  for (var i = 0; i < STEPS; i++) {
    let p = x + r * t;
    if (length(p) * textureSampleLevel(near_map, env_sampler, p, k, 0.0).a > 1.0) { b = t; break; }
    a = t;
    t *= GROW;
  }
  if (b == 0.0) { return vec4f(x + r * a, 1.0); }
  for (var i = 0; i < 6; i++) {
    let c = (a + b) * 0.5;
    let p = x + r * c;
    if (length(p) * textureSampleLevel(near_map, env_sampler, p, k, 0.0).a > 1.0) { b = c; } else { a = c; }
  }
  let p = x + r * b;
  // 物の裏へ回り込んだ光線では、面と合う点が見つからない
  let miss = length(p) * textureSampleLevel(near_map, env_sampler, p, k, 0.0).a - 1.0;
  return vec4f(p, 1.0 - smoothstep(0.1, 0.4, miss));
}
// 反射で見えるもの。写しがあれば写しから、無ければ空から
fn around(k: u32, world: vec3f, r: vec3f, rough: f32) -> vec3f {
  var c = env_at(r, rough);
  if (k > 0u) {
    let hit = near_hit(k - 1u, world, r);
    let level = rough * f32(textureNumLevels(near_map) - 1u);
    c = mix(c, textureSampleLevel(near_map, env_sampler, hit.xyz, k - 1u, level).rgb, hit.w * probes[k - 1u].w);
  }
  return c;
}
fn sh_at(n: vec3f) -> vec3f {
  let c = f.sh[0].rgb * 0.282095 + (f.sh[1].rgb * n.y + f.sh[2].rgb * n.z + f.sh[3].rgb * n.x) * 0.488603
    + (f.sh[4].rgb * n.x * n.y + f.sh[5].rgb * n.y * n.z + f.sh[7].rgb * n.x * n.z) * 1.092548
    + f.sh[6].rgb * 0.315392 * (3.0 * n.z * n.z - 1.0) + f.sh[8].rgb * 0.546274 * (n.x * n.x - n.y * n.y);
  return max(c, vec3f(0.0));
}

fn shadow_in(k: u32, world: vec3f, n: vec3f) -> f32 {
  let texel = f.splits[k].y;
  // 光に沿った面ほど、法線の向きへ大きくずらす
  let slope = 1.0 - clamp(dot(n, f.sun_dir.xyz), 0.0, 1.0);
  let p = f.cascades[k] * vec4f(world + n * texel * (0.5 + 1.0 * slope), 1.0);
  let uv = p.xy * vec2f(0.5, -0.5) + 0.5;
  if (any(uv < vec2f(0.002)) || any(uv > vec2f(0.998)) || p.z >= 1.0) { return 1.0; }
  let step = 1.0 / f32(textureDimensions(shadow_map).x);
  var s = 0.0;
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      s += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2f(f32(x), f32(y)) * step, k, p.z);
    }
  }
  return s / 9.0;
}
fn sunlit(world: vec3f, n: vec3f) -> f32 {
  let d = dot(world - f.eye.xyz, f.forward.xyz);
  for (var k = 0u; k < 4u; k++) {
    let end = f.splits[k].x;
    if (d < end) {
      let s = shadow_in(k, world, n);
      // 段の境目をなじませる
      let t = smoothstep(end * 0.88, end, d);
      if (t > 0.0 && k < 3u) { return mix(s, shadow_in(k + 1u, world, n), t); }
      return s;
    }
  }
  return 1.0;
}

fn ggx(nh: f32, a: f32) -> f32 {
  let d = nh * nh * (a * a - 1.0) + 1.0;
  return a * a / (PI * d * d);
}
fn smith(nl: f32, nv: f32, a: f32) -> f32 {
  return 0.5 / max(nl * sqrt(nv * nv * (1.0 - a * a) + a * a) + nv * sqrt(nl * nl * (1.0 - a * a) + a * a), 1e-5);
}

struct Surface { diffuse: vec3f, f0: vec3f, a: f32, boost: vec3f, coat: f32, coat_a: f32, n: vec3f, coat_n: vec3f, e: vec3f, nv: f32 };
// 光 1 つ分。x: 拡散、y: 反射 に分けて返す (半透明では拡散だけが薄くなる)
struct Lit { diffuse: vec3f, specular: vec3f };
fn direct(s: Surface, l: vec3f, light: vec3f) -> Lit {
  let h = normalize(s.e + l);
  let nl = max(dot(s.n, l), 0.0);
  let vh = max(dot(s.e, h), 0.0);
  let fr = s.f0 + (1.0 - s.f0) * pow(1.0 - vh, 5.0);
  let spec = ggx(max(dot(s.n, h), 0.0), s.a) * smith(nl, s.nv, s.a) * fr * s.boost;
  let cl = max(dot(s.coat_n, l), 0.0);
  let cf = s.coat * (0.04 + 0.96 * pow(1.0 - vh, 5.0));
  let coat = ggx(max(dot(s.coat_n, h), 0.0), s.coat_a) * smith(cl, max(dot(s.coat_n, s.e), 1e-4), s.coat_a) * cf;
  return Lit(s.diffuse / PI * (1.0 - fr) * nl * light * (1.0 - cf), (spec * nl * (1.0 - cf) + coat * cl) * light);
}

fn haze_depth(d: f32, dy: f32) -> f32 {
  let k = dy / f.haze.y;
  let g = select((1.0 - exp(-k)) / k, 1.0 - k * 0.5, abs(k) < 1e-3);
  return f.haze.x * exp(-max(f.eye.y, -2.0 * f.haze.y) / f.haze.y) * d * g;
}
// 遠くほど、地平線の空の色と、太陽の光の散りに近づく
fn hazed(c: vec3f, dir: vec3f, distance: f32) -> vec3f {
  if (f.haze.z < 0.5) { return c; }
  let through = exp(-haze_depth(distance, dir.y * distance));
  let side = normalize(vec3f(dir.x, max(dir.y, 0.03), dir.z));
  let g = 0.6;
  let phase = (1.0 - g * g) / (4.0 * PI * pow(1.0 + g * g - 2.0 * g * dot(dir, f.sun_dir.xyz), 1.5));
  return c * through + (env_at(side, 0.5) + f.sun.rgb * phase) * (1.0 - through);
}

fn ao_at(clip: vec2f, depth: f32) -> f32 {
  if (f.size.z < 0.5) { return 1.0; }
  // 半分の解像度なので、奥行きの近い画素だけを混ぜる
  let p = clip * 0.5 - 0.5;
  let b = floor(p);
  let t = p - b;
  let top = vec2i(textureDimensions(ao_map)) - 1;
  var sum = 0.0;
  var weight = 0.0;
  for (var k = 0; k < 4; k++) {
    let o = vec2i(k & 1, k >> 1);
    let v = textureLoad(ao_map, clamp(vec2i(b) + o, vec2i(0), top), 0);
    let near = select(1.0 - t, t, vec2<bool>(o.x == 1, o.y == 1));
    let w = near.x * near.y * exp(-abs(v.y - depth) / (0.02 * depth + 0.01)) + 1e-5;
    sum += v.x * w;
    weight += w;
  }
  return sum / weight;
}

// 半分の解像度なので、奥行きの近い画素だけを混ぜる。w が 0 なら使えない
fn open_at(clip: vec2f, depth: f32) -> vec4f {
  let top = vec2i(textureDimensions(open_map)) - 1;
  if (top.x < 1) { return vec4f(0.0); }
  let p = clip * 0.5 - 0.5;
  let b = floor(p);
  let t = p - b;
  var sum = vec3f(0.0);
  var weight = 0.0;
  for (var k = 0; k < 4; k++) {
    let o = vec2i(k & 1, k >> 1);
    let v = textureLoad(open_map, clamp(vec2i(b) + o, vec2i(0), top), 0);
    let near = select(1.0 - t, t, vec2<bool>(o.x == 1, o.y == 1));
    let w = near.x * near.y * exp(-abs(v.w - depth) / (0.02 * depth + 0.01)) + 1e-5;
    sum += v.rgb * w;
    weight += w;
  }
  // 奥行きの合う画素が無い (半透明など) なら使わない
  return vec4f(sum / weight, select(0.0, 1.0, weight > 1e-3));
}

@fragment fn fs_mesh(v: V, @builtin(front_facing) front: bool) -> @location(0) vec4f {
  let base_t = textureSample(t_base, s_base, pick(0u, v.uv0, v.uv1));
  let rough_t = textureSample(t_rough, s_rough, pick(1u, v.uv0, v.uv1));
  let uvn = pick(2u, v.uv0, v.uv1);
  let normal_t = textureSample(t_normal, s_normal, uvn).xyz * 2.0 - 1.0;
  let occlusion_t = textureSample(t_occlusion, s_occlusion, pick(3u, v.uv0, v.uv1)).r;
  let emissive_t = textureSample(t_emissive, s_emissive, pick(4u, v.uv0, v.uv1)).rgb;
  let dp1 = dpdx(v.world);
  let dp2 = dpdy(v.world);
  let du1 = dpdx(uvn);
  let du2 = dpdy(uvn);

  let base = m.base * base_t;
  var alpha = 1.0;
  let spread = fwidth(base.a);
  if (m.emissive.w > 1.5) {
    alpha = select(base.a, m.maps.z, m.maps.z > 0.0);
  } else if (m.emissive.w > 0.5) {
    // 切り抜きの縁を、MSAA の標本の数に振り分ける
    alpha = clamp((base.a - 0.5) / max(spread, 1e-4) + 0.5, 0.0, 1.0);
    if (alpha <= 0.0) { discard; }
  }

  let to_eye = f.eye.xyz - v.world;
  let distance = length(to_eye);
  let e = to_eye / distance;
  var ng = normalize(v.normal);
  if (!front) { ng = -ng; }
  var n = ng;
  if (has(2u)) {
    // 接線は UV の変わり方から求める。+Y は画像の上 (V の減る向き)
    let q1 = cross(dp2, ng);
    let q2 = cross(ng, dp1);
    let t = q1 * du1.x + q2 * du2.x;
    let b = -(q1 * du1.y + q2 * du2.y);
    let k = max(dot(t, t), dot(b, b));
    if (k > 0.0) {
      // 画面の縦は下向きなので、面の向きに合わせて符号を直す
      let r = inverseSqrt(k) * sign(dot(cross(dp1, dp2), ng));
      n = normalize(t * r * normal_t.x * m.maps.x + b * r * normal_t.y * m.maps.x + ng * max(normal_t.z, 0.05));
    }
  }
  // 1 画素の中で法線が大きく変わる所は、粗さを上げてちらつきを抑える
  let dn = dpdx(n) * dpdx(n) + dpdy(n) * dpdy(n);
  let vary = min(0.25 * (dn.x + dn.y + dn.z), 0.18);

  let metallic = clamp(m.params.x * rough_t.b, 0.0, 1.0);
  let rough = clamp(m.params.y * rough_t.g, 0.03, 1.0);
  var s: Surface;
  s.a = clamp(sqrt(rough * rough * rough * rough + vary), 0.001, 1.0);
  let rr = sqrt(s.a);
  s.f0 = mix(vec3f(0.04), base.rgb, metallic);
  s.diffuse = base.rgb * (1.0 - metallic);
  s.n = n;
  s.coat_n = ng;
  s.e = e;
  s.nv = clamp(dot(n, e), 1e-4, 1.0);
  s.coat = m.params.z;
  s.coat_a = max(m.params.w * m.params.w, 0.002);
  let ab = textureSampleLevel(brdf, brdf_sampler, vec2f(s.nv, rr), 0.0).rg;
  let ess = ab.x + ab.y;
  s.boost = 1.0 + s.f0 * (1.0 / max(ess, 0.1) - 1.0);

  // 太陽
  let sun = f.sun.rgb * sunlit(v.world, ng) * smoothstep(-0.02, 0.06, dot(ng, f.sun_dir.xyz));
  var lit = direct(s, f.sun_dir.xyz, sun);
  // 点・スポット光。place.w は影の番号 + 1、または影なしの 0。
  for (var i = 0u; i < u32(f.size.w); i++) {
    let L = lights[i];
    let to = L.place.xyz - v.world;
    let d2 = max(dot(to, to), 1e-4);
    let l = to * inverseSqrt(d2);
    var k = 1.0 / d2;
    if (L.color.w > 0.5) { k *= smoothstep(L.dir.w, mix(L.dir.w, 1.0, 0.15), dot(-l, L.dir.xyz)); }
    // 露出を掛けても白の 0.05% に満たない光と、裏からの光は、計算しても見えない
    if (max(L.color.r, max(L.color.g, L.color.b)) * k * f.sun.w < 0.0005 || (dot(n, l) <= 0.0 && dot(ng, l) <= 0.0)) { continue; }
    if (L.place.w > 0.0) { k *= lamp_visible(L.place.w, to, ng); }
    let r = direct(s, l, L.color.rgb * k);
    lit.diffuse += r.diffuse;
    lit.specular += r.specular;
  }

  // 環境光
  let depth = dot(v.world - f.eye.xyz, f.forward.xyz);
  let ao = min(ao_at(v.clip.xy, depth), mix(1.0, occlusion_t, m.maps.y));
  let bounce = max(vec3f(ao), ((ao * (2.0404 * s.diffuse - 0.3324) - (4.7951 * s.diffuse - 0.6417)) * ao + (2.7552 * s.diffuse + 0.6903)) * ao);
  let so = clamp(pow(s.nv + ao, exp2(-16.0 * s.a - 1.0)) - 1.0 + ao, 0.0, 1.0);
  let single = s.f0 * ab.x + ab.y;
  let favg = s.f0 + (1.0 - s.f0) / 21.0;
  let many = single * favg / (1.0 - (1.0 - ess) * favg) * (1.0 - ess);
  var irradiance = sh_at(n);
  var open_light = open_at(v.clip.xy, depth);
  if (v.probe > 0u && open_light.w > 0.0) {
    // 写しを持つ物は、周りの本当の明るさを一番粗い段から取る
    let k = v.probe - 1u;
    let around_it = textureSampleLevel(near_map, env_sampler, ng, k, f32(textureNumLevels(near_map) - 1u)).rgb;
    open_light = vec4f(mix(open_light.rgb, around_it, probes[k].w), 1.0);
  }
  if (open_light.w > 0.0) {
    // 法線マップの凹凸は、遮りのない空での明るさの比で掛ける
    irradiance = open_light.rgb * clamp(irradiance / max(sh_at(ng), vec3f(1e-6)), vec3f(0.0), vec3f(4.0));
  }
  let cf = s.coat * (0.04 + 0.96 * pow(1.0 - max(dot(ng, e), 0.0), 5.0));
  lit.diffuse += s.diffuse * (1.0 - single - many) * irradiance * bounce * (1.0 - cf);
  // 鏡のような面では、反射の向きが面の下へ潜らないようにする
  var refl = reflect(-e, n);
  refl = normalize(refl + ng * max(0.0, 0.02 - dot(refl, ng)));
  // 粗い面の反射も、空の見えない分だけ暗くする。写しを持つ物には、近くの物がもう映っている
  let seen = clamp(dot(open_light.rgb, vec3f(1.0)) / max(dot(sh_at(ng), vec3f(1.0)), 1e-6), 0.0, 1.0);
  lit.specular += (around(v.probe, v.world, refl, rr) * single * select(1.0, seen, v.probe == 0u && open_light.w > 0.0) + irradiance * many) * so * (1.0 - cf);
  // 曲がった面では 1 画素に広い範囲が映るので、塗膜でも同じだけ粗くしてちらつきを抑える
  let coat_rough = pow(clamp(pow(m.params.w, 4.0) + vary, 0.0, 1.0), 0.25);
  if (cf > 0.0) { lit.specular += around(v.probe, v.world, reflect(-e, ng), coat_rough) * cf * so; }

  // 透過する割合だけ拡散成分を除く。覆いの近似と鏡面反射は独立。
  let diffuse_weight = select(select(1.0, alpha, m.emissive.w > 1.5), 1.0 - m.maps.w, m.maps.z > 0.0);
  var c = lit.diffuse * diffuse_weight + lit.specular + m.emissive.rgb * emissive_t * (1.0 - cf);
  if (m.emissive.w > 1.5) {
    // 反射は、透けている所にもそのまま残る。色はすでに掛けてあるので、奥を (1 - alpha) 倍して足す
    let cover = clamp(alpha + (1.0 - alpha) * max(single.r, max(single.g, single.b)), 0.0, 1.0);
    return vec4f(hazed(c, -e, distance) - (1.0 - cover) * hazed(vec3f(0.0), -e, distance), cover);
  }
  c = hazed(c, -e, distance);
  return vec4f(min(c, vec3f(6.0e4)), alpha);
}

// ---- 画面いっぱいの三角形 ----
struct Q { @builtin(position) clip: vec4f, @location(0) ndc: vec2f };
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> Q {
  let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
  // 奥行きは反転しているので、0 が無限遠
  return Q(vec4f(p, 0.0, 1.0), p);
}
@fragment fn fs_sky(q: Q) -> @location(0) vec4f {
  let d = normalize(f.forward.xyz + f.right.xyz * q.ndc.x * f.right.w + f.up.xyz * q.ndc.y * f.up.w);
  var c = textureSampleLevel(background, env_sampler, to_env(d), 0.0).rgb;
  if (f.sun_dir.w > 0.5) {
    let angle = acos(clamp(dot(d, f.sun_dir.xyz), -1.0, 1.0));
    let r = 0.00465;
    c += f.sun.rgb / (PI * r * r) * (1.0 - smoothstep(r * 0.92, r * 1.08, angle)) * step(0.0, d.y + 0.004);
  }
  // 空の計算にも空気の散乱は入っているので、足すのは霞の層を抜けるまでの分だけ
  let far = min(f.haze.y * 4.0 / max(d.y, 0.02), 60000.0);
  return vec4f(min(hazed(c, d, far), vec3f(6.0e4)), 1.0);
}

// ---- 遮蔽 (GTAO)。半分の解像度 ----
@group(1) @binding(0) var gbuffer: texture_2d<f32>;
@group(1) @binding(1) var<uniform> ao: vec4f; // 半径 m, 向きの数, 刻み, 0
fn place_at(p: vec2i, size: vec2i) -> vec4f {
  let g = textureLoad(gbuffer, clamp(p, vec2i(0), size - 1), 0);
  let ndc = (vec2f(p) + 0.5) / vec2f(size) * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
  // 視点の座標: 右・上・奥
  return vec4f(vec3f(ndc.x * f.right.w, ndc.y * f.up.w, 1.0) * g.w, g.w);
}
fn arc(h: f32, g: f32) -> f32 { return 0.25 * (-cos(2.0 * h - g) + cos(g) + 2.0 * h * sin(g)); }
@fragment fn fs_ao(q: Q) -> @location(0) vec4f {
  let size = vec2i(textureDimensions(gbuffer));
  let p = vec2i(q.clip.xy);
  let g = textureLoad(gbuffer, p, 0);
  if (g.w <= 0.0) { return vec4f(1.0, 1.0e5, 0.0, 0.0); }
  let at = place_at(p, size);
  let n = vec3f(dot(g.xyz, f.right.xyz), dot(g.xyz, f.up.xyz), dot(g.xyz, f.forward.xyz));
  let e = -normalize(at.xyz);
  // 半径を画素に直す。近すぎるときは上限で止める
  let reach = min(ao.x / (at.w * f.up.w) * f32(size.y) * 0.5, f32(size.y) * 0.18);
  if (reach < 1.5) { return vec4f(1.0, at.w, 0.0, 0.0); }
  // 4×4 の画素で向きと位置をずらし、後のぼかしで合わせる
  let cell = u32(p.x & 3) + u32(p.y & 3) * 4u;
  let turn = fract(f32(cell) * 0.61803399 + 0.13);
  let shift = fract(f32(cell) * 0.75487767 + 0.37);
  var sum = 0.0;
  for (var k = 0.0; k < ao.y; k += 1.0) {
    let phi = (k + turn) / ao.y * PI;
    let dir = vec2f(cos(phi), sin(phi));
    let axis = vec3f(dir.x, dir.y, 0.0);
    let ortho = axis - dot(axis, e) * e;
    let normal = normalize(cross(axis, e));
    let proj = n - normal * dot(n, normal);
    let len = length(proj);
    let gamma = sign(dot(ortho, proj)) * acos(clamp(dot(proj, e) / max(len, 1e-5), -1.0, 1.0));
    var h = vec2f(-1.0);
    for (var side = 0; side < 2; side++) {
      let sgn = f32(side) * 2.0 - 1.0;
      for (var j = 0.0; j < ao.z; j += 1.0) {
        let x = (j + shift) / ao.z;
        let step = max(x * x * reach, 1.0 + j);
        let to = place_at(p + vec2i(round(dir * vec2f(1.0, -1.0) * sgn * step)), size);
        if (to.w <= 0.0) { continue; }
        let d = to.xyz - at.xyz;
        let l = length(d);
        // 遠い遮りほど、なかったことにしていく
        let fade = clamp(1.0 - (l / ao.x - 0.4) / 0.6, 0.0, 1.0);
        h[side] = max(h[side], mix(-1.0, dot(d / max(l, 1e-5), e), fade));
      }
    }
    let half_pi = PI * 0.5;
    let low = gamma + max(-acos(h.x) - gamma, -half_pi);
    let high = gamma + min(acos(h.y) - gamma, half_pi);
    sum += len * (arc(low, gamma) + arc(high, gamma));
  }
  return vec4f(clamp(sum / ao.y, 0.03, 1.0), at.w, 0.0, 0.0);
}
@fragment fn fs_ao_blur(q: Q) -> @location(0) vec4f {
  let p = vec2i(q.clip.xy);
  let top = vec2i(textureDimensions(gbuffer)) - 1;
  let c = textureLoad(gbuffer, p, 0);
  var sum = 0.0;
  var weight = 0.0;
  for (var y = -2; y < 2; y++) {
    for (var x = -2; x < 2; x++) {
      let v = textureLoad(gbuffer, clamp(p + vec2i(x, y), vec2i(0), top), 0);
      let w = exp(-abs(v.y - c.y) / (0.015 * c.y + 0.01));
      sum += v.x * w;
      weight += w;
    }
  }
  return vec4f(sum / max(weight, 1e-4), c.y, 0.0, 0.0);
}

// ---- 置いた場所ごとの写し (ADR 0022) ----
struct Face { side: u32, rough: f32, a: f32, b: f32 };
@group(1) @binding(0) var<uniform> face: Face;
@group(1) @binding(1) var shot_color: texture_2d<f32>;
@group(1) @binding(2) var shot_place: texture_2d<f32>;
@group(1) @binding(1) var shot: texture_cube<f32>;
@group(1) @binding(2) var shot_sampler: sampler;
// 立方体の面の上の点の向き。x は右、y は下 (-1〜1)
fn face_dir(p: vec2f) -> vec3f {
  switch face.side {
    case 0u: { return vec3f(1.0, -p.y, -p.x); }
    case 1u: { return vec3f(-1.0, -p.y, p.x); }
    case 2u: { return vec3f(p.x, 1.0, p.y); }
    case 3u: { return vec3f(p.x, -1.0, -p.y); }
    case 4u: { return vec3f(p.x, -p.y, 1.0); }
    default: { return vec3f(-p.x, -p.y, -1.0); }
  }
}
// 立方体の面は左右が逆なので、裏返して入れる
@fragment fn fs_face(q: Q) -> @location(0) vec4f {
  let top = i32(textureDimensions(shot_color).x) - 1;
  let p = vec2i(top - i32(q.clip.x), i32(q.clip.y));
  let d = textureLoad(shot_place, p, 0).w;
  return vec4f(textureLoad(shot_color, p, 0).rgb, select(0.0, 1.0 / (d * length(vec3f(q.ndc, 1.0))), d > 0.0));
}
@fragment fn fs_face_half(q: Q) -> @location(0) vec4f {
  return textureSampleLevel(shot, shot_sampler, face_dir(vec2f(q.ndc.x, -q.ndc.y)), 0.0);
}
// n = v = r と置いた GGX のぼかし。kai-geom の `prefilter` と同じ式
@fragment fn fs_face_blur(q: Q) -> @location(0) vec4f {
  let n = normalize(face_dir(vec2f(q.ndc.x, -q.ndc.y)));
  let t = normalize(cross(select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(n.y) > 0.9), n));
  let b = cross(n, t);
  let a = max(face.rough * face.rough, 1e-3);
  let wide = f32(textureDimensions(shot).x);
  let texel = 4.0 * PI / (6.0 * wide * wide);
  var sum = vec3f(0.0);
  var weight = 0.0;
  for (var i = 0u; i < 64u; i++) {
    let x = f32(i) / 64.0 * 2.0 * PI;
    let y = f32(reverseBits(i)) * 2.3283064e-10;
    let c = sqrt((1.0 - y) / (1.0 + (a * a - 1.0) * y));
    let s = sqrt(1.0 - c * c);
    let l = vec3f(2.0 * c * s * cos(x), 2.0 * c * s * sin(x), 2.0 * c * c - 1.0);
    if (l.z <= 0.0) { continue; }
    let level = max(0.5 * log2(1.0 / (64.0 * ggx(c, a) * 0.25 + 1e-6) / texel) + 1.0, 0.0);
    sum += textureSampleLevel(shot, shot_sampler, t * l.x + b * l.y + n * l.z, level).rgb * l.z;
    weight += l.z;
  }
  return vec4f(sum / weight, 0.0);
}

// ---- 空の見え方 (ADR 0023) ----
// 隠れた向きから来る光。近くの地面の明るさに対する割合 (Cycles との差が小さくなるように決めた)
const HIDDEN = 0.05;
const DIRS = 32;
const MAP = 512.0;
struct Open { matrices: array<mat4x4f, DIRS * 3>, dirs: array<vec4f, DIRS>, sky: array<vec4f, DIRS>, ground: array<vec4f, 3> };
@group(1) @binding(1) var<uniform> open: Open;
@group(1) @binding(2) var open_maps: texture_depth_2d_array;
@group(1) @binding(3) var open_sampler: sampler_comparison;
@group(1) @binding(4) var ground_map: texture_2d_array<f32>;
@group(1) @binding(5) var ground_place: texture_2d_array<f32>;
@group(1) @binding(6) var ground_sampler: sampler;
@group(1) @binding(0) var larger: texture_2d<f32>;
@group(1) @binding(1) var larger_sampler: sampler;
@fragment fn fs_shrink(q: Q) -> @location(0) vec4f {
  return textureSampleLevel(larger, larger_sampler, q.ndc * vec2f(0.5, -0.5) + 0.5, 0.0);
}
// 照らされた地面の明るさ。`wide` m の範囲でならす
fn ground_at(at: vec2f, wide: f32) -> vec4f {
  var d = at - open.ground[0].xz;
  let k = select(1, 0, max(abs(d.x), abs(d.y)) + wide < 58.0);
  let r = select(400.0, 60.0, k == 0);
  if (k == 1) { d = at - open.ground[1].xz; }
  let c = textureSampleLevel(ground_map, ground_sampler, d / r * 0.5 + 0.5, k, log2(max(wide / (2.0 * r / MAP), 1.0)));
  // 地形の無い所は、空の画像の下半分の明るさとみなす
  return vec4f(c.rgb + sh_at(vec3f(0.0, -1.0, 0.0)) * (1.0 - c.a), 1.0);
}
fn ground_height(at: vec2f) -> f32 {
  var d = at - open.ground[0].xz;
  let k = select(1, 0, max(abs(d.x), abs(d.y)) < 59.0);
  let r = select(400.0, 60.0, k == 0);
  if (k == 1) { d = at - open.ground[1].xz; }
  let v = textureLoad(ground_place, clamp(vec2i((d / r * 0.5 + 0.5) * MAP), vec2i(0), vec2i(511)), k, 0);
  return open.ground[k].y - v.w;
}
// ある段の地図で、空の光を足す。w は隠れている割合
fn sky_in(k: i32, reach: f32, world: vec3f, n: vec3f) -> vec4f {
  let texel = 2.0 * reach / MAP;
  var sky = vec3f(0.0);
  var hidden = 0.0;
  for (var i = 0; i < DIRS; i++) {
    let c = dot(n, open.dirs[i].xyz);
    if (c <= 0.0) { continue; }
    let at = open.matrices[k * DIRS + i] * vec4f(world + n * texel * (0.5 + 1.0 * (1.0 - c)), 1.0);
    let s = textureSampleCompareLevel(open_maps, open_sampler, at.xy * vec2f(0.5, -0.5) + 0.5, k * DIRS + i, at.z);
    sky += open.sky[i].rgb * c * s;
    hidden += c * (1.0 - s);
  }
  // 一様な明るさ 1 の空なら、上向きの面で 1 になる
  return vec4f(sky, hidden) * 2.0 / f32(DIRS);
}
// 日なたの物からの照り返し。太陽から見た絵の、近くの 32 か所を小さな光源とみなす (Dachsbacher & Stamminger 2005)
fn lit_things(world: vec3f, n: vec3f) -> vec3f {
  let sun = f.sun_dir.xyz;
  let x = normalize(select(vec3f(1.0, 0.0, 0.0), vec3f(sun.z, 0.0, -sun.x), abs(sun.y) < 0.9999));
  let y = cross(sun, x);
  let center = open.ground[2].xyz;
  let here = vec2f(dot(world - center, x), dot(world - center, y));
  let wide = 8.0;
  var sum = vec3f(0.0);
  for (var i = 0; i < 32; i++) {
    let u = (f32(i) + 0.5) / 32.0;
    let a = f32(i) * 2.3999632;
    let p = here + vec2f(cos(a), sin(a)) * u * wide;
    if (max(abs(p.x), abs(p.y)) > 39.5) { continue; }
    let uv = p / 40.0 * vec2f(0.5, -0.5) + 0.5;
    let c = textureSampleLevel(ground_map, ground_sampler, uv, 2, 2.0).rgb;
    let g = textureLoad(ground_place, vec2i(uv * MAP), 2, 0);
    let d = center + x * p.x + y * p.y - sun * g.w - world;
    let d2 = dot(d, d);
    let l = d / sqrt(max(d2, 1e-4));
    // 絵の中の広さを、面の上の広さに直す
    let area = 2.0 * PI * wide * wide * u / 32.0 / max(dot(g.xyz, sun), 0.2);
    sum += c * max(dot(n, l), 0.0) * max(-dot(g.xyz, l), 0.0) * area / (d2 + 1.0);
  }
  return sum / PI;
}
@fragment fn fs_open(q: Q) -> @location(0) vec4f {
  let p = vec2i(q.clip.xy);
  let size = vec2i(textureDimensions(gbuffer));
  let g = textureLoad(gbuffer, p, 0);
  if (g.w <= 0.0) { return vec4f(0.0, 0.0, 0.0, 1.0e5); }
  let v = place_at(p, size).xyz;
  let world = f.eye.xyz + f.right.xyz * v.x + f.up.xyz * v.y + f.forward.xyz * v.z;
  let n = normalize(g.xyz);
  let far = length(v);
  // 段の終わりの手前から、次の段をなじませる
  var sky = vec4f(0.0);
  var rest = 1.0;
  var reach = array<f32, 3>(12.0, 60.0, 400.0);
  for (var k = 0; k < 3; k++) {
    let mine = rest * (1.0 - smoothstep(0.65, 0.8, far / reach[k]));
    if (mine > 0.0) { sky += sky_in(k, reach[k], world, n) * mine; }
    rest -= mine;
    if (rest <= 0.0) { break; }
  }
  var light = sh_at(n) * rest;
  if (rest < 1.0) {
    // 地面からの照り返し。下の半分を 3 段 × 5 方向で見る
    let high = max(world.y - ground_height(world.xz), 0.05);
    var below = vec3f(0.0);
    for (var i = 0; i < 24; i++) {
      let y = (f32(i) + 0.5) / 24.0;
      let a = f32(i) * 2.3999632;
      let d = vec3f(sqrt(1.0 - y * y) * cos(a), -y, sqrt(1.0 - y * y) * sin(a));
      let c = dot(n, d);
      if (c <= 0.0) { continue; }
      let t = min(high / y, 80.0);
      below += ground_at(world.xz + d.xz * t, t * 0.35).rgb * c;
    }
    light += lit_things(world, n) * (1.0 - rest);
    // 隠れた向きには、周りの地面 (3 m と 8 m の輪) に照らされた物があるとみなす
    var beside = vec3f(0.0);
    for (var i = 0; i < 8; i++) {
      let a = f32(i) * PI * 0.25;
      beside += ground_at(world.xz + vec2f(cos(a), sin(a)) * select(8.0, 3.0, (i & 1) == 0), 1.5).rgb;
    }
    light += sky.rgb + (below * 2.0 / 24.0) * (1.0 - rest) + beside / 8.0 * sky.w * HIDDEN;
  }
  return vec4f(light, g.w);
}

// ---- 露出と色の変換 ----
@group(1) @binding(0) var hdr: texture_multisampled_2d<f32>;
fn neutral(c0: vec3f) -> vec3f {
  let start = 0.8 - 0.04;
  let x = min(c0.r, min(c0.g, c0.b));
  let off = select(0.04, x - 6.25 * x * x, x < 0.08);
  var c = c0 - off;
  let peak = max(c.r, max(c.g, c.b));
  if (peak < start) { return c; }
  let d = 1.0 - start;
  let np = 1.0 - d * d / (peak + d - start);
  c *= np / peak;
  let k = 1.0 - 1.0 / (0.15 * (peak - np) + 1.0);
  return mix(c, vec3f(np), k);
}
// 標本ごとに変換してから平均する。明るい縁がぎざぎざに残らない
@fragment fn fs_tone(q: Q) -> @location(0) vec4f {
  var c = vec3f(0.0);
  for (var i = 0; i < 4; i++) { c += neutral(textureLoad(hdr, vec2i(q.clip.xy), i).rgb * f.sun.w); }
  return vec4f(c * 0.25, 1.0);
}
@fragment fn fs_linear(q: Q) -> @location(0) vec4f {
  var c = vec3f(0.0);
  for (var i = 0; i < 4; i++) { c += textureLoad(hdr, vec2i(q.clip.xy), i).rgb; }
  return vec4f(c * 0.25, 1.0);
}
