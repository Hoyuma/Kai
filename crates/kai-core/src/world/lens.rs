//! 撮影条件はカメラの固定版と、コマごとに変えてよい値に分ける (ADR 0036)。

use super::{ShotCamera, WorldRenderParams, check_size};
use crate::{KaiError, Result, movie};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CineLens {
    pub f_stop: f32,
    /// 光軸方向の距離。被写体が画面の端にあるときも斜めに測らない。
    pub focus_distance_m: f32,
    /// 0 は円形。
    #[serde(default)]
    pub aperture_blades: u32,
}

impl CineLens {
    pub(super) fn check(self) -> Result<()> {
        if !(0.5..=64.0).contains(&self.f_stop) {
            return Err(KaiError::invalid("絞りは F0.5〜64 で指定してください"));
        }
        if !matches!(self.aperture_blades, 0 | 3..=16) {
            return Err(KaiError::invalid("絞り羽根は 0 (円) か 3〜16 枚で指定してください"));
        }
        if !(0.001..=100_000.0).contains(&self.focus_distance_m) {
            return Err(KaiError::invalid("合焦距離は 0.001〜100000 m で指定してください"));
        }
        Ok(())
    }

    pub(super) fn check_focus(self, camera: &ShotCamera) -> Result<()> {
        let minimum = camera.near_m.max(camera.focal_length_mm / 1000.0);
        if self.focus_distance_m <= minimum {
            return Err(KaiError::invalid(format!("ピントは手前の限界と焦点距離よりも遠く、{minimum} m を超える位置に合わせてください")));
        }
        Ok(())
    }
}

impl WorldRenderParams {
    pub(super) fn check(&self) -> Result<()> {
        check_size(self.width, self.height)?;
        if !(1..=4096).contains(&self.samples) {
            return Err(KaiError::invalid("サンプルは 1〜4096 で指定してください"));
        }
        if self.time.is_some_and(|t| !(0.0..=86_400.0).contains(&t)) {
            return Err(KaiError::invalid("時刻が不正です"));
        }
        if let Some(lens) = self.lens {
            lens.check()?;
        }
        Ok(())
    }

    pub(super) fn check_lens(&self, camera: &ShotCamera, dir: &Path, extra: u64) -> Result<()> {
        if let Some(lens) = self.lens {
            lens.check_focus(camera)?;
            // 一時ファイルと公開用の PNG。GLB と空は、書き出す直前に実際の大きさで数え直す。
            movie::check_space(dir, 2 * self.png_limit() + extra)?;
        }
        Ok(())
    }

    fn png_limit(&self) -> u64 {
        8 * u64::from(self.width) * u64::from(self.height) + (1 << 20)
    }

    pub(super) fn read_still(&self, path: &Path) -> Result<Vec<u8>> {
        use std::io::Read;
        let mut bytes = vec![];
        std::fs::File::open(path)
            .map_err(|_| KaiError::new("engine_failed", "Cycles の PNG がありません"))?
            .take(self.png_limit() + 1)
            .read_to_end(&mut bytes)?;
        self.verify_still(&bytes)?;
        Ok(bytes)
    }

    fn verify_still(&self, bytes: &[u8]) -> Result<()> {
        let bad = || KaiError::new("engine_failed", "Cycles の PNG が読めないか、指定した大きさと違います");
        if bytes.len() as u64 > self.png_limit() || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(bad());
        }
        let pixels = 4 * u64::from(self.width) * u64::from(self.height);
        let img = kai_geom::Image::decode(bytes, pixels).map_err(|_| bad())?;
        if self.lens.is_some() && bytes.get(24) != Some(&16) {
            return Err(KaiError::new("engine_failed", "レンズ撮影には各色16ビットの PNG が必要です"));
        }
        if img.width != self.width || img.height != self.height {
            return Err(bad());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::WorldRenderParams;
    use serde_json::json;

    // Integrity: INV-008
    #[test]
    fn film_rejects_eight_bit_preview_at_the_right_size() {
        let p: WorldRenderParams = serde_json::from_value(json!({"world_id":"test", "width":64, "height":64,
            "lens":{"f_stop":8,"focus_distance_m":10}}))
        .unwrap();
        let preview = kai_geom::Image::new(64, 64, vec![128; 64 * 64 * 4]).encode().unwrap().1;
        assert_eq!(p.verify_still(&preview).unwrap_err().code, "engine_failed");
        let film = kai_geom::Image::rgb16_png(64, 64, &vec![32000; 64 * 64 * 3]).unwrap();
        p.verify_still(&film).unwrap();
    }

    // Integrity: INV-008
    #[test]
    fn only_a_decodable_png_of_the_requested_dimensions_can_be_published() {
        let p: WorldRenderParams = serde_json::from_value(json!({"world_id": "test", "width": 128, "height": 64})).unwrap();
        let image = |w, h| kai_geom::Image::new(w, h, vec![128; (w * h * 4) as usize]).encode().unwrap().1;
        let good = image(128, 64);
        p.verify_still(&good).unwrap();
        for bad in [image(64, 128), image(256, 128), good[..good.len() / 2].to_vec(), vec![0; 7]] {
            assert_eq!(p.verify_still(&bad).unwrap_err().code, "engine_failed");
        }
    }
}
