# 次のセッションへ　雪山で確かめたことを界の実験に移す

2026-12-29。まず [研究結果](summit.md) と [原資料台帳](archive-catalog.md)、[STATUS](../STATUS.md)、[分担](../spec/UPLIFT.md)、[開発ルール](../../AGENTS.md) を読む。本文を確認したのは実験の報告、開発ルールと関連 ADR。界の実装、契約、過去研究は関連箇所を一部確認。今回の変更は文書のみ。基準は d8bdbf6。着手時に main、未統合 PR、作業ツリーと契約の差を調べ直す。

## 固定した成功例

非公開の保管名は Astra-Summit。直下の `output/watch.html` から無音の本編・軽量版・比較・別視点を選ぶ。`output/index.html` はコマ送り、重ね合わせ、差分と四分割。`measurements.csv`、`stills/`、`strip*.jpg` と `profile.svg` は output 内。まず 40、505、828、1140、1310 の前後を等速と低速で見る。時刻はゼロ起点。

| output 内 | 内容 | SHA-256 先頭 16 桁 |
|---|---|---|
| Summit.mp4 | 1920×1080、60 fps、30 秒 | `5cf1f06e4a3efbb0` |
| Compare.mp4 | 左上参照、右上再現、左下重ね合わせ、右下差分 3 倍 | `3e1b886c0c00a92c` |
| Summit-study.blend | 編集用の軽量版。39 メッシュ、1,069,138 頂点、16 材質 | `31ff88f13f909a11` |
| Angles.mp4 | 1280×720、30 fps、22 秒。0〜12 秒で横移動、12 秒から装備、17 秒から地形 | `857895ff84f45283` |

描画の正本は `field/*.bin`、`scene.npz` と実験の Git。点 1 個は little-endian float32 の XYZ と半径、uint8 の RGB と信頼度、計 20 バイト。区画間で同じ場所を重複観測するので編集は空間範囲を全区画に適用する。Blender の Ridge、Axe、Boot とカメラは確認・編集用。原則 5 コマおきの形状キーで、接触補正や専用シェーダーが省かれ、編集は自動で正本へ戻らない。

## 復元と照合

`handoff/summit.bundle` はローカル Git の全履歴。`summit-best-20261229` が本編 9d7dbd3、`summit-handoff-20261229` が復元・別視点付き cb96cfa。`best-196a8c15.zip` は固定素材 138 件で SHA-256 先頭 `6c2a1005a1239bc7`。同名 JSON に各ファイルの完全な値。別視点と再生ページの更新は固定後。第三者の映像、色を取り込んだ派生物、比較、ソース一式は非公開のまま。界の Git だけで映像は再生成できない。

Windows、Python 3.14、OpenGL 4.5、RTX 2070 SUPER、nvidia-smi。NumPy 2.5.5、SciPy 1.18.1、OpenCV headless 5.1.0.95、PyCOLMAP 4.2.1、ModernGL 5.13.0、glcontext 3.3.0、PyAV 19.1.0、psutil 7.2.2、libavcodec 63.24.100、libx264。Blender 5.3.1 は軽量版の変換と再読込のみ。ツールの配布条件と素材の利用範囲を分ける。

保管場所の handoff をカレントとし、新しい空きパスで実行する。ローカル台帳でまず bundle と ZIP のハッシュを確認。PowerShell で各段階が成功した場合だけ次へ進む。

```powershell
$kit = (Get-Location).Path
git clone "$kit\summit.bundle" ..\..\Summit-run
Set-Location ..\..\Summit-run
git switch --detach summit-handoff-20261229
git fsck --full
python -m venv .env
$py = ".\.env\Scripts\python.exe"
& $py -m pip install -r requirements.txt
& $py restore.py $kit scene
& $py draw.py proof 960 40 505 540 828 840 1140 1310
& $py angles.py
& $py movie.py
Get-FileHash output\Summit.mp4
```

- 実測では Git を新規に複製し、既存の同一 Python 環境を使用。scene 94 件だけを展開し、参照なし、区間キャッシュなしで再描画。指紋 `196a8c15d54c483f`、本編は 112.78 秒で全バイト一致。別視点は同じ固定データの別コピーで全 660 コマを再デコードし時刻を検査。依存の新規インストールや他機の一致は未確認。
- 比較は別視点の後に `& $py restore.py $kit ref`、`& $py review.py`。公式版が `ref/0.mp4`、照合用が `ref/1.mp4`、両方の時刻 CSV も復元する。代表 23 枚の再集計は整理前の保存から各版の PNG と `ref/0/` を別の作業コピーに取り出し、`& $py compare.py r1` などを使う。全編と代表の評価を混ぜない。
- 測量からの追試は別クローンに ref のみ復元して `.\reconstruct.ps1`。数値解の縮尺と向き、3 秒の接続、18 秒の跳び、各支点を再確認する。一括で同じ点群まで戻る保証はない。編集用は scene 復元後に `make-study.ps1` の実行先を点検してから空の出力先で試す。中断時は同じ作業コピーで `movie.py` を再実行。`turn.py` の排他を外さない。

## 界への実装順と合格条件の案

界には世界の版、撮影、時系列キー、水平面の接触計測、地形、静止画と動画、外部連携がある。実験からの新規移植はまだない。既存の画面と MCP の入口は同じ Service を使う。下表の界側のパスは `crates/` からの相対表記。各行は独立した提案で、保存形式・契約・公開ツールを変える前に ADR と契約を更新する。

| 順 | 作品専用で残すものと実験ソース | 界の既存機能と汎用化先 | 実装前に作る対照試験 |
|---|---|---|---|
| 1 撮影と評価 | `align.py`、`bridge.py` の縮尺と軌道、`review.py` の比較枠 | `kai-core/src/movie.rs` の time_of と版固定、`world/lens.rs`、`kai-render/src/camera.rs` を基準に撮影条件と時刻別の比較を共有 | 自作の段差と棒を 24/30/60 fps で撮影。座標系、画角、単位、露出を固定。1 コマ遅延と局所欠損を別々に注入し、平均に埋もれる最悪時刻と部位を検出 |
| 2 接触と剛体 | `motion.py` の観測キーと `draw.py` の三つの固定位置 | `kai-core/src/motion/contact.rs` の world_contact は水平面 ±1 mm の同一頂点の滑りを測る。`kai-geom/src/terrain.rs` で面の交点・法線を得て計測から始め、`motion.rs` に支点・離脱の拘束を検討 | まず平面版との一致。斜面、段差、移動面、親の回転、接触解除で先端の滑り、貫通、柄長、解除時の速度を測る。単眼の相対値に mm の正解を割り当てない |
| 3 環境との相互作用 | `terrain.vert` の凹み半径と経過時刻 | 地形側に局所変形の純粋な計算、`kai-core/src/service.rs` に接触履歴と再評価。`kai-flow` は気流用で、雪の圧密・荷重モデルは別途検証 | 押す、抜く、同じ場所を踏む。未接触部が変わらず、巻き戻し・途中再生・Undo で同じ断面に戻るか。へこみ・縁の体積と散逸の仮定を記録 |
| 4 遮蔽と VFX | `resolve.frag` の画面上の影と粒の強さ | `kai-render/src/world.rs` と `world.wgsl` に地形・道具の深度をそろえた接触影を検討。粒子は接触イベント、速度、固定乱数から別評価 | 505・828 相当で正面・横・逆光を比較し、影が先端に残るか検査。発生なしと局所飛雪を比較し、静止中のちらつきや二重影を拒否 |
| 5 質感と光 | `mesh.py`、`kit.frag` の手袋と刃、点群の焼き込み色 | `kai-geom/src/detail.rs` と描画側で距離別の法線・粗さを試す。`kai-core/worker/kai_worker.py` 経由の Cycles 静止画を基準にする | 露出固定で雪・布・金属の小片を日向と日陰で撮る。反射率・法線・光源を一つずつ変え、陰の色、白飛び、移動時の細線を別評価 |
| 6 時間方向の仕上げ | `lens.frag` の視線と手の速度係数 | 動きと深度を持つ合成を描画側で検討。[レンズ契約](../contracts/cine-lens.md) のピンホールと Cycles の絞りを区別 | ブラーなし、カメラのみ、物体別を比較。振り返りと手前の横切りで残像・輪郭差・時間差を併記。絞り付き静止画と直接混ぜない |
| 7 復旧 | `movie.py` の 120 枚区切りと本機の符号化条件 | `kai-core/src/movie.rs` と `job.rs`。[契約 §20](../contracts/CONTRACTS.md) は中断時の描きかけを片付ける。再利用可能な検証済み区間の扱いと期限は新しい契約が先 | 版・設定・依存を固定し、1 区間欠損、破損、別版混入、強制終了、明示中止、容量不足を区別。未完成品を公開せず、排他と同一依頼の重複防止を維持 |

## 次に着手する境界

最初の変更は自作の斜面と棒で比較条件を固定し、読み取り専用の接触計測を検証するところまでを推奨する。既存の [接触 ADR](../adr/0045-contact.md)、[動画 ADR](../adr/0025-movie.md)、[撮影 ADR](../adr/0037-shot-quality.md) を優先。GLB 部位回転の転写は既存機能。IK、布・雪の連成、飛雪、合成、再開は独立に判断する。大規模測量は COLMAP 系、布・粒子や多重散乱の基準計算は外部エンジンの候補。今回使った Blender は変換のみで、Unreal や Cycles でこの本編を描いた実績はない。

他の撮影・動画書き出し・研究文書の作業と担当箇所を照合し、元作品、実験の保管先、インストール版、配信先を変更しない。[共有 PC の順番](../adr/0019-shared-pc-turns.md) を守り、開始時に `git status -sb` と `cargo xtask fast`、描画変更後は `cargo xtask full e2e`。操作を追加する場合は UI と MCP の双方、ツール一覧、失敗例と再現試験を含める。公開とマージは人が判断する。
