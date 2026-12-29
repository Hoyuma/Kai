# KAI-SM02-C　接触の前後を 32 コマずつ Unreal で追う

2026-12-29。Windows、界 0.10.0（fb81f8c）の MCP、UE 5.9.0。開発の起点は 9c31a80。[ADR 0055](../adr/0055-dawn-fx.md) と[実験の契約](../contracts/dawn-fx.md)。対象は [KAI-CE02](contact-lab.md) の測定棒から作った**別の合成作品**。雪稜の撮影版を UE で連続再生した実験には数えない。

## 何を渡せたか

棒の先端が原点に 1 m/s で接近する。平地 10 m、64 分割、中心の focus 0.08。6/24 秒で接触し、15/24 秒まで支え、16/24 秒で離れる。seed 88、48 粒、跡の半径 145 mm。4 条件は別作品で、各 32 コマを同じ世界 ID、世代、head、配置、固定版のまま検査した。深さは硬雪を想定した 8 mm と、深く沈む 34 mm を手で設定。圧力・力・密度の推定はしていない。

| 条件 | 風 +X m/s | 放出時の平均直径 mm | 平均生存コマ数 | 11/24 秒の生存数・平均 X cm | GLB 合計 byte | 作成秒 |
|---|---:|---:|---:|---:|---:|---:|
| A　雪 8 mm | 1.6 | 7.080 | 5.958 | 29 ・ 15.775 | 60,273,200 | 16.803 |
| B　雪 34 mm | 1.6 | 7.080 | 5.958 | 29 ・ 15.775 | 60,273,200 | 16.346 |
| C　粉雪 34 mm | 1.6 | 2.533 | 4.813 | 20 ・ 21.437 | 60,264,520 | 17.215 |
| D　粉雪 34 mm | 0 | 2.533 | 4.813 | 20 ・ 1.211 | 60,264,676 | 28.627 |

- 作成秒は MCP 起動前から作品と 32 回の書き出し、再読込、プロセス終了まで。回ごとのキャッシュと他の負荷を統制していない。媒体容量は GLB 本体の和。
- A → B は深さだけが変化。支持中の 10 コマすべてで先端と変形地形の鉛直差は 0 mm。四条件とも接触以後 193 頂点が変位し、全粒が消えてもその形が残った。離脱後の最終標本では先端の高さは原面から 250 mm、凹みの中心からは約 258 mm と 284 mm。深さの変更だけでは飛散の分布は変化しない。
- B → C で細かい粉雪ほど風に流されやすく、C → D で平均 X が 20.226 cm 戻った。C では 6〜15 コマの生存数が 48、48、44、33、25、20、9、3、1、0。単なる配列位置を使うと、例えば 12 コマ目の生存列は放出番号 0、1、2、11、21、30、39、40、44 なので、4 個目を放出番号 3 と誤認する。寿命は放出から最初の不在までの離散値。物性の妥当性は未確認。
- 位置と直径はイベントごとの放出順から別計算し、同時刻の GLB 変換と一意に照合。全 128 コマ、延べ 1,034 粒で最大差 0.000006974 cm 以下。GLB 変換と台帳の配置・寸法も各軸 0.001 cm 内。二重対応、曖昧な位置、粒の欠落、位置差、時刻と head の違いで拒否する負例を doctest に残した。
- UE の Python コマンドレットを 4 回起動。原形と接触時に地形を一時 ProceduralMeshComponent に転記し、全コマで地形と棒の各セクションの全頂点・索引を取得。棒の位置と、粒別の一時 SceneComponent の位置・直径用の尺度・可視フラグを読み戻し、数値の最大差は 0 cm、索引と可視フラグも一致。GPU を使わず、登録前のコンポーネントにデータを保持した試験。粒の描画メッシュは作らず、影・散乱、Actor のレベル保存、Sequencer、Niagara、Chaos、MRQ の再生は検査していない。

## 検査手順

[計測棒の準備](contact-lab.md)と同じ Python 環境を使う。下記の変数はローカルの Python、界 CLI、UnrealEditor-Cmd.exe、専用の空の .uproject をそれぞれ指定。PythonScriptPlugin と ProceduralMeshComponent が使える環境で行う。既存の UE セッションと同時に使わない。実験スクリプトとアダプターはリポジトリ内の位置で実行し、自分でこの実験で生成した入力に限る。各コマンドの成功とログを確認して進む。

~~~powershell
$root = Join-Path $env:TEMP ("SM02-C-" + [guid]::NewGuid())
& $py -B -m doctest docs/research/dawn_fx.py
& $py -B docs/research/dawn_fx_export.py $cli "$root\powder" powder --depth .034
& $py -B docs/research/dawn_fx_export.py $cli "$root\hard" snow --depth .008
& $py -B docs/research/dawn_fx_export.py $cli "$root\soft" snow --depth .034
& $py -B docs/research/dawn_fx_export.py $cli "$root\calm" powder --depth .034 --wind 0
$adapter = (Resolve-Path docs/research/dawn_fx_ue.py).Path
foreach ($name in 'powder','hard','soft','calm') {
    $env:KAI_FX_STRIP = "$root\$name\strip.json"
    & $py -B docs/research/dawn_fx.py $env:KAI_FX_STRIP
    if ($LASTEXITCODE) { throw "strip" }
    $env:KAI_FX_SHA256 = (Get-Content -Raw "$root\$name\checked.json" | ConvertFrom-Json -AsHashtable).strip_sha256
    & $exe $project -run=pythonscript "-script=$adapter" -nullrhi -unattended -noanalytics -NoSound -NoP4 -NoLiveCoding -corelimit=4 -NoAssetRegistryCache "-abslog=$root\$name\ue.log"
    if ($LASTEXITCODE) { throw "UE" }
}
& $py -B docs/research/dawn_fx_chart.py $root "$root\plates"
~~~

[生成](dawn_fx_export.py) → [照合](dawn_fx.py) → [UE](dawn_fx_ue.py) → [計測図](dawn_fx_chart.py)。非公開台帳 KAI-SM02-C で各 strip.json（転送 ID、接触計測、世界）、checked.json、ue.json、ログと plates/metrics.json を保護。plates/frame-11.png は X・Y の投影と地形中央の断面。橙・白は放出番号の奇偶を区別し、粒径のみ 2 倍。plates/contact.mp4 は 1/4 速の計測図、1600×900、24 fps、無音。128 コマすべての時刻を復号検査した。旧 PyAV 設定の非推奨警告を受けて cctx に変更し、再符号化後も動画・静止画・集計の 8 ファイルが SHA-256 一致。重複だけを整理。研究用控えの 343 ファイルは ZIP からメモリーへ展開し、全件で SHA-256 が一致した。

## 独立レビュー後の追試

粉雪の strip.json をメモリー上で複製し、state.nodes の revision_id だけを変更すると、修正前は 6 コマ目の検査を通った。イベント側の照合だけでは、別途取得した world_inspect と world_contact の対象が同じ固定版だと保証できない。3 者と v2 配置の ID・固定版、world_inspect と v2 の資産 ID、地形・気象・世代、GLB で測った粒数を突き合わせるよう修正した。時刻、飛行時間上限、跡と代表点の有無は引き続き既存アダプターの load_exchange でも検査する。

修正後に doctest 16 件が合格。各条件で state.nodes の node_id、revision_id、asset_id を一つずつ置き換えた計 12 件はすべて拒否。保存済みの正常な 128 コマは再計算後の JSON が旧 checked.json、UE の読出し差を除いた ue.json と一致した。修正後の UE プロセス再起動は実施していない。保管した ZIP の scripts は当初の測定時点で、再検査用には Git の修正版を使う。

## 採否と次の検査

[Niagara のイベント](https://dev.epicgames.com/documentation/en-us/unreal-engine/events-and-event-handlers-in-niagara-effects-for-unreal-engine) の永続 ID と CPU 制約を参照。[メッシュの作成](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ProceduralMeshComponent?application_version=5.6)と[読出し](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ProceduralMeshLibrary?application_version=5.6)は公開資料の該当 API と導入済み 5.9 ヘッダー・実行結果を照合した。雪の解法候補は [KAI-CE03](physics-sources.md) に記録済み。

短い検査には採用。配列番号の接続、毎コマの全 GLB 複製を長尺に使う方法は不採用。今回の Python は界の乱数と運動式に依存し、極端に近い粒や丸め差で一意に照合できない場合は失敗する。次は界で放出番号を直接発行し、降雪の周期を区別する。原形を共有して変形差分と寿命を保存し、UE の描画で接触時と離脱時の影・粒の消失を調べる。現行の動的 sequence 要求の拒否は維持。
