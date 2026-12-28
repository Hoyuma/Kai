// 気流 (ADR 0015)。D3Q19 格子ボルツマン法、正則化 BGK、Smagorinsky の乱流。空気は -X へ流れる。
// 分布は、止まった空気の値を引いて持つ (f32 の桁落ちを防ぐ)。
struct Params {
  n: vec4u,        // 格子の数と合計
  speed: f32,      // 流れの速さ (格子 / 歩)
  tau: f32,
  smagorinsky: f32,
  sponge: f32,     // 出口の手前で粘りを上げる幅
  wheels: array<vec4f, 8>,  // 中心 x・y、予備、半径 (格子)
};
@group(0) @binding(0) var<storage, read> a: array<f32>;
@group(0) @binding(1) var<storage, read_write> b: array<f32>;
@group(0) @binding(2) var<storage, read> cells: array<u32>;
@group(0) @binding(3) var<uniform> p: Params;
@group(0) @binding(4) var<storage, read> near: array<u32>;
@group(0) @binding(5) var<storage, read> normals: array<vec4f>;
@group(0) @binding(6) var<storage, read_write> force: array<vec4f>;
@group(0) @binding(7) var<storage, read_write> mean: array<vec4f>;
@group(0) @binding(8) var<storage, read_write> flux: array<vec4f>;

const NEAR = 0x80000000u;
const C = array<vec3i, 19>(
  vec3i(0, 0, 0), vec3i(1, 0, 0), vec3i(-1, 0, 0), vec3i(0, 1, 0), vec3i(0, -1, 0), vec3i(0, 0, 1), vec3i(0, 0, -1),
  vec3i(1, 1, 0), vec3i(-1, -1, 0), vec3i(1, -1, 0), vec3i(-1, 1, 0), vec3i(1, 0, 1), vec3i(-1, 0, -1),
  vec3i(1, 0, -1), vec3i(-1, 0, 1), vec3i(0, 1, 1), vec3i(0, -1, -1), vec3i(0, 1, -1), vec3i(0, -1, 1));
// 逆向き、上下を裏返した向き、左右を裏返した向き
const OPPOSITE = array<u32, 19>(0u, 2u, 1u, 4u, 3u, 6u, 5u, 8u, 7u, 10u, 9u, 12u, 11u, 14u, 13u, 16u, 15u, 18u, 17u);
const FLIP_Y = array<u32, 19>(0u, 1u, 2u, 4u, 3u, 5u, 6u, 9u, 10u, 7u, 8u, 11u, 12u, 13u, 14u, 18u, 17u, 16u, 15u);
const FLIP_Z = array<u32, 19>(0u, 1u, 2u, 3u, 4u, 6u, 5u, 7u, 8u, 9u, 10u, 13u, 14u, 11u, 12u, 17u, 18u, 15u, 16u);

fn weight(i: u32) -> f32 {
  if (i == 0u) { return 1.0 / 3.0; }
  if (i < 7u) { return 1.0 / 18.0; }
  return 1.0 / 36.0;
}
fn solid(c: u32) -> bool { return c != 0u && c < NEAR; }
fn index(q: vec3i) -> u32 { return (u32(q.z) * p.n.y + u32(q.y)) * p.n.x + u32(q.x); }
fn place(i: u32) -> vec3i { return vec3i(i32(i % p.n.x), i32((i / p.n.x) % p.n.y), i32(i / (p.n.x * p.n.y))); }
fn equilibrium(i: u32, r: f32, u: vec3f) -> f32 {
  let cu = dot(vec3f(C[i]), u);
  return weight(i) * (r + (1.0 + r) * (3.0 * cu + 4.5 * cu * cu - 1.5 * dot(u, u)));
}
// 転がる車輪の表面の速さ。床に触れる所は床と同じ速さになる
fn rolling(cell: u32, q: vec3f) -> vec3f {
  if (cell < 2u) { return vec3f(0.0); }
  let w = p.wheels[cell - 2u];
  let d = (q.xy - w.xy) / w.w;
  return vec3f(p.speed * d.y, -p.speed * d.x, 0.0);
}
fn velocity(c: u32) -> vec3f {
  var r = 1.0;
  var j = vec3f(0.0);
  for (var i = 0u; i < 19u; i++) { let f = a[i * p.n.w + c]; r += f; j += f * vec3f(C[i]); }
  return j / r;
}
// 境界層は格子より薄いので、滑らかな面では面に沿って滑らせる。車輪は滑らせず、空気を引きずる
fn wall(cell: u32, q: vec3f, u: vec3f, n: vec4f) -> vec3f {
  let w = rolling(cell, q);
  var t = u - w;
  t -= n.xyz * dot(t, n.xyz);
  return w + t * select(0.0, n.w, cell < 2u);
}

fn pull(q: vec3i, c: u32) -> array<f32, 19> {
  var f: array<f32, 19>;
  let total = p.n.w;
  f[0] = a[c];
  var u = vec3f(0.0);
  var n = vec4f(0.0);
  if (cells[c] >= NEAR) { u = velocity(c); n = normals[cells[c] - NEAR]; }
  for (var i = 1u; i < 19u; i++) {
    var s = q - C[i];
    var k = i;
    // 床・天井・左右の端は、摩擦の無い面として跳ね返す
    if (s.y < 0) { s.y = 0; k = FLIP_Y[k]; }
    if (s.y >= i32(p.n.y)) { s.y = i32(p.n.y) - 1; k = FLIP_Y[k]; }
    if (s.z < 0) { s.z = 0; k = FLIP_Z[k]; }
    if (s.z >= i32(p.n.z)) { s.z = i32(p.n.z) - 1; k = FLIP_Z[k]; }
    let m = index(s);
    if (solid(cells[m])) {
      let e = vec3f(C[i]);
      let push = 6.0 * weight(i) * dot(e, wall(cells[m], vec3f(q) - 0.5 * e, u, n));
      f[i] = a[OPPOSITE[i] * total + c] + push;
      // 動く面から空気が湧いたり消えたりしないよう、帳尻を合わせる
      f[0] -= push;
    } else {
      f[i] = a[k * total + m];
    }
  }
  return f;
}

@compute @workgroup_size(256) fn advance(@builtin(global_invocation_id) g: vec3u, @builtin(num_workgroups) w: vec3u) {
  let c = g.y * w.x * 256u + g.x;
  let total = p.n.w;
  if (c >= total || solid(cells[c])) { return; }
  let q = place(c);
  // 入口は速さを、出口は圧力を決める。入口に来た音の波は、跳ね返さずに外へ逃がす
  if (q.x == i32(p.n.x) - 1) {
    var r = 0.0;
    for (var i = 0u; i < 19u; i++) { r += a[i * total + c - 1u]; }
    for (var i = 0u; i < 19u; i++) { b[i * total + c] = equilibrium(i, r, vec3f(0.57735 * r - p.speed, 0.0, 0.0)); }
    return;
  }
  let outlet = q.x == 0;
  var f = pull(select(q, q + vec3i(1, 0, 0), outlet), select(c, c + 1u, outlet));
  var r = 0.0;
  var j = vec3f(0.0);
  for (var i = 0u; i < 19u; i++) { r += f[i]; j += f[i] * vec3f(C[i]); }
  var u = j / (1.0 + r);
  if (outlet) {
    for (var i = 0u; i < 19u; i++) { b[i * total + c] = equilibrium(i, 0.0, u); }
    return;
  }
  let fast = length(u);
  if (fast > 0.3) { u *= 0.3 / fast; }
  // 平衡からのずれのうち、応力の分だけを残す
  var d = vec3f(0.0);
  var o = vec3f(0.0);
  for (var i = 1u; i < 19u; i++) {
    let e = vec3f(C[i]);
    let n = f[i] - equilibrium(i, r, u);
    d += n * e * e;
    o += n * e.xyz * e.yzx;
  }
  var tau = p.tau;
  if (f32(q.x) < p.sponge) { tau += 0.1 * (1.0 - f32(q.x) / p.sponge); }
  tau = 0.5 * (tau + sqrt(tau * tau + p.smagorinsky * sqrt(dot(d, d) + 2.0 * dot(o, o)) / (1.0 + r)));
  let keep = 1.0 - 1.0 / tau;
  let trace = (d.x + d.y + d.z) / 3.0;
  for (var i = 0u; i < 19u; i++) {
    let e = vec3f(C[i]);
    let stress = dot(e * e, d) + 2.0 * dot(e.xyz * e.yzx, o) - trace;
    b[i * total + c] = equilibrium(i, r, u) + keep * 4.5 * weight(i) * stress;
  }
}

// 面のすぐ外で受け渡した勢い
@compute @workgroup_size(256) fn touch(@builtin(global_invocation_id) g: vec3u) {
  if (g.x >= arrayLength(&near)) { return; }
  let c = near[g.x];
  let q = place(c);
  let u = velocity(c);
  var s = vec3f(0.0);
  for (var i = 1u; i < 19u; i++) {
    var m = q + C[i];
    if (m.y < 0) { m.y = 0; }
    if (m.z < 0) { m.z = 0; }
    if (m.y >= i32(p.n.y) || m.z >= i32(p.n.z)) { continue; }
    let cell = cells[index(m)];
    if (!solid(cell)) { continue; }
    let e = vec3f(C[i]);
    s += e * (2.0 * a[i * p.n.w + c] - 6.0 * weight(i) * dot(e, wall(cell, vec3f(q) + 0.5 * e, u, normals[g.x])));
  }
  force[g.x] += vec4f(s, 1.0);
}

// 速さと、格子を横切る勢いを足していく
@compute @workgroup_size(256) fn gather(@builtin(global_invocation_id) g: vec3u, @builtin(num_workgroups) w: vec3u) {
  let c = g.y * w.x * 256u + g.x;
  if (c >= p.n.w || solid(cells[c])) { return; }
  var s = vec4f(0.0);
  for (var i = 1u; i < 19u; i++) {
    let e = vec3f(C[i]);
    s += a[i * p.n.w + c] * vec4f(e.x * e.x, e.y * e.y, e.x * e.y, e.x);
  }
  flux[c] += s;
  mean[c] += vec4f(velocity(c), 1.0);
}
