# 研究記録

「どうすればリアルに見えるのか」を、文献・実装・計測で確かめた記録。決めたことは ADR に、約束は契約に移す。

| 記録 | 対象 | 決めた先 |
|---|---|---|
| [光・材質・空](light-and-material.md) | 空、環境光、反射、影、遮蔽、色の変換、多数の光 | [ADR 0013](../adr/0013-world-rendering.md) |
| [近くの映り込み](near-reflections.md) | 画面空間の反射、置いた物ごとの環境の写し | [ADR 0022](../adr/0022-near-reflections.md) |
| [拡散光の遮りと跳ね返り](diffuse-occlusion.md) | 日陰の明るさ、空の見え方、照り返し | [ADR 0023](../adr/0023-diffuse-occlusion.md) |
| [地形と配置](terrain-and-placement.md) | 広い地形、道路、散布、遠景 | [ADR 0014](../adr/0014-terrain-and-placement.md) |
| [シーンの構造と交換](scene-structure.md) | USD・glTF・Unreal との関係 | [ADR 0012](../adr/0012-world-model.md) |
| [曲面](surfaces.md) | 車体のための曲面、曲面で作った車 | [ADR 0011](../adr/0011-loft-surface.md) |
| [空力](aerodynamics.md) | 気流の計算、既知の形との照合、車の形の比較 | [ADR 0015](../adr/0015-aero.md) |
| [動画](movie.md) | 書き出しの時間・大きさ・色、カメラの曲線のずれ | [ADR 0025](../adr/0025-movie.md) |
| [スマホで見る・届ける](phone-delivery.md) | 世界の届け方、判定の速さ、預かり先の上限 | [ADR 0010](../adr/0010-phone-relay.md)・[0021](../adr/0021-phone-window.md) |
| [外部のエンジンと AI](external-engines.md) | SolidCraft と Blender の一致、AI だけでの制作 | [ADR 0008](../adr/0008-solidcraft.md)・[0005](../adr/0005-mcp.md) |
| [Unreal との受け渡し](unreal-exchange.md) | 座標・カメラ・動きの照合 | [ADR 0035](../adr/0035-unreal-exchange.md) |

## 制作と開発環境

- [冬の峠と夕暮れの飛行](winter-pass.md)　点光源とスポット光の影、同一版の四方向、モーション、レンズ、動画
- [素材と滑翔の比較](asset-study.md)　素材の取り込み、羽ばたきの急さの切り分け
- [比較撮影と UE の評価](cinematic-study.md)　表面の細かさ、接地、3 つの描画の明るさ
- [照り返しの再評価](diffuse-occlusion.md#2026-12-29-の再評価)　Cycles と五つの視点で比較
- [品質ゲートの内訳](quality-gates.md)　CI、手元の計測、Windows の競合

## 書き方

- 読んだ範囲を必ず書く: **本文** / **一部** / **要旨だけ** / **未読**。読めなかったものは、内容を推測で埋めない。
- 論文の数字は「論文の値」、この PC で測った数字は条件と再現コマンドを付けて「計測」と書き分ける。
- 採用・保留・却下と、その理由を書く。コードや素材は写さない。式を使ったら出典を書く。
