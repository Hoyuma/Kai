# 画面

- モック (構成の正本): [mock-desktop.html](mock-desktop.html) — ホーム・造形・世界・撮影・設定 ([ADR 0020](../adr/0020-desktop-ux.md))
- 選択と履歴は [造形の右クリック](screens/model-context.png)・[世界の右クリック](screens/world-context.png)・[操作履歴](screens/edit-history.png)・[固定した版の計測](screens/world-measure.png)・[操作の比較](selection-history.md) を参照 ([ADR 0031](../adr/0031-selection-history.md))。
- 入口: [ホーム](screens/home.png)・[操作を探す](screens/palette.png)・[見本の造形](screens/main-sample.png)・[一番小さい窓](screens/small.png)・[失敗した処理](screens/jobs.png)・設定の [描画と GPU](screens/settings-gpu.png) と [ショートカット](screens/settings-keys.png) と [エンジン](screens/settings-engines.png)
- 実装の画面: [試作車](screens/main.png)・[2 つの版の比較](screens/compare.png)・[部品を作る窓](screens/part-dialog.png)・[スマホの窓](screens/phone-window.png)・[決定版と棚](screens/phone-shelf-window.png)・[スマホからの依頼](screens/phone-asks-window.png)・スマホの[棚](screens/phone-shelf.jpg)・[窓](screens/phone-world.jpg) (402 × 874)・[軽量の窓](screens/phone-world-light.jpg) (874 × 402。[見本の絵と撮影手順](phone-app/README.md))・[頼む](screens/phone-ask-form.jpg)・[依頼](screens/phone-asks.jpg) (中身は同梱の見本)・スマホの [3D](screens/phone-3d.jpg) と [レンダリング](screens/phone-turn.jpg) (402 × 780 で撮影)
- 置き場と接続: [前の置き場からの引き継ぎ](screens/takeover.png)・[AI の設定](screens/ai-connect.png)
- [表面の生成](screens/surface.png) は造形で対象を選択して右の欄を開く。撮影で [映画用](screens/cine-lens.png) に切り替えると静止画のレンズ設定が開く。動画の設定は独立。
- [構図とピントの試算](screens/shot-plan.png) は「撮影」→「映画用」で開く。目標点の XYZ を m で指定し、必要なら動画の範囲と送り先を選び、時刻を選択して「このコマを試算」。目標点または送りの合焦距離を選ぶと静止画欄が更新される。シャッター角は試算用。動画への反映は未対応。
- [GLB の動き](screens/clip.png)　モデルを取り込み、世界で適用先の部位を選ぶ。動きのライブラリ → GLB の動き → 転用元を選択 → 回転を読み込む。列と軸、秒数、キー数を確認して「回転を移す」。
- [動きのライブラリ](screens/motion-library.png)　世界で部位を選択 → 動き → ライブラリ → 角度・回数 → 動きを追加。[キーの目盛り](screens/motion-strip.png) はクリック・ドラッグ、前後ボタンで移動。停止時は選択したキーだけを取り除ける。[接地の検査](screens/contact.png) は高さと範囲を選んで押す。撮影では「Unreal Engine と交換」から同じ動画範囲を渡す。
- [物理と VFX](screens/contact-effects.png)　「操作」メニュー、Ctrl+K、またはモデルを選んで「動き」から開く。平地か一定斜面で「地形に合わせる」→「この面で検査」。600 コマ以内なら最小のすき間や最大の滑りの時刻へ移動できる。拘束のみ、雪、粉雪、砂、土から選び、接触をベイクする。跡と粒だけを外すと位置キーは残る。キーごと取り消す場合は「元に戻す」。地形の「外側にも細かな凹凸」は平地と斜面で切り替える。
- [落下と滑走](screens/rigid-translation.png)　親子関係や動きのないモデルを平地か斜面の上に置く。「物理と VFX」から時間・初速・質量・抵抗・摩擦・反発を選び、初回の飛散を加える場合は雪、粉雪、砂、土を指定する。ベイク後は初回衝突の時刻と法線力積を確認できる。回転は固定。結果のキーは後から編集でき、元の条件はベイク時の記録に残る。
- [世界条件](screens/world-weather.png)　「空と太陽」→「風・重力・降雪」からも開ける。雪と横風の例か、風・重力・気温・降雪粒数・乱数シードを入力し、世界条件を適用して再生する。「配置の用途」で接触、遠景、植生を区別し、未観測の部分や色への光の焼き込みを記録する。[世界条件の契約](../contracts/world-conditions.md)と[接触の制約](../contracts/motion.md)を参照。
- 世界と撮影: [世界](screens/world.png)・[空と太陽](screens/world-sky.png)・[撮影](screens/cinema.png)・[動画を書き出した後](screens/movie.png)、モックは [mock-world.html](mock-world.html)
- 画面は E2E テストが試作車 (`fixtures/screens/car.json`) を作って撮る。画面を変えたら撮り直す:

```powershell
$env:KAI_UI_SHOTS="$PWD\docs\design\screens"; cargo xtask cargo test -p kai-app -- --ignored compares phone golden_world takes_works home_shows first_time smallest context_menu generates_and_undoes_surface applies_a_clip bakes_a_contact bakes_rigid
```

## 方針

- 3D ビューで右クリックすると、その場で使える操作が出る。下欄で「履歴」「計測」に切り替えると、造形・世界・撮影それぞれの対象を確認できる。
- 3D ビューが主役。左は「何があるか」、右は「選んだものの中身」、下は「いま動いている処理」で、普段は 1 行。
- 上の 1 段目は「どこにいるか」(ホーム・メニュー・探す・設定)、2 段目は「何をしているか」(モード・元に戻す・送る)。
- 操作は `commands.rs` の一覧に足す。メニュー・パレット・ショートカットの表には、そこから出る。使えないときは隠さず、理由を出す。
- 暗いグレーの上で、色は意味にだけ使う: 水色 = 選択・進行中、緑 = 合格・完了、黄 = 未検証・注意、赤 = 失敗。
- 生成したエンジンと表示しているエンジンを、ビューの左下にいつも出す。
- 選択中のモデルは枠で示し、材質の色を変えない。材質の判断を誤らせないため。
- 文字は OS の日本語フォント (Yu Gothic UI) を読み込む。アプリには同梱しない。

## 世界と撮影

- 2 段目で「造形」「世界」「撮影」を切り替える。左・右・下の役割は造形と同じ。
- 右には、選んだものの設定だけを出す。全部を並べた設定画面は作らない。
- スライダーを動かしている間は保存せず、離したときに 1 回の編集として保存する。「元に戻す」も世界ごとに 1 回分ずつ戻る。
- 空と散布は動かしながら見え方が変わる。地形と道路は作り直しに 1〜2 秒かかるので、離してから変わる。
- 動きの付いた物とカメラは、通常の停止中の 0 秒では元の姿勢、それより後ではその時刻のキーを直す。[接触検査で選んだ 0 秒](screens/contact-zero.png) は先頭のキーを表示・編集・撮影し、「原形へ」で元の姿勢に戻る。画面に見えている姿勢が、いつも直す対象になる。
- カメラの動きのひな型は、いまの時刻から普通のキーとして入る。動画にするのは、下の「動き」で決めた範囲。
- カメラから見ている間に視点を動かすと、カメラは動かさず、そこから観察用の視点に移る。
- 照明に使っていない HDRI、影を落とさないライト、未実装の撮影機能は、その場に書く。

## スマホ (iPhone 18 Pro、縦持ち)

- 主役は 3D とレンダリング。操作は親指が届く下側にまとめ、押す所は 44 pt 以上にする。
- 正本は `crates/kai-core/assets/review.html`。モックは別に作らない (この 1 ファイルがそのまま動く画面のため)。
- 窓・棚・依頼・設定の正本は `cloud/app.mjs`、世界を見回す画面は `crates/kai-core/assets/window.html`。考え方の見本は [phone-app](phone-app/index.html)。
- 窓は絵が主役。文字は上下の端だけに置き、軽く触ると消える。
- 横向きでは、下の 3 つの切り替えを左端に移す。詳細は、左に絵、右に操作を並べる。
- 空・圏外・失敗・登録切れの画面には、理由と、次にすることを必ず書く。未実装のものは、押せる見本を置かずに「未実装」と出す。

## モックとの差

- 「引き継ぐ」は、既定の置き場を使っていて、前の置き場に作品があるときだけ、ホームと設定の「保存先」に出る ([ADR 0018](../adr/0018-installer-and-workspace.md))。
- 部品の寸法は「この寸法で新しい版を作る」を押して確定する。動かすたびに版が増えるのを避けるため。
