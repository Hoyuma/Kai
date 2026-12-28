# シーンの構造と交換

確認日はすべて 2026-12-28。

| 資料 | 読んだ範囲 | 界に関わること | 判断 |
|---|---|---|---|
| OpenUSD, [*Introduction to USD*](https://openusd.org/release/intro.html)・[*Scenegraph Instancing*](https://openusd.org/release/api/_usd__page__scenegraph_instancing.html) | 一部 | 参照で別のファイルを組み込み、強いレイヤーの上書きで元を壊さずに直す。`instanceable` を付けた参照は中身を共有し、中の個別の上書きはできない | 考え方を採用、ライブラリは**保留** |
| Khronos, [*glTF 2.0*](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) | 一部 | 1 つのメッシュを複数のノードが指せる。座標は界と同じ (m・Y が上) | **採用**。世界の書き出しは同じ形を 1 度だけ書く |
| [KHR_lights_punctual](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Khronos/KHR_lights_punctual/README.md) | 本文 | 光は測光の単位 (cd・lx)。界は放射の単位 (W) | **保留**。換算の約束を決めてから書き出す |
| Epic, [*USD in Unreal Engine*](https://dev.epicgames.com/documentation/en-us/unreal-engine/universal-scene-description-in-unreal-engine) (5.9、Beta) | 本文 | USD Stage で開く。書き戻しもできる。静的な照明の情報は自動で作られない | 計画 |
| Epic, [*Scripting the Unreal Editor Using Python*](https://dev.epicgames.com/documentation/en-us/unreal-engine/scripting-the-unreal-editor-using-python) (5.9、Experimental) | 本文 | 画面なしの `-run=pythonscript` で動かせる | 計画 |

## Unreal Engine につなぐときの案

1. **受け渡しは `world_export` の GLB から始める。** 形・材質・テクスチャ・カメラはこれで足りる。
2. 太陽・空の画像・露出は、`world_render` が Blender へ渡しているのと同じ JSON を使う。
3. Editor の側は、Blender と同じく界が持つ決まったスクリプトだけを動かす。任意の Python を通す口は作らない (INV-011)。
4. 散布が増えて GLB のノードが重くなったら、USD の `PointInstancer` を書く。

GLB と対応表の書き出し、UE 側の固定スクリプト、結果照合は [受け渡し実験](unreal-exchange.md) に進んだ。Unreal 本体での動作は未確認。 界が世界を編集・表示できることは、Unreal の有無に関係しない ([ADR 0007](../adr/0007-unreal-plan.md))。

## 保存の形を変えた影響

- 形式 1 の作品は、世界を作るまで形式 1 のまま。`fixtures/project-v1` は書き換えていない。
- 形式 2 の基準は `fixtures/project-v2`。どちらも同じ内容で開けることを、試験で確かめている。
