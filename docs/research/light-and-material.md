# 光・材質・空

確認日はすべて 2026-12-28。計測は i9-9900K / 32 GB / RTX 2070 SUPER / Windows 11、`kai-cli` の release。

## 文献

| 文献 | 読んだ範囲 | 原理 | 長所 | 短所・限界 | 計算量・メモリ | 判断 |
|---|---|---|---|---|---|---|
| S. Hillaire, *A Scalable and Production Ready Sky and Atmosphere Rendering Technique*, 2020, [doi:10.1111/cgf.14050](https://doi.org/10.1111/cgf.14050) ([著者版](https://sebh.github.io/publications/egsr2020.pdf)) | 本文 | 大気を進みながら散乱を足す。2 回目以降の散乱は等方とみなし、等比級数 `1/(1−f)` で無限回分をまとめる | 前計算が小さく、時刻も大気もその場で変えられる | 濃い大気と、強く前へ散る塵では参照からずれる (論文の値: g = 0.8 の RMSE 0.039) | 論文の値: GTX 1080 で合計 0.31 ms。表は 256×64・200×100・32³・32² | **採用** (透過率と多重散乱)。空中遠近の 3D 表は保留 |
| B. Karis, *Real Shading in Unreal Engine 4*, 2013, [PDF](https://cdn2.unrealengine.com/Resources/files/2013SiggraphPresentationsNotes-26915738.pdf) | 本文 (付録を除く) | 反射の積分を「環境のぼかし」と「BRDF の表」の 2 つに分ける | 1 画素 2 回の参照で済む | n = v = r と置くので、浅い角度の長く伸びる反射が出ない。論文も、これが大きい方の誤差だと書いている | 環境の縮小列 1 本と 64² の表 | **採用** |
| J. Jimenez ほか, *Practical Realtime Strategies for Accurate Indirect Occlusion*, 2016, [PDF](https://www.iryoku.com/downloads/Practical-Realtime-Strategies-for-Accurate-Indirect-Occlusion.pdf) | 一部 (4・5 節) | 深度から地平線の角度を探し、余弦の重みで解析的に積分する。跳ね返りは反射率の 3 次式で補う | 式に任意の係数が少ない | 画面の外と、物の裏の厚みが分からない | 論文は半分の解像度で約 0.5 ms を目標にしている | **採用** (時間方向の蓄積は無し) |
| O. Olsson ほか, *Clustered Deferred and Forward Shading*, 2012, [記録](https://diglib.eg.org/items/6342d4d6-5220-4376-a5c6-a153058f4a3c) ([著者の原稿](https://www.cse.chalmers.se/~uffe/clustered_shading_preprint.pdf)) | 一部 (要旨・3 節・表 2・結論) | 画素を位置と向きでまとめ、まとまりごとに効く光を割り当てる | 100 万灯まで伸びる | 灯が少ないと割り当ての手間が勝つ | 論文の値: 割り当ては 32 灯で 0.71 ms (タイル方式は 0.24 ms)、100 万灯で 5.73 ms (同 341 ms) | **保留**。下の計測を参照 |
| Khronos, [*PBR Neutral Tone Mapper*](https://github.com/KhronosGroup/ToneMapping/blob/main/PBR_Neutral/README.md) | 本文 | 暗い側は反射の 4% を引くだけ、明るい側だけを縮める | 材質の色が変わらない。Blender にも同じものがある | 色域の変換はしない | 1 画素ごとの式 | **採用** |
| Khronos, [*glTF 2.0*](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html)・[KHR_materials_clearcoat](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Khronos/KHR_materials_clearcoat/README.md) | 一部 (材質・テクスチャ・拡張) | — | 交換できる | 接線は MikkTSpace を勧めているが、界は画面の微分から求めている | — | **採用** (接線を除く) |
| Blender 5.3.1 の Sky Texture | 手元で実行 | 分光で解いた空 | 参照になる | — | — | 参照として使用 |

エネルギーの補い (Fdez-Agüera 2019)、球面調和の放射照度 (Ramamoorthi & Hanrahan 2001)、カスケードシャドウは広く知られた式を使った。**原論文の本文は今回読んでいない。** 式が正しいことは、一様な環境で明るさが保たれる試験と、Cycles との比較で確かめた。

## 実験 1: 3 つの波長を、そのまま RGB にしてよいか

最初の実装は、680 / 550 / 440 nm の答えをそのまま RGB にした。空と日陰の青が強すぎた。

等色関数 (Wyman ほか 2013 の近似式) と 5778 K の黒体で係数を求めた (試験 `sky_colours_follow_from_the_colour_matching_functions` で求め直せる)。空の光は波長の −3 乗で変わるので赤 ×1.58・青 ×0.93、直達光は赤 ×1.36・青 ×0.96 (緑を 1 とする)。

| 太陽の高度 24 度・標高 1400 m の空の照度 (緑 = 1) | 赤 | 青 |
|---|---|---|
| 界 (直す前) | 0.40 | 2.12 |
| 界 (直した後) | 0.64 | 1.94〜1.97 |
| Blender Multiple Scattering | 0.50 | 1.94 |
| Blender Single Scattering | 0.69 | 1.57 |

青は合った。赤は Blender の多重散乱より 3 割ほど多く、2 つのモデルの間にある。**どちらが実際の空に近いかは確かめていない** (実測の空のデータと比べていない)。

## 実験 2: 同じ光で、Cycles とどこが違うか

`world_render` は、形・材質・空の画像・太陽・カメラ・露出・色の変換を揃えて 2 枚描き、露出前の線形の値で比べる。霞は両方で切る。1280×720、128 サンプル。

| 視点 (雪山の道路) | 差の中央値 | 差の 95% | 偏り | 平均の明るさ (界 / Cycles) |
|---|---|---|---|---|
| 正面の低い位置 | 0.13 EV | 1.4 EV | +0.24 EV | 0.041 / 0.037 |
| 後ろ姿と山 | 0.08 EV | 1.2 EV | +0.15 EV | 0.052 / 0.048 |

どちらも、遠くの木を粗い形に替える仕組みを入れる前に測った、形が同じときの値。入れた直後は 95% が 1.5 EV に広がり、比較に形の違いが混ざっていた。`world_render` は、いまは両方とも元の形で描く (直した後の測り直しはしていない)。

- 日なたの雪と空は 1 割以内で合う。**画面の半分は 1 割未満の差**。
- 大きい差は、木の内側と車の側面に集まる。(この時点の) 界の反射は空と太陽しか映さない。Cycles では、隣の木や道路が映り込んで暗くなる。
- 界の方が全体に 1 割明るい。日陰に入る間接光を多めに見積もっている。

遮蔽 (AO) の効果。PNG を線形に戻し、Cycles との差を見た:

| 画質 | 正面: 平均 / 95% | 後ろ姿: 平均 / 95% |
|---|---|---|
| 下書き (AO なし) | 0.46 / 2.2 EV | 0.34 / 1.9 EV |
| 標準 (AO あり) | 0.38 / 1.8 EV | 0.29 / 1.6 EV |
| 高品質 | 0.36 / 1.6 EV | 0.28 / 1.4 EV |

AO は暗い側の外れを減らすが、残りの差は AO だけでは縮まらない。**次に効くのは、近くの物の映り込みと跳ね返り**である。映り込みは後で入れた ([近くの映り込み](near-reflections.md))。車の差は縮んだが、画面全体の差は、木と日陰の拡散光の方が大きかった。

## 実験 3: 光の数

1920×1080・標準。雪山の道路に、800 W の点・スポット光を 64 灯足した。

| | GPU 中央値 |
|---|---|
| 0 灯 | 12.6 ms |
| 64 灯、全部を計算 | 64.2 ms |
| 64 灯、見えない寄与 (白の 0.05% 未満) と裏からの光を先に飛ばす | 31.2 ms |

先に飛ばすだけで増え方は 52 → 19 ms になった。それでも 60 fps には重い。**夜の街を作るときは、clustered shading を実装して同じ世界で測り直す。**

## 分かっている近似

- 雪は完全な拡散面として描く。実物の雪は光が中に潜って散る。Wiscombe & Warren (1980, [要旨のみ](https://ui.adsabs.harvard.edu/abs/1980JAtS...37.2712W/abstract)) は粒の大きさと太陽の角度で反射率が変わるとしている。界の雪の色 0.86〜0.91 は、文献の値ではなく見た目で決めた。
- 点・スポット光は影を落とさない。ガラスは屈折しない。
- 霞の光は、散乱を積分せず、地平線の空の色と太陽の位相関数から作る。
- 夜は月と星が無いので、ほぼ真っ暗になる。

## 再現

```powershell
cargo test -p kai-cli -- --ignored e2e_world
```
```powershell
.\target\release\kai-cli.exe bench-world <プロジェクト> <世界の ID>
```
