# Unreal との世界の受け渡し実験

2026-12-29。[ADR 0035](../adr/0035-unreal-exchange.md)、[契約](../contracts/unreal.md)。[ADR 0039](../adr/0039-interchange-axis.md) で UE 5.9.0 の軸を補正。実機結果は末尾。

## 調べた範囲

- Epic [Interchange Import Reference](https://dev.epicgames.com/documentation/en-us/unreal-engine/interchange-import-reference-in-unreal-engine) のレベル取り込み部分。GLB のシーンを取り込める。材質の組み立て、Nanite、ライトマップ等の各設定は個別に検証が必要。
- Epic [Editor での Python](https://dev.epicgames.com/documentation/en-us/unreal-engine/scripting-the-unreal-editor-using-python) の起動方法。ここではレベルを扱うため、完全な Editor を開く ExecutePythonScript を使う。
- Epic Python 5.6 リファレンスの [InterchangeManager](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/InterchangeManager?application_version=5.6)、[ImportAssetParameters](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ImportAssetParameters?application_version=5.6)、[LevelEditorSubsystem](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/LevelEditorSubsystem?application_version=5.6)、[EditorAssetSubsystem](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/EditorAssetSubsystem?application_version=5.6)、[Actor](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/Actor?application_version=5.6) の該当関数。5.9.0 の実行経路を確認。ほかの版は未検証。既存のレベルを閉じる操作があるため、別プロセスの実験用プロジェクトに限る。
- Epic [座標系](https://dev.epicgames.com/documentation/en-us/unreal-engine/coordinate-system-and-spaces-in-unreal-engine) の軸の定義を参照。照合ではカメラの正面方向を基準にする。Interchange の標準変換が一致するかは非対称な箱で確認する。
- Epic [USD](https://dev.epicgames.com/documentation/en-us/unreal-engine/universal-scene-description-in-unreal-engine) の Stage、レベル取り込み、シーケンスの部分。構造を保ちやすいが Beta。まず同じ GLB を既存の Cycles と比較でき、SDK 依存の増えない方式を採った。スクリプトは界で書き、エンジンのコードと素材は含めない。

## 再現

1. 検証用作品で原点から離した幅 2・高さ 1・奥行き 4 m の箱、親、カメラを置く。world_inspect の world_id と generation を使い `world_unreal_export` に project・world_id・base_generation・time を渡す。台帳と GLB は同じフォルダーに残す。time は秒。省くと保存姿勢、0 なら時刻 0 のキーを採用する。
2. UE の無い PC でも次の入力照合はできる。シェル変数はこの作業中だけ使う。transfer_id は界の返り値を控え、受け取ったファイルから作り直さない。台帳にはローカルディスク上の絶対パスを使う。UNC とデバイスパスはファイル照会前、リンクと Windows の再解析ポイントはルートから順に拒否する。ドライブ文字に割り当てた共有やマウント先までは判別しないため使わない。

```powershell
$env:KAI_UNREAL_MANIFEST = 'C:\<作品>\exports\unreal-<transfer_id>\manifest.json'
$env:KAI_UNREAL_ID = '<transfer_id>'
python -B -c "from adapters.unreal.kai_import import load_exchange; from pathlib import Path; import os; print(len(load_exchange(Path(os.environ['KAI_UNREAL_MANIFEST']), os.environ['KAI_UNREAL_ID'])[1]['actors']))"
```

3. 契約と利用許諾を確認済みの UE 環境で、空の専用プロジェクトに Python Editor Script Plugin、Editor Scripting Utilities、Interchange の GLB 読込を用意する。既存作品・配布用プロジェクトを指定しない。UE に渡すスクリプトはリポジトリの [kai_import.py](../../adapters/unreal/kai_import.py) に固定する。作品フォルダーのスクリプトを指定してはいけない。

```powershell
$adapter = (Resolve-Path -LiteralPath 'adapters/unreal/kai_import.py').Path
& '<UE>/Engine/Binaries/Win64/UnrealEditor-Cmd.exe' '<専用プロジェクト>.uproject' "-ExecutePythonScript=$adapter" -unattended
```

4. 新規マップ /Game/Kai/Transfer_…/KaiScene と result.json を確認する。終了コードだけで成功と判断しない。中断時に生成途中のアセットが残る場合がある。再実行は新たに書き出して別 ID で行う。
5. `world_unreal_inspect` に project・world_id・transfer_id を渡す。matched は UE の Actor ラベルが一意に対応し、[get_component_by_class](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/Actor?application_version=5.6) で CameraComponent または [StaticMeshComponent](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/StaticMeshComponent?application_version=5.6) とメッシュ実体を確認できた件数。同名の空 Actor、重複、改名されたものは推測しない。unmatched が残れば全体の一致は判断できない。差分は UE の報告値から台帳の目標を引いた cm。メッシュのローカル外接箱を変換した箱と Actor Bounds は、結合や回転で差が出うる。0 でも光学設定・回転・材質・動きの一致は示さない。次はカメラ、骨格、キーの対照データを追加し、Sequencer と MRQ で画を比べる。

## 測定記録の上限

従来の 8 MiB は散布 50,000 件で 1 件あたり約 167 バイト。位置・寸法 6 値の小数桁によって超過する。配置 5,000 件・散布 50,000 件・地形 1 件・カメラ 64 件を含められるよう最大 60,000 件とし、固定形式のラベルと 6 値で 1 件 256 バイトにヘッダー 512 バイトを見込み、両側で上限を 16 MiB とした。取り込み前に件数とラベルを検査し、明示的なアセット・レベル保存前に数値と記録サイズを検査する。新規レベル作成や Interchange 自体による書き込みまでは取り消せない。

## 手元での結果

`python -B -m doctest -v adapters/unreal/kai_import.py` で Python 3.14.8 の 18 例が成功。UNC・デバイスパスの拒否、模擬 Actor の部品とラベルの照合、60,000 件で 8 MiB を超える記録の生成、件数超過の拒否を検査した。60,000 件での Editor 起動・取り込みは未検証。

Python の標準ライブラリで台帳と GLB のヘッダーを合成し、転送 ID、GLB のヘッダー、台帳の改変、外部画像・バッファの URI、ノード名の不一致をそれぞれ拒否した。Actor を模したデータで外接箱の半径を 2 倍した寸法と、一意に対応しないラベルの除外を確認した。UE 本体は使用していない。界の回帰試験は `cargo xtask cargo test -p kai-testkit --test it unreal_`。

## Windows 実機での座標校正

D の専用プロジェクト、Launcher 版 5.9.0、UnrealEditor-Cmd、-nullrhi -unattended -NoSound -noanalytics、固定 Python と上記の手順。界の MCP から GLB と台帳を書き出し、取り込み後の result.json を world_unreal_inspect で照合した。GPU 描画・画質比較を含まない。SDK やプロジェクト、ログ、生成物は Git に入れない。

2 × 1 × 4 m の箱を (3, 1, 5) m、カメラを (4, 2, 11) m に置いた。初回は 2/2 対応しても座標の最大差が 1,500 cm。UE 5.9 の新しいルートだけをワールド Z 軸まわりに +90° 回した再試験で、箱・カメラの各軸位置差と箱の各軸寸法差はいずれも 0 cm。再試験も -NoAssetRegistryCache 付き。既存 Actor、元の GLB、照合の基準値を変更しない。

「冬の峠」世代 21、着地 5.95 秒、キャッシュ無効指定なし。実際の Editor でマップ作成後、終了コード 0。界で 83/83 対応、未対応 0、位置・外接箱寸法の最大軸差 0.00048828125 cm。細部の追加前の世代に限る。回転・見え・材質・レンズ・動き・多数散布の性能は判定していない。
