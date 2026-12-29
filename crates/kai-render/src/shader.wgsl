// 界の描画。式の出典: Cook-Torrance (GGX / Smith / Schlick)、Khronos PBR Neutral トーンマップ。
struct Globals {
  view_proj: mat4x4f,
  light_proj: mat4x4f,
  eye: vec4f,      // w: 正投影なら 1
  forward: vec4f,
  light_dir: vec4f, // 光へ向かう向き
  grid: vec4f,     // 薄くなり始める距離・消える距離
};
struct Object {
  world: mat4x4f,
  normal: mat4x4f,
  base_color: vec4f,
  params: vec4f,   // metallic, roughness, 近似アルファ (0 は無効), 透過係数
  emissive: vec4f,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> o: Object;

struct V { @builtin(position) clip: vec4f, @location(0) world: vec3f, @location(1) normal: vec3f };

@vertex fn vs_mesh(@location(0) p: vec3f, @location(1) n: vec3f) -> V {
  let w = o.world * vec4f(p, 1.0);
  return V(g.view_proj * w, w.xyz, (o.normal * vec4f(n, 0.0)).xyz);
}
@vertex fn vs_shadow(@location(0) p: vec3f) -> @builtin(position) vec4f {
  return g.light_proj * o.world * vec4f(p, 1.0);
}

fn lit(world: vec3f, n: vec3f) -> f32 {
  let p = g.light_proj * vec4f(world + n * g.grid.z, 1.0);
  let uv = p.xy * vec2f(0.5, -0.5) + 0.5;
  if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || p.z > 1.0) { return 1.0; }
  let texel = 1.0 / f32(textureDimensions(shadow_map).x);
  var s = 0.0;
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      s += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2f(f32(x), f32(y)) * texel, p.z - 0.0008);
    }
  }
  return s / 9.0;
}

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

fn to_eye(world: vec3f) -> vec3f {
  return select(normalize(g.eye.xyz - world), -g.forward.xyz, g.eye.w > 0.5);
}

@fragment fn fs_mesh(v: V, @builtin(front_facing) front: bool) -> @location(0) vec4f {
  let e = to_eye(v.world);
  var n = normalize(v.normal);
  if (!front) { n = -n; }
  let l = g.light_dir.xyz;
  let h = normalize(e + l);
  let nl = max(dot(n, l), 0.0);
  let nv = max(dot(n, e), 1e-4);
  let nh = max(dot(n, h), 0.0);
  let metallic = o.params.x;
  let a = max(o.params.y * o.params.y, 0.002);
  let base = o.base_color.rgb;
  let f0 = mix(vec3f(0.04), base, metallic);
  let fr = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, e), 0.0), 5.0);
  let dd = nh * nh * (a * a - 1.0) + 1.0;
  let ndf = a * a / (3.14159265 * dd * dd);
  let vis = 0.5 / max(nl * sqrt(nv * nv * (1.0 - a * a) + a * a) + nv * sqrt(nl * nl * (1.0 - a * a) + a * a), 1e-5);
  let diffuse = base * (1.0 - metallic) * (1.0 - o.params.w);
  let sun = 2.6 * nl * lit(v.world, n);
  var c = (diffuse / 3.14159265 * (1.0 - fr) + ndf * vis * fr) * sun * 1.4;
  // 空と地面の色だけの簡単な環境光
  let sky = mix(vec3f(0.16, 0.15, 0.14), vec3f(0.62, 0.68, 0.75), n.y * 0.5 + 0.5);
  let r = reflect(-e, n);
  let env = mix(vec3f(0.13, 0.12, 0.11), vec3f(0.75, 0.80, 0.86), smoothstep(-0.25 - a, 0.35 + a, r.y));
  let fe = f0 + (max(vec3f(1.0 - o.params.y), f0) - f0) * pow(1.0 - nv, 5.0);
  c += diffuse * sky * 0.75 + env * fe * mix(1.0, 0.6, a) + o.emissive.rgb;
  c = neutral(c);
  // 透過材は拡散を減らした色に鏡面を加えたまま、背景だけを減衰させる。
  if (o.params.z > 0.0) {
    let cover = o.params.z + (1.0 - o.params.z) * max(fe.r, max(fe.g, fe.b));
    return vec4f(c, cover);
  }
  return vec4f(c, 1.0);
}

// 辺だけの表示。面と重なる線が欠けないよう、わずかに手前へ出す
@vertex fn vs_wire(@location(0) p: vec3f) -> V {
  let w = o.world * vec4f(p, 1.0);
  var c = g.view_proj * w;
  c.z -= 0.00005 * c.w;
  return V(c, w.xyz, vec3f(0.0));
}
@fragment fn fs_wire(v: V) -> @location(0) vec4f { return o.base_color; }

struct L { @builtin(position) clip: vec4f, @location(0) color: vec4f, @location(1) world: vec3f };
@vertex fn vs_line(@location(0) p: vec3f, @location(1) c: vec4f) -> L { return L(g.view_proj * vec4f(p, 1.0), c, p); }
@fragment fn fs_line(v: L) -> @location(0) vec4f {
  // 透明度が負の線は薄くしない (選択枠)
  if (v.color.a < 0.0) { return vec4f(v.color.rgb, -v.color.a); }
  let d = distance(v.world.xz, g.light_dir.ww * 0.0 + vec2f(g.forward.w, g.grid.w));
  return vec4f(v.color.rgb, v.color.a * (1.0 - smoothstep(g.grid.x, g.grid.y, d)));
}

// 床 (Y = 0) に落ちる影だけを描く
@fragment fn fs_floor(v: L) -> @location(0) vec4f {
  return vec4f(0.0, 0.0, 0.0, 0.42 * (1.0 - lit(v.world, vec3f(0.0, 1.0, 0.0))));
}
