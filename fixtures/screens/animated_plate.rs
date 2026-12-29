//! 1 枚の板を相対 60° 開いて戻す、試験用の小さな GLB。
use serde_json::json;

pub fn prepare_import(project: &std::path::Path) {
    let mut file = std::fs::File::create_new(project.join("imports/fold.glb")).unwrap();
    std::io::Write::write_all(&mut file, &animated_plate()).unwrap();
}

pub fn animated_plate() -> Vec<u8> {
    let mut header=serde_json::to_vec(&json!({
        "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"name":"関節","mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "buffers":[{"byteLength":96}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":12},{"buffer":0,"byteOffset":48,"byteLength":48}],
        "accessors":[{"bufferView":0,"componentType":5126,"type":"VEC3","count":3,"min":[0,0,0],"max":[1,1,0]},
                     {"bufferView":1,"componentType":5126,"type":"SCALAR","count":3,"min":[1],"max":[3]},
                     {"bufferView":2,"componentType":5126,"type":"VEC4","count":3}],
        "animations":[{"name":"羽","channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}],"samplers":[{"input":1,"output":2}]}]
    })).unwrap();
    while !header.len().is_multiple_of(4) {
        header.push(b' ');
    }
    let mut b = b"glTF".to_vec();
    let n = header.len() as u32;
    for v in [2, 28 + n + 96, n, 0x4e4f534a] {
        b.extend(v.to_le_bytes());
    }
    b.extend(header);
    b.extend(96u32.to_le_bytes());
    b.extend(b"BIN\0");
    for v in [0f32, 0., 0., 1., 0., 0., 0., 1., 0., 1., 2., 3.] {
        b.extend(v.to_le_bytes());
    }
    for a in [30_f32, 90., 30.] {
        for v in glam::Quat::from_rotation_z(a.to_radians()).to_array() {
            b.extend(v.to_le_bytes());
        }
    }
    b
}
