# スマホで見る・届ける

確認日は 2026-12-28。決めたことは [ADR 0009](../adr/0009-phone-review.md)・[0010](../adr/0010-phone-relay.md)・[0017](../adr/0017-phone-shelf.md)・[0021](../adr/0021-phone-window.md)。計測は PC のブラウザーで、**iPhone の実機の速さは測っていない。**

## 実験 1: 印が物に隠れているかの判定

コメントの印ごとに、視点から三角形を総当たりで調べると、10 万三角形で 1 回 2.26 ms。三角形を箱にまとめて飛ばすと 0.023 ms (約 100 分の 1)。総当たりと、120 本の線ですべて同じ答えになった。判定は 1 フレームに 1 つずつに分けた。

## 実験 2: 世界を、どの形で届けるか

| 方法 | 評価 |
|---|---|
| 形を送ってスマホで描く | 雪山の道路は、形とテクスチャだけで 148 MB |
| 横長の全周画像 1 枚 | 上下で画素が無駄になり、6 面から作り直す手間が要る |
| **6 面の JPEG (採用)** | 3 か所 (1 面 1536 px) で 10.9 MB。描いて手元の預かり先へ送り終えるまで 3.0 秒 (debug ビルド) |

面の境目で陰がずれないよう、少し広く描いて縁を落とす。WebGL2 で貼るだけなので、WebGPU の無い端末でも動く。

モデルのレビュー (三角形と画像を 1 つの HTML に入れる) は、紅凪 9.9 MB、緋颯 (約 20 万三角形) 14.8 MB。上限は 15 MB。

## 資料: 預かり先の上限

Cloudflare の公式の資料 (2026-12-28 に本文を読んだ)。値は変わるので、使う前に読み直す。

| 項目 | 無料枠 |
|---|---|
| Workers | 1 日 10 万回、1 回の CPU 時間 10 ms ([上限](https://developers.cloudflare.com/workers/platform/limits/)) |
| Durable Objects (SQLite) | 1 日 10 万回、読み 500 万行・書き 10 万行、保存 5 GB ([料金](https://developers.cloudflare.com/durable-objects/platform/pricing/)) |
| Durable Objects の 1 行 | 8 MB まで。1 つのオブジェクトの上限は、同じ資料の中で 10 GB と 1 GB の 2 つの書き方があり、決められなかった ([上限](https://developers.cloudflare.com/durable-objects/platform/limits/)) |
| R2 | 月 10 GB、書き 100 万回・読み 1,000 万回、送り出しは無料 ([料金](https://developers.cloudflare.com/r2/pricing/)) |
| KV | 1 日の書き込み 1,000 回。ほかの場所に届くまで 60 秒以上かかることがある ([上限](https://developers.cloudflare.com/kv/platform/limits/)・[しくみ](https://developers.cloudflare.com/kv/concepts/how-kv-works/)) |

判断: KV は、送った直後に別の場所から読めないことがあり、書き込みも少ないので使わない。一覧と返事は Durable Object、大きな中身は分けて R2。

## 分かったこと

- **1 台の PC だけで考えると壊れる。** 依頼は、同じ預かり先を使う別の PC や保存先が先に取ると、描けずに失敗になった。受け取る前に、その世界を出した記録が手元にあるかを確かめ、受け取りの設定も PC ごとに持つ。
- 預かり先が続きを断るとき、送られてくる本文を読み切らずに閉じると、断った理由が PC に届かないことがある。

## 次に確かめること

iPhone の実機で、10〜15 MB を携帯の回線で開く時間、メモリー、傾き、圏外。
