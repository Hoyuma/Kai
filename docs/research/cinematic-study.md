# 冬の峠の比較撮影と UE 5.9 の評価

2026-12-29。Windows 11、i9-9900K、RAM 32 GB、RTX 2070 SUPER 8 GB。開発版 CLI、MCP の実プロセスを使用。作品の複製を別の置き場に作り、決定・送信を行わずに試した。作品・生成スクリプト・UE プロジェクト・キャッシュはリポジトリに含めない。

## 界の原本と各エンジンの担当

- [冬の峠](winter-pass.md) の飛来・着地、照明、カメラを共通にする。world_inspect → mesh_detail → world_edit → world_capture → world_render → world_unreal_export。表面を再生成するときは revision_inspect の生成元と規則を使う。元版を変更せず、別のモデルとして作り、世界では動く物の子に置く。撮影時は同じ world_id・base_generation・camera_id・time を指定する。world_movie は投入時に姿勢列を焼く。静止画の lens は動画に適用しない。
- 制作用は界の 640×360、プレビューは 1920×1080。映画用の静止画は Cycles で 1920×1080 または 3840×2160。絞りを変えても明るさは維持する。界の表示品質と表面ごとの proxy / preview / film は別々。密度の自動変更、投影面積による LOD 切り替え、骨格変形への追従は未実装。
- [GLB](https://dev.epicgames.com/documentation/en-us/unreal-engine/gltf-file-format-support-in-unreal-engine) と [Python](https://dev.epicgames.com/documentation/en-us/unreal-engine/scripting-the-unreal-editor-using-python) を使う [独立アダプター](unreal-exchange.md) は静止姿勢の交換用。全キーと配置の編集交換には [USD](https://dev.epicgames.com/documentation/en-us/unreal-engine/universal-scene-description-in-unreal-engine) を候補に残す。同一に再現できない情報は台帳・警告を残す。界から任意の Python や Editor を起動しない。

## 最初の比較

着地 5.95 秒、85 mm、1056×704、high、各回新規 MCP、1回ずつ。モデルの GPU バイトは統計値で、全 VRAM のピークではない。木にも揺れを加えたので細部だけの因果推定には使えない。

|状態|表示三角形|モデル bytes|draw 数|初回 ms|
|---|---:|---:|---:|---:|
|元 (世代8)|137206|3147852|12452|661|
|表面6層と風 (世代9)|466398|16939374|18496|714|

- seed 6、film、variation 0.73。モデル空間で背・頭・尾の scale0 に scale 間隔 0.098 / 0.056 / 0.079 m、法線と上向きの内積 ≥ −0.45 で 600 / 1390 / 517 枚。青灰の石に stone 0.53 m で 2208 個、青い粘板岩に tile 0.34 m で 770 枚、霜の草は平面の x=−7〜−3、z=6〜15 m に grass 0.14 m で 1836 株。輪郭と目地が現れた。草の矩形、足の棒状の関節、白飛びした目が残った。
- 望遠追従は 39 mm の7キーの視線を保ち、注視点からの距離を 85/39 倍にした。界の MP4 は high 1600×900、30 fps、6 秒、180 枚、ジョブ 32.107 秒。近接は同じ時刻の 85 mm、合焦距離 4.05 m、羽根7枚、OptiX 32 samples。F1.8 で 7.109 秒、F11 で 6.895 秒。頬の鱗と後方の枝を比較し開放側で枝がぼけた。Cycles には界の霞がない。時刻 2.4 秒の交換は 63 配置とカメラ6台、GLB 12712664 bytes。独立 Python の入力検査で69件。UE の照合数とは区別する。
- 観察用に [イリエワニの目](https://commons.wikimedia.org/wiki/File%3ACrocodile_marin_Thoiry_19801.jpg)、[オオコウモリの翼](https://commons.wikimedia.org/wiki/File%3AGreat_Indian_Flying_Fox_%28Bat%29_%2840813744885%29.jpg)、[ハクトウワシの足](https://commons.wikimedia.org/wiki/File%3ABald_eagle_foot_closeup.jpg) を参照。写真や画素をテクスチャ・学習データ・配布物に使っていない。まぶた、虹彩、腕から伸びる指と翼膜、鉤爪を独自の曲面で造形。再生成は頭・胴・脚・尾に seed 730、variation 0.87、scale0、間隔 0.039 / 0.068 / 0.044 / 0.048 m。脚は下向き、ほかは尾側、後者だけ法線マスク −0.77。4499 / 1567 / 9963 / 1646 枚。

## 飛竜の体型と眼の再検討

- 四脚から二脚と翼腕の案に変更。左右の翼の拡大率は (1.35, 1.31, 1.49)。肩、首、後脚、尾に親子関係を設定し、0〜6 秒を 1/16 秒ごとに指定。着地で胴が沈んでから翼を畳む。脚と翼は部位単位で姿勢を変える。指・皮膜を独立に曲げる骨格や接地 IK は未実装。
- 旧表示で透明な角膜が不透明な白になった。GLB の [係数](../contracts/transmission.md) を保持し、角膜を透過 1、屈折率 1.376、粗さ 0.035 にした。虹彩は放射状の繊維と縦瞳を別の曲面で構成。世代 21 の Cycles 101 mm、F6.3、3.08 m、7 枚、160 samples で角膜の反射と奥の虹彩を確認。眼窩の丸い張り出しが虹彩を隠したため、まぶたの外形に沿うように変更。
- 世代 22 → 25、着地 5.95 秒。胴の全 97 キーの横倍率だけ 0.96 → 1.0944（+14%）、高さ 0.914、長さ 1.14 は固定。棘の基部は断面に埋め、稜・襟・先端の色と太さを変えた。背と脇 84、首 32、尾 52、左右の翼各 30 の計 228 本。別の生成メッシュとして各部へ配置。標準の mesh_detail に専用プリセットを追加したものではない。専用の制作コードと各世代はローカルの見本に保持。
- 同じ 85 mm の「着地・全身」、界 high 1056×704。世代 21 から 25 で描画統計の三角形は 1,941,396 → 2,050,388、GPU モデルのバイト数は 69,895,003 → 73,913,147。眼も変えたため棘単体の負荷には換算しない。次は腕の関節と翼膜を一緒に変形し、肩と首の交差、尾の動き、着地時の滑りを連続フレームで確認する。

## 採用条件

- [導入](https://dev.epicgames.com/documentation/en-us/unreal-engine/install-unreal-engine) は Launcher 配布の Windows 版 5.9.0 を D の HDD に置く。ソースからのビルドは保守・容量・再配布条件を増やすため行わない。C の空きと [ハードウェア要件](https://dev.epicgames.com/documentation/en-us/unreal-engine/hardware-and-software-specifications-for-unreal-engine) を見て初回のシェーダー構築・キャッシュを別に測る。8 GB では待つだけで解決できない。VRAM が足りない場合は理由を示し、Cycles CPU、領域分割、対象を絞った比較を別々に提案する。
- [Nanite](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-virtualized-geometry-in-unreal-engine) は城壁・岩など静的な不透明メッシュから検証する。翼の変形・透過にはその結果を一般化しない。[PCG](https://dev.epicgames.com/documentation/en-us/unreal-engine/procedural-content-generation-overview-for-unreal-engine) は標高・斜度別の分布を同じ面積で比較する。[Lumen](https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-technical-details-in-unreal-engine) は対話用、[Path Tracer](https://dev.epicgames.com/documentation/en-us/unreal-engine/path-tracer-in-unreal-engine) と [MRQ](https://dev.epicgames.com/documentation/en-us/unreal-engine/movie-render-pipeline-in-unreal-engine) は完成用候補。タイルは出力の作業領域を減らしてもシーン全体を収められる保証にはならない。カメラの [センサーと焦点距離](https://dev.epicgames.com/documentation/en-us/unreal-engine/cinematic-cameras-in-unreal-engine) を合わせ、同じフレームを出せるまで色や速度の優劣は保留する。
- [IK Rig / Retargeter](https://dev.epicgames.com/documentation/en-us/unreal-engine/ik-rig-animation-retargeting-in-unreal-engine)、Control Rig と Sequencer は翼端・足裏の軌跡を比較する次の段階。現状の受け渡しでは骨格や動画の一致は検証できない。

## 個人の検証と公開の境界

[UE EULA](https://www.unrealengine.com/eula/unrealengine) と導入時の契約を照合する。5.9 の同意画面は 2026-12-10 更新。8(e) の AI 操作は利用者が責任を負う。1・7 節を踏まえて界には自作の呼び出し側だけを置き、Engine Code、ツール、SDK、サンプル、購入素材を同梱しない。17 節で対象になるレンダー済み映像と、実行にエンジンが必要な配布物を区別する。19 節の映像制作専用・非商用・売上等のシート例外には個別の条件がある。アプリ開発を伴うため映像制作だけの例外を前提にしない。公開や商用化の前に対象版の条件、クレジット、利用主体、配布方法を再確認する。[Fab](https://www.fab.com/eula) は個々の素材の許諾・出典・改変・再配布範囲を別途記録する。今回は購入・使用ともなし。

## 剛体クリップの重ね方と着地

隔離した見本で世代 28 の両翼と尾を選び、MCP の world_motion で個別に試算。既存のキーを消さず、左右の翼は flap を ±11°、3.98 秒から 1.42 秒、尾は sweep を 13°、2.86 秒から 3.14 秒。いずれも 1 周、overlay=true。world_edit の 1 回に apply_motion を 3 件入れた。Undo で旧キー、Redo で追加後のキーがそれぞれ一致。世代 31 で 85 mm の追従カメラを使って 1920×1080、30 fps、6 秒を界で書き出した（ジョブ 38.899 秒）。Edge の左右比較で 4.4 秒の翼と 5.2 秒の尾を見比べられるようにした。頭部単体の棚 HTML もオフラインの Edge で 390×844 と 844×390 を操作。ソフトウェア描画であり、実機の負荷は未測定。

[同じカットの UE 出力](unreal-exchange.md)でも動きを確認。翼膜と翼指は一体で、着地の荷重や地面への追従、関節の可動域は駆動していない。山の稜線、屋根の反復、翼下面の暗部、眼の近接カットを次に比較する。作品と動画はローカルにだけ置く。

## 後ろ脚の着地を測る

世代 31 で「飛竜の後肢」を world_inspect から選び、world_contact に同じ world_id、base_generation=31、node_id、start=0、end=6、fps=30、plane_y_m=0 を指定。計測後の世代は 31。最初の接触は 4.13333 秒（0 起算 124、画面では 125 コマ目）、180 コマ中 56 コマが接触。面より 1 mm を超えて下に出たコマは 0、接触中の最大水平変位は約 0.00096 mm で座標の丸めに近い。開始を 4 秒と初回接触に変えても 56 コマで同じ変位。これは生成済みのキーに対する計測で、IK の結果ではない。

別に UE 交換用 GLB の後肢の重複を除いた 17,996 点に台帳のワールド変換を掛けて平面との距離を確認。左右の最低点がともに 0 になる時刻が合った。4 秒から 1 コマごとの最低点は 9.91、8.17、5.80、1.68、0.00 cm。地面の高さの変化、左右別の荷重、腰や爪の変形、撮影時刻の間の貫通はこの判定の対象外。

再現用の自動検査は `cargo xtask cargo test -p kai-testkit --test it contact_follows`。親の移動、浮き、めり込み、離れて置き直したときの距離の除外、世代違い、連続した接触がなく変位が測れない場合を調べる。

## 世代 32 の山並み

世代 31 を実験用に複製し、同じ岩壁の反復 13 個を非表示にして、別の GLB を原点に配置。以前の版・動き・カメラはそのまま。界の画面用に既存作品を改変せず、MCP の asset_import、world_edit、world_movie で検査した。生成はまだ界内の地形ツールではなく、研究用の外部試作。

- X = −105〜85 m、Z = −11〜−86 m、641 × 257 点。乱数は NumPy 2.5.5 の default_rng(804)。高さ 14〜28 m の峰 13 個からの距離で大きな尾根を作り、X と Z を 2 段階でゆがめた。6、2.7、1.3、0.6 m の格子で滑らかに補間した値ノイズの絶対値を引き、尾根と谷の不規則さを加えた。
- 点の平均法線と面法線の上向き成分を 0.65 対 0.35 で混ぜ、高度による補正 0.013 × (標高 m − 11) と 3 m 幅のノイズ × 0.14 を足す。閾値 0.39、0.51、0.60、0.68、0.80 で 6 段階の岩と雪に分けた。風・水分・日射の実測を含まない。三角形 210,472 枚、GLB 8,280,464 バイト。独立した Python で再生成して元の GLB とバイト一致。ローカルの見本は「冬の峠-031」の Alpine804.py、Alpine804.glb、mountain.html。作品を Git に含めない。
- 界の 1920 × 1080、30 fps、6 秒、同じ追従カメラ、high。世代 31 のジョブ 38.899 秒、世代 32 は 41.112 秒。試行各 1 回で別実行。1.90 秒で丸い輪郭の反復が減り、谷の奥行きが見える。4.97 秒では硬い三角形と明度の段差が目立つ。法線を保った連続的な積雪マスクと遠景の霞を次に比較する。VRAM のピーク・他のエンジンでの同じ地形の結果は未測定。

## 3 つの描画の明るさを、同じカットで比べる

世代 31、5.033 秒、85 mm、1280×720。界は `world_capture` の high、Cycles は 128 サンプル・F5.6・羽根 7 枚、Unreal は Deferred の確認用 (手動の露出)。表示用の 8 bit RGB から求めた明るさ (BT.709 の係数) の平均と、Cycles との差の絶対値の平均。

| 場所 (左上 〜 右下の画素) | 界 | Cycles | Unreal | 差: 界 | 差: Unreal |
|---|---:|---:|---:|---:|---:|
| 全画面 | 96.5 | 83.1 | 86.1 | 18.9 | 24.8 |
| 右の塔の石壁 (848,281)〜(909,399) | 96.7 | 96.8 | 86.4 | 9.5 | 24.1 |
| 雪面 (582,637)〜(950,699) | 142.3 | 130.2 | 170.0 | 12.0 | 39.8 |
| 左の木 (198,300)〜(320,530) | 63.9 | 36.2 | 26.6 | 28.3 | 18.3 |
| 右の翼膜 (690,220)〜(742,275) | 64.5 | 52.6 | 59.5 | 13.0 | 10.8 |
| 背と胴 (565,476)〜(719,529) | 59.0 | 45.9 | 49.1 | 13.6 | 22.2 |

- 界で一番ずれるのは木 (約 1.8 倍明るい)。[空の遮りの研究](diffuse-occlusion.md)で残った「葉の間の光」と同じ向きの差。
- Cycles には霞が無く、Unreal は光と露出を合わせていない。**どれが正しいか、どれが優れているかは、この表からは言えない。**
- 時間は、界の初回 728 ms、Cycles のジョブ 13.087 秒。測る区間が違うので、比は出さない。
