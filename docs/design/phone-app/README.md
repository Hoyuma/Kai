# 窓の画面とテスト

## 本人からの一回の依頼

[操作見本](inbox.html) と [実装の確認画面](../screens/phone-inbox.png)（合成の見本で 402 × 874、Edge）。[ADR 0056](../../adr/0056-delegated-window.md)。設定 → 窓の受信箱で自分の端末番号をコピーし、AI に作品と視点を伝える。返ってきた依頼文を貼り、世代・視点・宛先・指紋を読み、本人が確定する。次に表示される依頼番号を AI に渡す。届いた窓は受信箱を読み直して開く。取り消すときも同じ受信箱を開く。通常の棚や圏外用の一覧には載らない。動画と静止画の依頼は対象外。

テストは下記の `$driver` で `node -e 'require("./docs/design/phone-app/inbox.test.cjs")(require(process.argv[1]))' $driver --shots`。Preview だけを合成応答で許し、確定の手前で表示を調べて戻る。端末実機、実送信、配置の検証は別に行う。

## 共有棚

[操作見本](index.html) の画質は切り替え方の例。実際の窓は [標準・縦](../screens/phone-world.jpg) と [軽量・横](../screens/phone-world-light.jpg) を参照。横向きは左右に 54 CSS px を確保した。背景はこのフォルダの見本の中央を切り出して 6 枚に写した試験用の絵。全周のつながりの検査には使わない。

- 「標準」で見回し、動きが重ければ「軽量」、元の細かさで見るには「原寸」を選ぶ。全周を使わないときは「静止画」。端末での表示だけに効き、PC に頼む画質には影響しない。
- 切り替え中に別の場所を選んでも、最後に選んだ場所から見回せる。依頼は選んだ場所の最初の向きで撮る。
- 今までの窓は出した当時の画面のまま。新しい窓に替えるときは、PC の「撮影」で世界を選び、人が「スマホの窓に出す」を押す。

## 再現

Edge、Node.js、開発用の Playwright がある PC でリポジトリのルートから実行する。インストール済みの Node 版 Playwright を使う場合は次のコマンド。

```powershell
node docs/design/phone-app/window.test.cjs
```

この PC では Python 版 Playwright 同梱の Node ドライバーを使った。

```powershell
$driver = python -c "import pathlib, playwright; print(pathlib.Path(playwright.__file__).parent/'driver'/'package')"
node -e 'require("./docs/design/phone-app/window.test.cjs")(require(process.argv[1]))' $driver
```

末尾に `--shots` を付けると上記の 2 枚を撮り直す。テストは手元の HTML に見本の絵を入れて返す。テスト用の URL は Playwright 内で処理し、ほかのリクエストは拒否する。利用者の登録・作品・預かり先は使わない。確認条件と限界は [ADR 0032](../../adr/0032-window-display.md) を参照。
