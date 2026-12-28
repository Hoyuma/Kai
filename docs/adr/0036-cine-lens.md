# ADR 0036　Cycles の撮影ごとにレンズを指定する

採用。[ADR 0004](0004-blender-process.md)・[ADR 0013](0013-world-rendering.md) に追加。[契約](../contracts/cine-lens.md)。

## 判断

画角だけではセンサー高と焦点距離の比しか分からず、同じ画角で口径が異なるレンズを区別できない。固定した世界のカメラから両方を取り、Blender の縦基準のカメラに渡す。絞り値・合焦距離・羽根の数は 1 枚ごとの撮影条件としてジョブに残す。ユーザーの作品や未確定の編集に書き戻さない。既存の `world_render` の時刻指定、世界の版の固定、再実行、キャンセルを共有する。

- [Blender Camera](https://docs.blender.org/api/current/bpy.types.Camera.html?highlight=camera) のセンサー・レンズと [CameraDOFSettings](https://docs.blender.org/api/main/bpy.types.CameraDOFSettings.html) の絞り・ピントの部分を参照。既設の定義済み Python ワーカー経由で API を利用する。エンジンやサンプルコードの再配布なし。
- 後処理でのぼかしは、手前に隠れていた背景を再現できないため完成用には採らなかった。画角を保ち、高価な描画は要求されたコマだけ行う。比較用の線形 HDR と界側の別描画を省き、メモリーと時間を抑える。品質の自動引き下げはしない。
- 連番を頼む側は、先に世界の世代とカメラ ID を読み、同じ世代・同じカメラに `time = 開始秒 + コマ番号 / fps`、コマ別の request_id を付ける。中断後は同じ ID で照会し、欠けたコマだけ再開する。新規依頼が conflict なら版を混ぜず止める。完成済みの絵を消した場合は保存先と SHA-256 を確認してから新しい ID で頼み直す。
- レンズは理想化した開口。シャッター、ISO、色温度、モーションブラー、霞の体積散乱、GPU の常駐量の厳密な予測、連番の自動組み上げは対象外。リアルタイムのビューと `world_movie` のカメラはピンホールのまま。
