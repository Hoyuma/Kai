# 契約 §10 の補足　Unreal との受け渡し 1

[ADR 0035](../adr/0035-unreal-exchange.md)。既存の保存形式と GLB 単体の書き出しは変えない。

- `world_unreal_export` は project・world_id・base_generation と任意の time (0〜86400 秒、省略時は保存された静止姿勢) を取る。世界の世代が違えば conflict。復旧版や形状が欠けた状態で続行しない。表示する配置・散布の版と資産の組を確認し、表示用 GLB はキャッシュを信用せず照合する。形の無い世界は断る。
- `exports/unreal-<transfer_id>/` に scene.glb と manifest.json を新規作成する。transfer_id は毎回新しい nonce を含む manifest.json の SHA-256。ファイル名を入力から選ばせない。最後に manifest.json を置き、無ければ未完了。GLB は最大 512 MiB、台帳は最大 32 MiB。
- GLB は m、右手系、Y 上、カメラは −Z 向き。階層は指定姿勢に展開し、同じモデルを共有する。台帳は作品 ID、世界 ID・世代・head、GLB の SHA-256、GLB のノード番号と配置 ID または散布 ID・順序、元の親子関係、資産 ID と固定版、キーと補間、光、環境、カメラ設定、制限を記録する。非表示の配置と散布は送らない。UE 側での照合目標は cm、左手系、Z 上、界の (x,y,z) から (−100z,100x,100y)。Interchange がこの向きを採るかは測定対象。位置と外接箱寸法の誤差を区別する。
- UE は固定 Python から静止姿勢を新しいレベルに取り込む。台帳の入力はローカルパスに限定し、Windows の UNC・デバイスパスはファイルを調べる前に拒否する。UE への自動送信・外部プロセスの起動・任意のスクリプト実行・設定変更を界に加えない。
- UE ではラベルが一意で、対象に対応する CameraComponent または実体のある StaticMeshComponent を確認できたものを測る。対象は最大 60,000 件。各行の識別子・報告量を制限し、明示的な保存の前に結果を検査する。
- `world_unreal_inspect` は project・world_id・transfer_id から同じフォルダーの result.json (最大 16 MiB) を照合する。古い世界との混同、別の書き出し、ファイルの改変、重複する測定を拒否。UE 側の数値と界の目標のずれ、未照合数を返す。モデルや世界、履歴、採用状態を変更しない。
