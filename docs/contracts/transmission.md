# 契約 §2・§11 補足　GLB の透過と屈折率

[ADR 0038](../adr/0038-transmission.md)。対象は GLB に由来する任意拡張。必須拡張は従来どおり拒否する。

- KHR_materials_transmission の transmissionFactor は 0〜1、拡張内の省略値は 0。KHR_materials_ior の ior は 0 または 1 以上、省略値は 1.5。非数、範囲外、有限の f32 に収まらない値は拒否する。transmissionTexture は警告し、係数だけを使う。
- 作品 JSON の材質、依頼引数、レビューの指紋には項目を追加しない。値は元の表示 GLB が保持し、通常の GLB 書き出しと world_render の GLB に含める。材質を丸ごと差し替えると元の透過と屈折率も置き換わる。界で係数自体を編集する機能は未対応。
- 界の世界だけで OPAQUE かつ透過係数 t > 0 を BLEND 相当の α = 1 − 0.82t で表示する。透過時は拡散成分を 1−t 倍にし、角膜などの全透過で白い拡散光が残るのを防ぐ。鏡面反射は残す。元の OPAQUE の色・テクスチャのアルファは使わない。既存の MASK と BLEND はそのまま表示する。造形と棚では屈折もこの近似も行わない。Cycles には元の alphaMode と係数を渡す。
