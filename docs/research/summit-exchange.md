# KAI-SM01　雪稜の縦走と Unreal の時刻指定交換

2026-12-29。Windows 11、RTX 2070 SUPER 8 GB、RAM 32 GB、界 0.9.0 開発版。PR [#28](https://github.com/Hoyuma/Kai/pull/28)・[#29](https://github.com/Hoyuma/Kai/pull/29) の撮影、[#30](https://github.com/Hoyuma/Kai/pull/30) の[固定版](summit-handoff.md)、[#31](https://github.com/Hoyuma/Kai/pull/31) の接触基盤を統合した main `4baba6e` から開始。[ADR 0053](../adr/0053-unreal-sample.md)、[交換](../contracts/unreal.md)、[世界条件](../contracts/world-conditions.md)。目的は、風で位置が変わる粒と局所的な跡を UE で再発見できるか確かめること。元映像の制作エンジンは不明。

## 合成作品での追試

先に [KAI-CE02](contact-lab.md) の計測と撮影を別々の空き領域で実行。24・30・60 fps 計 228 標本。30 fps の支点の移動は 0.220964 m から 8.54 × 10⁻⁹ m。正面・横と夕方の計 13 本、再読込時の照合、MCP プロセスのピーク 570.49 MiB。[KAI-CE04](contact-alpine.md) の粉雪でも 96 コマを撮影。描画 7.923 秒、符号化 3.670 秒。支持中 38 コマで変形後の鉛直差は約 −0.194 mm。

外部データ不要の追試。Python 3.14.8、NumPy 2.6.0、PyAV 19.1.0、Pillow 13.0.0、psutil 7.2.2。環境と配布上の注意は CE02 と同じ。各行の成功を確認してから次へ進む。出力先は Git 外の新規名を使う。

```powershell
cargo xtask fast
cargo xtask cargo build -p kai-cli
$cli = (Resolve-Path .\target\debug\kai-cli.exe).Path
$root = Join-Path $env:TEMP ("Kai-SM01-" + [guid]::NewGuid())
& $py -B docs/research/contact_lab.py $cli "$root-measure" --mode measure
& $py -B docs/research/contact_lab.py $cli "$root-views"
& $py -B docs/research/contact_alpine.py $cli $root --mode scene --preset powder
& $py -B docs/research/summit_sample.py $cli $root
python -B -m doctest adapters/unreal/kai_import.py
cargo xtask cargo test -p kai-testkit --test it unreal_
cargo xtask full e2e
```

[時刻指定試験](summit_sample.py) は同じ世界 ID と世代で 0、32/24、3.75 秒を出力する。生存粒 188、297、190 個、跡 0、1、1 件。後半で飛散が消えても降雪と跡は残る。UE の追試には `impact.json` の path を Probe から解決し、transfer_id と対で指定する。専用の空の UE プロジェクトで[アダプターの手順](unreal-exchange.md)に従い、PREVIEW、別起動の VERIFY、MRQ の順に実行する。再インポートは必ず新しい転送先で行う。以下の数値は別の非公開作品で計測。

## 新しい雪稜

旧作は点群 93 区画と観測色、軌道、Python/OpenGL 描画を一組で保護。Blender の軽量見本は確認用。稜線と谷の構図を参考にし、全周を推定寸法の m で創作した。観測色・元映像を材質に使用していない。撮影位置の周りに 1,024 方向、5〜2,200 m の 345 列を配置し、正方形の内周から円につないだ。尾根、谷、方向の異なる 13 の峰と溝を作り、傾きと向きで雪・氷を分けた。地質や圧密のシミュレーションはしていない。

- 岩盤 704,512、氷 34,552、積雪 199,805、ピッケル 3,576 三角形。岩盤・氷・雪は独立した固定版で、遠景・部分形状・焼き込み光なし。底面と遠景の衝突面はない。66 個の露岩とカメラ 5 台を追加。
- 中央 10 m 四方は生成版 2、256 分割、focus 0.15、seed 218、+Z へ −9%。旧試作の内周段差 65〜705 mm は、内周で雪と氷の厚みをゼロへ寄せて低減。握りをつなぎ、支点キーの 45 mm の移動も修正。中央と外の材質の境界はまだ見える。
- 世代 5 で静止比較と動画用の v1 を保存。世代 6 は −9 °C、重力 9.81 m/s²、風 (1.6, 0, −0.4) m/s、降雪 48、seed 812。世代 7 は 24 fps、粉雪 96、seed 88、半径 145 mm、深さ 34 mm の支点拘束。1.25 秒から 37 標本で原形への法線距離 −34 mm、変形後の三角形への鉛直差 0。荷重の実測値ではない。
- MCP で再読込後、同一時刻の正面・横、俯瞰、遠景、離脱後を撮影。界の high、1280×720、24 fps、無音 MP4 を全コマ復号。登攀 96 コマは描画 12.309 秒、符号化 3.585 秒、側面 54 コマは 6.525 秒、2.210 秒。MCP プロセスの累積ピークは各終了時 547.4、610.3 MiB。人物は未制作で、離れたピッケルは宙に浮いて見える。

## 同じ固定版での別撮り

同じ試験用の作品内で 7 個のモデルの固定版を共有し、別の世界に 70 配置と 5 カメラを再構成した。元の世界は編集しない。再接続した MCP の world_list、world_inspect と edit_history で識別した。稜線カメラの 1.5 秒を比較。太陽の方位 76°、カメラの露出 1.5 EV を維持し、高度 34°、5°、−7° で 8 bit RGB の全成分平均は 116.960、34.057、0。最後は全黒で夜景として使えない。Undo、Redo、Undo、Undo の後に 34° で再撮影し、元の世界と同じ 921,600 画素を得た。

夜の追試では 1,600 W、全角 83° の作業灯を加えた。位置 (0.68, 1.72, 1.65) m、方向 (−0.31, −0.59, −1)、色 (0.84, 0.92, 1)。1.5 EV のままでは平均 0.148。向きとレンズを固定して 7.5、10.5 EV で 16.991、64.097 になり手前の雪を識別できた。高露出では紫色の空や照明範囲の境界が目立つ。夜景の完成判定は保留。比較用世界は世代 20 で再読込し、撮影用の世代 7 は維持した。

同じシード、32/24 秒、登攀カメラで風 (1.6, 0, −0.4) を (−4, 0, 0.5) に変えた場合の RGB 平均絶対差は 0.1834。後者で降雪設定を 48 から 220 にすると差は 0.0112、9,361 画素が変化した。これは描画が反応した証拠に限る。風向の妥当性や飛雪の視認性は別途調べる必要がある。

## UE 5.9.0 実機

1. v1 は 76/76 配置。保存後に 96 コマ、カメラと道具の 2 トラックを評価。最大位置差 2.39 × 10⁻⁶ cm 以下。標準カメラの先頭の水平画角は約 −29.67° の差があり、別途 Cine Camera を測定した。
2. v2 は 32/24 秒、界が評価した GLB は 41,838,920 バイト。飛散と降雪を合わせ 131 粒。初回は代表頂点を検出できず失敗。新規地形に限って CPU 読み出しを許可し、自動 Nanite を外した。
3. 2 回目は 207/207 配置と代表頂点が合ったが、MRQ では大きな茶色の面が稜線を遮った。外接箱と局所検査だけで絵の正しさを判定できない。同じ GLB で新規の部分遠景にも自動 Nanite を使わず、3 回目は遮蔽が消えた。原因の一般化は保留。試写は固定照明、−1 EV、絞り 5.6、1280×720、1 コマ。パイプライン内 10.019 秒と 2.384 秒。キャッシュなどを統制していないため速度の優劣は判断できない。
4. 3 回目の軸別最大差 0.03125 cm、カメラ 5 台。保存後に 207 配置を再読込し、地形 LOD0 の 66,049 頂点から代表点 (0, 0, −3.4137423) cm を再検出、位置差 0 cm。深さは法線方向、代表点の降下は鉛直方向。UE 起動時の AutomationTest の Condition failed も記録した（3 回目の取込ログで 17 行）。取り込みの成否は終了コードに加え、報告・再読込・出力画像で判定した。

参照した [ProceduralMeshLibrary](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ProceduralMeshLibrary?application_version=5.2) と [SceneComponent](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/SceneComponent?application_version=5.6) の公開資料は版が異なる。導入済み UE のヘッダーと実行結果で再確認した。Epic のライセンス下でローカル実行し、SDK・本体・第三者のモデルは同梱しない。物理手法の比較は [KAI-CE03](physics-sources.md) を参照。新しいソルバーや依存は導入していない。

## 保管と判定

同じ研究 ID の非公開台帳で旧作の固定 ZIP・ソース・映像と新作の世界 ID、世代、生成コード、画像、動画、UE 転送、失敗ログを区別する。アーカイブ 138 件と 7,476 件を 1 件ずつ実際に復元し SHA-256 を照合。復旧用 Git bundle の検証クローンも fsck に合格。全環境を復元した再描画は未実施。検証用の重複入力 94 件、1,953,783,682 バイトだけを整理。7 作業領域、未引継ぎの履歴と UE の過去の出力は保護。共有資産の扱いは [共通ルール](../../AGENTS.md) に反映した。

[回帰試験](../../crates/kai-testkit/tests/it/world.rs) は INV-013・025。独立レビュー後、モデルと固定版の片方の欠落、微小変形と原形の混同、粒欠落、確認カットの記録漏れ、再読込時の検査を補った。採用範囲は明示時刻の形状と粒の交換。動的動画は粒の識別、出現・消滅と時間方向の変形を契約できるまで拒否。試写の照明・材質の一致、Niagara・Chaos の再現、写真品質は未達。次の比較では同一光源で遠景の境界を検査する。PC 配備・端末送信・長尺・強制中断は今回の対象外。
