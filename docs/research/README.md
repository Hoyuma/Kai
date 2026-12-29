# 研究記録

「どうすればリアルに見えるのか」を、文献・実装・計測で確かめた記録。決めたことは ADR に、約束は契約に移す。

| 記録 | 対象 | 決めた先 |
|---|---|---|
| [光・材質・空](light-and-material.md) | 空、環境光、反射、影、遮蔽、色の変換、多数の光 | [ADR 0013](../adr/0013-world-rendering.md) |
| [近くの映り込み](near-reflections.md) | 画面空間の反射、置いた物ごとの環境の写し | [ADR 0022](../adr/0022-near-reflections.md) |
| [拡散光の遮りと跳ね返り](diffuse-occlusion.md) | 日陰の明るさ、空の見え方、照り返し | [ADR 0023](../adr/0023-diffuse-occlusion.md) |
| [地形と配置](terrain-and-placement.md) | 広い地形、道路、散布、遠景 | [ADR 0014](../adr/0014-terrain-and-placement.md) |
| [シーンの構造と交換](scene-structure.md) | USD・glTF・Unreal との関係 | [ADR 0012](../adr/0012-world-model.md) |
| [曲面](surfaces.md) | 車体のための曲面 | [ADR 0011](../adr/0011-loft-surface.md) |

## 制作と開発環境

- [冬の峠と夕暮れの飛行](winter-pass.md)　点光源とスポット光の影、同一版の四方向、モーション、レンズ、動画
- [照り返しの再評価](diffuse-occlusion.md#2026-12-29-の再評価)　Cycles と五つの視点で比較
- [品質ゲートの内訳](quality-gates.md)　CI、手元の計測、Windows の競合

## 一人称の雪山と原資料

- [雪山の再構成](summit.md)　視差、接触、質感が連続映像に与えた効果と失敗例
- [次の実験への引き継ぎ](summit-handoff.md)　復元と照合、界に取り込む順序、実装先と対照試験
- [原資料台帳](archive-catalog.md)　冬の峠の見本、過去の比較と保留した方式

## 書き方

- 読んだ範囲を必ず書く: **本文** / **一部** / **要旨だけ** / **未読**。読めなかったものは、内容を推測で埋めない。
- 論文の数字は「論文の値」、この PC で測った数字は条件と再現コマンドを付けて「計測」と書き分ける。
- 採用・保留・却下と、その理由を書く。コードや素材は写さない。式を使ったら出典を書く。
