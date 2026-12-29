# KAI-SM02　薄明の雪稜

2026-12-29。main 9c31a80、Windows 11、i9-9900K、RTX 2070 SUPER 8 GB、RAM 32 GB。撮影はインストール版 0.10.0（fb81f8c）、撮影試算と Cycles 比較は開発版。作品・研究画像・端末固有の台帳は Git の外。作品の exports から KAI-SM02.html を開く。再現には権限のある KAI-SM01 の原本と非公開の制作記録が必要。外部素材・元映像からの色の転写なし。

## 採用した映像と限界

**「薄明の雪稜」世代 17**。形式 4、固定版 8 種、71 配置、13 カメラ。厚い岩盤とその上の雪・氷、中心の接触面、露岩、ピッケル、ニット帽と手前の氷。物体の版を保ちカメラ・日射・風・キーを変更可能。帽子と手前の氷は一つの GLB に入った別の面群で、独立に移動させるには次の版で分ける。固定は世界の head、全配置の資産 ID・版、ハッシュ付き復旧控えによる。モデルの採用操作は人に残す。

本編 Alpenglow.mp4 は無音 24 fps、522 コマ、21.75 秒、1920 × 804。機材の傍らで朝を迎える構成。東の雲海 → 岩陰 → 赤い糸 → 衝撃 → 鋼 → 接点 → 霜の峰 → 山の背。5 秒の移動を区間ごとに切り出した。全景と寄りで同じ世界を使い、カットをまたいで同じ時計が連続して進むのは接触付近だけ。1280 × 720 の試写、高画質 1920 × 1080 の本撮り、切り出しと色調整を分離。初稿 565 コマでは帽子の奥で先に道具が刺さった。接触前の帽子を 22 コマにし、鋼への切替の重複 12 コマを除いた。接触点が下端で切れないよう切り出し位置も変えた。元の 8 本の描画は合計 55.731 秒、界の符号化は 38.891 秒。編集時間は含めない。別角度は接点カメラの 88 コマ。全コマを復号して時刻・大きさを検査。全コマを人が目視した意味ではない。

**画質の判定は試作**。遠景の茶色の面は今回の MRQ カットに現れなかった。大きな三角形の雪境界、近景の格子と外周の直線、氷の反復模様、露岩の尖った雪の切れ目が残る。刃の接写は先端が画枠外。支持する手は無く、全身を写せば道具は浮いて見える。人物のリグ、荷重による圧密、気象の実測、写真・映画品質の保証は含めない。遠景の峰は部分形状。次は露岩の被覆境界を距離に応じた連続マスクにし、中心と外周の法線と影を同一座標で照合する。

## 基準を失わない

1. インストール版 MCP の project_list → world_list → world_inspect（include_keyframes=true）。[KAI-SM01](summit-exchange.md) 世代 7 と比較用世代 20、KAI-R12 世代 5 を照合。旧台帳が参照した報告は #34 で追記されたため現行ファイルでの一括検査が失敗した。台帳の記録版 18c05cb の Git blob でハッシュ一致。旧台帳を書き換えない。
2. 新規の別作品で 4 個の GLB のバイトと 3 種の生成形状を引き継ぎ、70 配置を再構成。拘束前の 7 キーを基準の世代 5 の控えから読み、世代 7 の接触入力と天候で再ベイクし、event の一致を検査した。接触 1.25 秒、粉雪 96 粒、seed 88、半径 145 mm、深さ 34 mm。原形・0 秒・打ち込み時を区別する。
3. 新旧の ID は対応表で管理。昼の稜線、1.5 秒、1280 × 720、high。旧撮影と別作品の RGB 平均絶対差は 0.000135、差のある画素 161。姿勢を度数で再入力したこともあり、完全な画素一致は主張しない。研究のみの変更を順次新しい版にした。照明の対照実験だけ別の作業用領域で同じ ID・head の検証済み複製を編集し、正式な作品棚には一つだけ登録する。

## 雪・白い樹脂・布・金属

[球の対照試験](dawn_response.py)。半径 125 mm、同形状・同じ組ごとの線形基色。左から雪（粗さ .88、微細な法線）、白い樹脂（.17）、織物（.85、周期的な法線）、金属（.21、金属度 .98）。正面と斜め上、太陽の高度 / 方位を 33 / 54、33 / −54、8 / 54 度。50 mm、センサー高 24 mm、1.25 EV、露出固定。表は正面の各投影中心から半径 99 px 内、8 bit RGB 3 成分平均の 99.9 パーセンタイル。放射輝度の測定ではない。

| 高度 / 方位 | 雪 | 白い樹脂 | 織物 | 金属 |
|---|---:|---:|---:|---:|
| 33 / 54 | 223.7 | 242.7 | 136.3 | 247.7 |
| 33 / −54 | 222.7 | 242.7 | 136.3 | 247.1 |
| 8 / 54 | 178.7 | 223.7 | 100.7 | 243.7 |

太陽を左右に動かすと樹脂と金属の小さな明部が移り、粗い面では広がった。低い太陽では他の球の影も入る。照明・視線への反応の確認に限る。色と法線・粗さの寄与を個々に分離した値ではない。

本編では編地のうねりと折り返しは形状、糸の方向とざらつきは法線マップ、粗さは線形、色は sRGB。岩は鉱物の縞と切れ込み、雪は風筋、氷は低い粗さと層を使う。512 角の周期ノイズ、seed 1407。固定の投影 UV は急斜面で伸びる。山では上向き法線、方位、高さ、周期的な変動から露岩・霜・雪を分けた。気温や風を変えると堆積まで変わる仕様ではない。手前の衝突面は界の生成版 2。異方性反射、表面下散乱、物理的な氷の屈折、新しい微細変位は未採用。平滑な樹脂との違いがあることは雪の散乱モデルの正しさを保証しない。

## 何が画像を変えたか

[測定](dawn_metrics.py)。高画質 1280 × 720、同じカメラ・時刻・露出での RGB 平均絶対差（0〜255）。比較ごとに参照画像を変える。照明は 1.5 秒、素材は 1.34 秒。

| 試験 | 対照と変更 | 測定値 |
|---|---|---|
| 表面 | 下見の世代 8 と 9、法線・粗さ・色の追加 | 帽子と氷 6.844、接点 5.469、遠景 1.296 |
| 霜 | 材質区分を追加する前後、同じ地形 | 霜の峰 8.169、山の背 5.909 |
| 昼と朝 | 高度 34° と 6°、方位 76° | 衝撃 105.511、山の背 75.873 |
| 方位 | −76° と 76° | 鋼 41.272、接点 54.390 |
| 地表からの反射色 | 地表反射率 RGB .05 と (.69,.77,.88) | 衝撃 4.895、山の背 9.815 |
| 霞 | なしと視程 6.5 km・高さ 360 m | 山の背 39.467、東の雲海 70.319 |

朝は空 1.56、標高 3300 m、エアロゾル .58。2° と 4° は手元が暗く、8° と 11° は遠景の赤みが弱い。6° を採用。露出固定の昼は明部が飽和する。地表の設定は環境照明の近似で、特定の雪から岩への光路は測定していない。山の背の RGB 平均の画面内標準偏差は霞なし 38.18、あり 25.06。東の雲海は 37.43 → 45.73。空の明るい方向は画面全体の差が増す場合もある。距離だけの関数を画像平均から推定しない。対照試験後、朝に戻した山の背は PNG の SHA-256 一致。

## 撮影と描画方式

- [撮影試算と MCP](dawn-camera.md)。時刻 1.5 秒、赤い糸は 60 mm、センサー高 24 mm、水平画角 39.146°。同じ F3.5、合焦 .69 m / 1.14 m。Cycles 5.3.1 OptiX、960 × 540、24 samples、8.369 / 8.762 秒。鋼は 65 mm、.48 m、8.809 秒。開口によるぼけは画面全体の平滑化と別に撮影した。シャッターは計画値。
- 山の背を霞なし、同じ形・空・太陽・カメラ・露出で界と Cycles で比較。露出前の線形輝度平均 .017878 / .015121、EV 絶対差中央値 .234、95% 点 1.213。間接光や遮蔽、透過の扱いとサンプル数が違う。差は測れるが、実写の正解はない。
- Unreal 5.9.0 へ 1.5 秒を v2 で転送。81,255,772 B、67 粒を含め 152 / 152 配置、地形 66,049 頂点から代表点の差 0 cm。最大軸差は初回 .03125 cm、再起動後 .015626 cm 以下。部分遠景と地形の自動 Nanite を従来どおり外した。自動化の Condition failed は初回ログに 17 行。13 台の水平画角差は独立 Cine Camera で最大 .000008° 以下。標準取込は登攀 −29.668°、山の背 −20.181°。Sequencer の山の背の 1 コマを再読込し MRQ で稜線を目視。元の投影と峰の並びは対応し、広い遮蔽は見られなかった。
- Deferred、Sky Atmosphere、可動太陽 8、手動 −1 EV、1280 × 720。元より暗く山の陰の金属や色の差を評価する用途には不向き。r.DynamicGlobalIlluminationMethod / r.ReflectionMethod / r.Shadow.Virtual.Enable を起動ごとに 0/0/0、1/1/0、1/1/1 に指定、ログで確認した。前二者の差は 1,745 画素、平均絶対差 .00226。後二者は同一 PNG。r.GenerateMeshDistanceFields=0、r.RayTracing=0。r.PathTracing=1 でも前提を満たさず、Path Tracer による描画は未達。Lumen の有効性や VSM による改善も判定保留。次は距離場とハードウェア RT を別途準備した専用プロジェクトで、近い遮蔽物と反射面を置き、十分なウォームアップをとる。使用中のプロジェクト設定は変更していない。

[距離別の輪郭・1 万配置](dawn-lod.md) と [4 条件の連続 VFX](dawn-fx.md) は独立した合成作品。LOD は樹木の切替が見えるため要改善。実写の足、Niagara、Chaos、雪山の動的 Sequencer の検証に置き換えない。

## 再現、失敗と保存

[CE02 と同じ Python 環境](contact-lab.md)。Python 3.14.8、NumPy 2.6.0、PyAV 19.1.0、Pillow 13.0.0。$old は KAI-SM01.json を exports に持つ作品、$pre は同じ世界のベイク前の summit.json（非公開の生成記録）、$cli はインストール版。入力は台帳で照合した自作の SM01 専用。検査を無効にする Python の最適化オプションを使わない。各段階の終了コードを確認して次へ進む。専用の空き領域に限る。

~~~powershell
cargo xtask fast
cargo xtask cargo build -p kai-cli
$dev = (Resolve-Path target/debug/kai-cli.exe).Path
$lab = Join-Path $env:TEMP ("SM02-" + [guid]::NewGuid())
$stage = Join-Path $lab stage
& $py -X utf8 -B docs/research/dawn.py $cli $stage $old $pre
& $py -X utf8 -B docs/research/dawn_take.py $cli $stage setup
& $py -X utf8 -B docs/research/dawn_surface.py $cli $stage
& $py -X utf8 -B docs/research/dawn_finish.py $cli $stage
& $py -X utf8 -B docs/research/dawn_controls.py $cli $stage lock
& $py -X utf8 -B docs/research/dawn_cut.py $cli $stage
& $py -X utf8 -B docs/research/dawn_response.py $cli "$lab/response"
& $py -X utf8 -B docs/research/dawn_controls.py $cli $stage controls
& $py -X utf8 -B docs/research/dawn_cycles.py $dev $stage
& $py -X utf8 -B docs/research/dawn_pair.py $cli $stage clips
& $py -X utf8 -B docs/research/dawn_pair.py $dev $stage rack
& $py -X utf8 -B docs/research/dawn_metrics.py $lab
node --test cloud/windows.test.mjs
& $py -B -m doctest docs/research/dawn_fx.py adapters/unreal/kai_import.py
cargo xtask full e2e
~~~

- 本番探索時には段階実行。各段階の出力を使い、コードを整えた後に再照合した。全制作を空から通した二度目の実行はしていない。切替前後のカメラが違う画像を比較しない。世代 8 → 9 は下見、14 → 15 は着霜、17 が本撮り。比較動画 weave は世代 17 の複製でニット帽と氷の版だけ取り替えた。compare は昼と朝、draft と high をそれぞれ 48 コマで比較。正式作品に試験用の履歴を追記しない。
- rack は同じ世代のカメラ「赤い糸」で 1.5 秒から 24 fps、12 標本。開口 F3.2、合焦 .68 → 1.22 m、800 × 450、16 samples。4 コマずつ保持した 1/4 速の確認用。7 点目の焦点値が保存 JSON の 0.9083709716796875 から job_status で末尾 6 となり十進での完全一致検査が停止。保存済みジョブに戻り、試算と保存したレンズ・head・カメラ・時刻、画像 SHA-256 を照合して残りを撮影した。MCP での浮動小数再変換は未修正。
- Unreal は [既存の実行手順](unreal-exchange.md)。sun.json の path と transfer_id を使い、専用プロジェクトで PREVIEW → 別プロセスで VERIFY → MRQ。比較は同じマップに対する起動引数の例として `-ExecCmds="r.DynamicGlobalIlluminationMethod 1,r.ReflectionMethod 1,r.Shadow.Virtual.Enable 0,r.DynamicGlobalIlluminationMethod,r.ReflectionMethod,r.Shadow.Virtual.Enable,r.GenerateMeshDistanceFields,r.RayTracing,r.PathTracing"`。上書きなし、結果の連番とログを一回ずつ照合。MRQ の出力を $lab/mrq.png として保管する。[B](dawn-lod.md) の比較一覧を lod/comparison、[C](dawn-fx.md) の動画を fx/plates に置くと `dawn_gallery.py $lab` で静的な比較画面を生成できる。
- 入力と控えは非公開台帳 KAI-SM02。復旧は各相対名に対応する SHA-256 の内容を空き領域に展開し、ハッシュ照合、インストール版 MCP で再読込。既存の作品棚に上書きしない。研究 ID と生データの対応、失敗ログ、描画時の転送は非公開のまま保管する。

## 個別依頼の窓

[ADR 0056](../adr/0056-delegated-window.md)・[手順と契約](../contracts/delegated-window.md)。旧版は未対応。本人が指定した視点だけを計画し、本人の登録端末で一件ずつ確認する。本編や素材は送れない。自動送信・代理操作はしない。

PC は試験用の描画器とローカル Worker で検証。旧 Worker の拒否、同名カメラ、対象や許可の変更、復旧、使用済み、登録・取消・期限を検査した。別端末 2 件で完了処理が重なると片方が 409 となる失敗は、順番に処理し待機後にも許可を再検査して修正。合成画面は送信確定前まで。クラウド本番、登録端末での本人操作、実作品の遠隔受取は個別の導入・確認記録が必要。

## 根拠と適用範囲

- [Blender Principled BSDF](https://docs.blender.org/manual/en/dev/render/shader_nodes/shader/principled.html) の粗さ、金属度、布の光沢と内部散乱の区別を参照。開発版資料。既存の界の PBR とテクスチャで扱える部分を採用し、実行版は 5.3.1。
- Bruneton・Neyret [Precomputed Atmospheric Scattering](https://doi.org/10.1111/j.1467-8659.2008.01245.x) の要旨と [Sky Atmosphere](https://dev.epicgames.com/documentation/en-us/unreal-engine/sky-atmosphere-component-in-unreal-engine)。方向と距離を分けて観察。大気計算の移植や実測値への適合はしていない。
- Epic の [Lumen](https://dev.epicgames.com/documentation/unreal-engine/lumen-global-illumination-and-reflections-in-unreal-engine)、[Virtual Shadow Maps](https://dev.epicgames.com/documentation/unreal-engine/virtual-shadow-maps-in-unreal-engine?application_version=5.9)、[Path Tracer](https://dev.epicgames.com/documentation/en-us/unreal-engine/path-tracer-in-unreal-engine) の前提と用途を参照。設定値だけで有効としない。実装例のうち詳細度は B、粒の識別は C に記載。エンジンのコードや第三者モデルの複製なし。
