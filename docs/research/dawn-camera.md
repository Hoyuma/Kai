# KAI-SM02-A　同じ点をどこに写して、どこにピントを置くか

2026-12-29。[ADR 0054](../adr/0054-shot-plan.md)・[契約](../contracts/cine-lens.md)。雪稜の標準カメラの水平画角差を受け、世界を描く前に縦横比と構図を検査できるようにした。[映画用の画面](../design/README.md) と MCP は同じ試算を使う。

## 追試

`cargo xtask cargo test -p kai-testkit --test it shot_plan`。テスト用の世界で、センサー高 24 mm、焦点距離 24 mm、2000 × 1000、F3、合焦 1 m、24 fps、180°。0 秒のカメラは (0,0,2) m、−Z 向き。目標 (1,0.5,0) m は左上から (1500,250) px、水平画角 90°。試算値は軸深度 2 m、ぼけ径 4 px、直径 1 px 以内が 8/9〜8/7 m。斜距離を使うとこの点にピントが合わない。2 秒で 1 m から 3 m に送る中間は 1.5 m。距離の直線補間は手前で急にぼけるため、逆数に滑らかな出入りを付けた。試算したシャッターは 1/48 秒。露出と時間方向のぼけは連動しない。

「手前の道具から峰にピントを送る」とき、AI は world_inspect の include_keyframes を指定し、固定版・動きと複数のカメラを読む。world_plan_shot で道具の目標点と峰を別々に調べる。画枠・位置と suggested_focus_m を比較し、world_capture で隠れやすい箇所を確認。必要なら world_edit の move_camera で回り込み、保存後の世代で再試算する。次の項目に project、world_id、camera_id、base_generation を足す。ピント送り中の各時刻で返った lens をその時刻の world_render に使う。同じ条件で再試算するときは plan を使う。作品とカメラを途中で混ぜない。

```json
{"width":2000,"height":1000,"fps":24,"shutter_deg":180,"target_m":[1,0.5,0],"time":1,"lens":{"f_stop":3,"focus_distance_m":1},"rack":{"start":0,"end":2,"to_m":3}}
```

[Blender の Sensor Fit と Aperture](https://docs.blender.org/manual/en/latest/render/cameras.html) と [PBRT 第4版の透視投影と有限開口](https://pbr-book.org/4ed/Cameras_and_Film/Projective_Camera_Models) を参照。縦基準、正方画素とし、画角一定で開口から合焦平面へ向かう直線の幾何から、開口直径 m × 焦点距離 px × 逆深度差の絶対値をぼけ径 px と見積もった。コードの流用なし。回折、収差、多角形の羽根、フォーカスブリージング、遮蔽は計算外。次は異なる縦横比で端の既知の標点と、前後の点光源の光斑を Cycles・MRQ の実画像から測り、試算との差を調べる。

## 画面と再利用

`cargo xtask cargo test -p kai-app -- --ignored golden_world`。初回は折り畳み見出しを通常のボタンとして検索したため画面試験が失敗。見出しの表示名で開くように直し、試作車の世界で実行した。[2.5 秒の試算画面](../design/screens/shot-plan.png) では 26 mm、センサー高 24 mm、1920 × 1080、目標は原点。表示値は水平 78.74°、垂直 49.55°、軸深度 7.784 m。中央の操作用ビューは撮影サイズと縦横比が違うので座標を重ねない。

独立レビューで、未指定時刻とピント送りを null で返すと、同じ引数を再利用するとき入力スキーマと矛盾すると判明。省略して返すよう改めた。`cargo xtask cargo test -p kai-cli --test it mcp::` で MCP サーバーの plan に project を補った実 CLI の再試算が全項目一致。時刻のない停止原姿勢ではピント送りの試算を無効にし説明を表示する。特定 AI クライアントの自然言語理解や自動演出の成功率は計測していない。
