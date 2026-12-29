# KAI-SM03 の再現と復旧

[観察と採否](alpine.md)・[撮影契約](../contracts/alpine.md)。専用の非公開の実験領域だけで行う。旧作品を含む実データ、ツール本体、添付画像はリポジトリに含まない。古い作品を上書きしない。実験とは別に通常の界のレンズ撮影は UI と MCP の両方から使える。

## 事前条件

- Windows でリポジトリのルートから。新しい専用領域の絶対パスを KAI_LAB、インストール済み CLI (今回 0.11.0) を KAI_LAB_CLI、[SM02 と同じ実験環境](dawn.md) の Python を KAI_LAB_PYTHON、5.3.1 の実行ファイルを KAI_BLENDER、UE 5.9 の UnrealEditor-Cmd.exe を KAI_UE に設定。最適化で検証を外さない。Blender は OptiX が必要。UE は専用の DX12・SM6 と DXR のプロジェクトを生成する。既存プロジェクトに向けない。
- 非公開台帳の作品棚に「雪山研究 旧版 KAI-R12」「雪山研究」「薄明の雪稜 KAI-SM02」を用意し、実験領域の親に summit.json と SM02/version17.json を置く。別の PC では検証済みの保存物を復元して利用する。同じ作品名が既にある場合に再取り込みしない。
- 事前にディスクを確認する。今回の実験領域は 35 GiB を上限に設定、別に 10 GiB 以上の空きを維持。UE のキャッシュは別に増える。重いジョブは cargo xtask を一つずつ。待っている間に別の起動経路を使わない。
- 次のコードは PowerShell。各行の失敗時は先へ進まない。世代や固定版の手編集、.lock の削除、別のエンジンや低画質への切替はしない。

~~~powershell
$root = $env:KAI_LAB
$project = Join-Path $root '風刻の峠 KAI-SM03'
$python = $env:KAI_LAB_PYTHON
function Write-AlpineTracks($label) {
    $json = Get-Content "$root\$label.json" -Raw -Encoding UTF8 | ConvertFrom-Json
    $inputFile = Join-Path $project $json.path
    $name = if ($label -eq 'dawn') { 'tracks' } else { "$label-tracks" }
    cargo xtask cargo run -p kai-core --example alpine -- $inputFile "$root\$name.json"
    if ($LASTEXITCODE -ne 0) { throw $label }
}
cargo xtask alpine inventory setup capture
Write-AlpineTracks dawn
cargo xtask alpine DayControl:day:raw:1176:2376:128:13:still North:day:master:1176:2376:128:13:still
cargo xtask alpine Control:dawn:raw:1920:1080:96:8,5,9,6,7,10,4,11,12:still
cargo xtask alpine Quartz:dawn:master:1920:1080:96:8,5,9,6,7,10,4,11,12:still
cargo xtask alpine Proof:dawn:master:1280:720:32:8:19-43 proof
cargo xtask alpine massif ridge horn pass saddle sunrise
Write-AlpineTracks sunrise
cargo xtask alpine lineage edit
~~~

A の撮影当時の worker は ff4c7c4 の内容で改行は CRLF。その後の機能追加で同じカメラ・形状でも実装指紋が異なる。旧記録に今の出力を継ぎ足さず、新しい名前の計画にする。B の中間版は ridge、horn、pass、saddle の順。旧工程試作の撮影器をすべて保存してはいない。地形・配置は版と生成条件を残す。lineage は三版の山と横尾根をメモリーに再生成し、固定版の GLB の指紋を照合する。

## Unreal

~~~powershell
$env:KAI_LIMIT_MIN = 40
cargo xtask alpine ueimport ueverify ueconfig uepath uelumen
cargo xtask alpine uegrade ueplate uelight uebake uecheck uefx mrq
cargo xtask alpine ueprobe uespray ueplume plume
cargo xtask alpine sun-ueimport sun-ueverify sun-uegrade sun-ueplate sun-uelight
cargo xtask alpine sun-uebake sun-uecheck sun-uefx motion
cargo xtask alpine sun-uefine sun-uestream
cargo xtask alpine sun-uechaos
~~~

UE のマップと設定を再生成するのは新しい実験領域だけ。A と B の実験を同じ Summit プロジェクト内の異なる転送 ID に分ける。専用の KaiScene と KaiSequence は取込標本、KaiRidge と KaiSummit は露出を変えた標本、KaiAction と KaiFX は 20〜59 コマの動き。KaiPlume と KaiBurst は Niagara 試作。ファイルは Saved/MovieRenders 以下、転送 ID の先頭 24 桁で追う。結果のあるフォルダに再描画しない。反復失敗はログで確認し、成功と分ける。

## 長い撮影

初めに 6 台を単色、材質、照明・大気・飛雪で比較し、採用した条件で静止画を撮る。それを目視してから試写、その後に残りのカットを撮る。再開時はコマの PNG と台帳を同じ場所に残す。予定容量は幅 × 高さ × 8 × (未確定コマ数 + 1)。動画の組立時に別の空きも検査する。

~~~powershell
$env:KAI_LIMIT_MIN = 75
cargo xtask alpine Shape:sunrise:clay:1152:1152:32:0,1,2,3,4,5:still
cargo xtask alpine Skin:sunrise:surface:1152:1152:32:0,1,2,3,4,5:still
cargo xtask alpine Cloud:sunrise:master:1152:1152:32:0,1,2,3,4,5:still
cargo xtask alpine Print:sunrise:master:2048:2048:192:3,4,5,0,1,2:still
cargo xtask alpine Detail:sunrise:master:1440:1440:64:6,8,7:still
# 画像を見てから試写
cargo xtask alpine Take8:sunrise:master:1440:1440:64:8:cut rush
# 試写を確認してから各カットの順番を個別に取る
foreach ($shot in 0,2,4,5,3,1) {
    cargo xtask alpine "Take${shot}:sunrise:master:1440:1440:64:${shot}:cut"
    if ($LASTEXITCODE -ne 0) { throw "Take$shot" }
}
cargo xtask alpine film inspect-film
~~~

カメラ番号は 0 始まり。採用区間は半開区間、0 [0,96)、2 [0,72)、8 [19,43)、4 [43,116)、5 [0,72)、3 [33,117)、1 [32,116)。正方形のセンサー高を基準にしたカット。モーションブラーや中間コマの合成は使わない。Cycles では近接 4 が 0.86 m、5 が 2.62 m、6 が 0.74 m、7 が 0.49 m、8 が 0.64 m。F8、7 と 9 は F14、遠景は被写界深度を切る。露出は界のカメラ値から朝は 2.95、昼は 2.65 を引く近似。色変換は AgX、Medium High Contrast。静止画とコマの原本は RGB 16 bit PNG。鑑賞用は 8 bit H.264、BT.709、4:2:0、CRF 15。組立後に全コマを復号し、個数、寸法、時刻を照合。

inspect-film は組立済みの動画を再度復号し、各カット内で前のコマとの差が最も大きい箇所を列挙する。8 bit Y 信号の全体平均の変化量と、各画素の絶対差の平均を区別する。境目のカット変更は除外する。自動判定では局所的なちらつきと意図した動きを区別できないため、候補とその前後を目視する。

## 中断と失敗

- 進捗は `& $python -B -X utf8 docs/research/alpine_progress.py film` で未開始も含む 505 コマ。個別は末尾に film の代わりに Take8 Take0 など。予定時間はそのカットの確定時間の中央値による概算。台帳があるだけでは成功にせず、再開・組立時に各ファイルを SHA-256、PNG 形式、画素数、ビット深度、復号で検査する。
- 自分の撮影の計画ディレクトリに STOP ファイルを作る。描画中なら当該コマを確定後、次の直前で停止して非ゼロ終了する。ログを保存し、STOP だけを別名に変え、同一コマンドを再実行。計画と装置、Blender、worker、元版、時系列を照合する。失敗コマの記録がなければ別名で再撮影し、残っている画像は消さない。破損した台帳がある場合だけ例として `cargo xtask alpine repair:Take8:08-0031` でその台帳を隔離してから、同じ計画を流す。正常時の隔離は拒否する。
- 時系列を確かめ直す場合は Write-AlpineTracks 内の cargo コマンドの末尾に `--verify` を追加。欠けたハッシュを手で作らない。全時刻を界で再評価し、一致したときにだけ指紋を確定する。
- 同じ絶対パス、改行コードまで同じ worker が再開の条件。別の場所、別ビルド、カメラ変更は新規計画とする。途中の動画は採用しない。確定したフレームから再エンコード可能。動画の改名後に対応表が未確定なら、同じ入力の組立で照合を経て確定処理を再開する。

## 保管と閲覧

~~~powershell
& $python -B -X utf8 -m doctest adapters/unreal/kai_import.py docs/research/dawn_fx.py
& $python -B -X utf8 docs/research/alpine_test.py
& $python -B -X utf8 docs/research/alpine_edge.py
cargo xtask alpine gallery screen vault
& $env:KAI_LAB_CLI takeover --check $root
# 対象がこの新規作品だけで、作品棚に同名・同一 ID がないとき一度だけ
& $env:KAI_LAB_CLI takeover $root
& $env:KAI_LAB_CLI takeover --check $root
cargo xtask alpine readback
cargo xtask full e2e
~~~

閲覧は作品の exports/KAI-SM03.html。端末の参考画像は PC の非公開作品内に限り Reference.jpg、Goal.jpg の任意リンクを用意した。組立前に同名の HTML が既にあれば別の実験領域で行う。takeover は元を変更しない。作品棚と実験領域の全ファイル、二つの世界の head・キー・環境を再照合する。screen は撮影設定と報告・再現手順のスナップショットを一緒に書く。その後の保管・配備結果は Git の STATUS を参照。vault は六景、比較ページ、各動画と台帳を必須とし、過去のアーカイブが有効でも作業側の作品が変わっていれば終了する。別版を確定するときに保護済み ZIP や protected.json を置き換えない。

保存用 ZIP は protected.json の sha256 で識別し、names.json が相対名から objects/ 内の内容アドレスへの対応表。アーカイブを公開しない。復元時は空の専用領域に必要な相対名を選び、親ディレクトリを逸脱しないことと SHA-256 を確かめながら新規作成する。vault の再実行は既存のアーカイブから一つずつ実際のファイルへ戻して指紋を確認する。巨大なフレーム列は照合記録だけをアーカイブに含め、一次ファイルを別途保護する。UE の DerivedDataCache や Intermediate と撮影済みの Saved/MovieRenders を一括で扱わない。閲覧用の動画や画像は窓の送信対象外で、今回の送信は保留。
