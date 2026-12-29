# 契約 §1〜4 の補足　表面のディテール

[ADR 0034](../adr/0034-detail.md)。INV-001・004・009 の範囲で扱う。

- 造形と MCP は Kai::mesh_detail に同じ固定版と規則を渡す。元版を再読込して、追加した形状だけを新しいモデルの表示用 GLB にする。元の形、材質、決定版、世界は変えない。造形でその版が現在版なら最初の対応ノードの子、そうでなければ原点に置く。親の剛体変換に追従する。変形・版変更後の再投影、世界での採用や外部送信は自動で行わない。
- 一度の Undo で追加を取り消せる。再送と世代の照合は既存の編集と共通。変更は新規追加で、前の生成物の置き換えは人が決める。revision_inspect の revision.provenance.params に generator、元の revision_id、正規化した既定値込みの rule、count を記録。prompt は依頼文。MCP の応答にも detail として params を返す。
- mesh_detail は project・name・revision_id・rule が必須。prompt、base_generation、request_id は省略可。rule の kind は scale / tile / stone / grass、spacing_m はモデル空間での幅 0.002〜100 m。三角形への投影なので表面上の距離は一定とは限らない。方向 direction は接線に射影する。normal を指定すると補間法線との内積が min_dot 以上の根元だけを採る。part は部品名または物体名、material は材質名に完全一致。bounds_m は [最小 xyz, 最大 xyz] の根元の範囲 (絶対値 100 万 m 以内)。投影した形の先端が範囲を越えることはある。color は線形 RGB、variation は 0〜1、seed は符号なし 32 ビット。
- quality は proxy / preview / film。同じ規則で根元と方向は共通。細部の形と表面テクスチャだけを変える。film は詳細化の段階を指し、パストレーシングを意味しない。上限は元の三角形 100 万、格子候補 200 万、追加 2 万個、色の組 128。無効な規則、過大な要求、該当箇所なしは編集せず理由を返す。自動で密度を下げない。
