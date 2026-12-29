# 界のレビューの預かり先

スマホへレビューを届け、返事を預かる Cloudflare Worker。考え方は [ADR 0010](../docs/adr/0010-phone-relay.md)、約束は [契約 §9](../docs/contracts/CONTRACTS.md)。

| ファイル | 役割 |
|---|---|
| `worker.mjs` | 受け渡しの全部。Worker 1 つと、SQLite の Durable Object 1 種類 (`Relay`) |
| `page.mjs` | 端末の登録・棚の骨組み・終了の画面 |
| `app.mjs`・`sw.mjs` | 窓・棚・依頼・設定の画面と、圏外用の部品 ([ADR 0017](../docs/adr/0017-phone-shelf.md)・[0021](../docs/adr/0021-phone-window.md)、契約 §13・§16・§19) |
| `icon.mjs` | ホーム画面のアイコン。登録していない端末にも見せる |
| `wrangler.toml` | 配置の設定。アカウントや実際の宛先は書かない |
| `local.mjs` | 試験用。Cloudflare に触れず、`worker.mjs` を Node で動かす (`cargo xtask cargo test -p kai-testkit relay`) |
| `windows.mjs`・`inbox.mjs` | [本人からの一回の依頼](../docs/contracts/delegated-window.md)と[受信箱](../docs/design/phone-app/README.md) |

## 窓の受信箱の試験

Node で `node --test cloud/windows.test.mjs`。端末の登録・時計・分割本文は合成データ。登録済み端末の Cookie で `/api/windows` を取得し、`POST /api/windows/preview` で内容を確かめる。本人が確定するときだけ `POST /api/windows` に同じ依頼文を渡す。閲覧・取消は `GET`・`DELETE /api/windows/{grant_id}`。PC の経路では発行・閲覧・取消できない。実際の送信と配置は試験に含まない。

新規の SQLite 表 `inbox`・`inbox_parts` は棚・レビューと独立。全端末合計 10 件まで、1 件 15 MiB まで。確認中の再発行を防ぐため同じ依頼文で再度頼むときは先に受信箱で取り消す。失効・取消時は時刻、依頼番号、端末番号、宛先、指紋、状態を監査に残し、名前と本文は消す。[CSP sandbox](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/sandbox) で窓の表示にスクリプトのみ許可し、登録 Cookie を使う通信と保存を防ぐ。旧版へ戻す前に本人が受信箱内の依頼と窓を取り消す。旧 Worker ではこの表の期限処理を実行できない。

## 配置の手順

配置するのは人の了承を得てから。**ログインと許可の画面は、本人が操作する。** 作られるのは、本人の Cloudflare アカウントの Worker `kai-review` と、その Durable Object だけ。KV・有料プランは使わない。棚の中身には、界専用の R2 のバケット `kai-shelf` を使う。バケットが無いと配置に失敗する。別のアカウントで使うときは、費用 (ADR 0017) を伝えて了承を得てから、先に `npx wrangler r2 bucket create kai-shelf` で作る。公開 URL は有効にしない。無料枠の値は ADR 0010 に、確かめた日と一緒に書いてある。

1. `cloud` フォルダで `npx wrangler login`。ブラウザで本人がログインし、許可する。
2. `npx wrangler deploy`。表示された `https://kai-review.….workers.dev` を控える。鍵を入れるまでは、何を開いても「PC の鍵がまだ設定されていません」と答える。
3. PC の界で「スマホ」を開き、宛先に入れて「設定する」。「預かり先に入れる値」をコピーする。
4. `npx wrangler secret put PC_KEY_HASH` に、その値を貼る。これは鍵そのものではなくハッシュ。
5. iPhone の Safari で宛先を開き、使うなら先に「ホーム画面に追加」する。界で「登録コードを出す」を押し、**ホーム画面のアイコンから開いて** 10 分以内に 8 文字を入れる。Safari とホーム画面のアプリは登録を分けて持ち、アプリを消すと登録も消える。
6. 外出先から AI に頼みたければ、界で「AI からの送信を許す」を入れる。

## 更新の手順

棚・窓・依頼を足した版へ替えるときも同じ。表は足すだけ (依頼では `asks` と `pcs`) なので、登録済みの端末・届いているレビュー・PC の鍵はそのまま残る (`shelf` の試験で確かめている)。

1. `npx wrangler whoami` でアカウントが合っているか、`npx wrangler r2 bucket info kai-shelf` でバケットがあるかを確かめる。
2. `npx wrangler deployments list` で、今の版の ID を控える。
3. `npx wrangler deploy --dry-run` の後に `npx wrangler deploy`。**`PC_KEY_HASH` は入れ直さない。** 宛先も変わらない。
4. PC の界で「スマホ」→「一覧を読み直す」。端末とレビューが前のまま並び、「スマホの棚」に R2 や古い預かり先の警告が出なければよい。
5. iPhone のホーム画面のアイコンから開き、登録し直さずに棚が出ることを確かめる。窓を足した版なら、PC の「撮影」で「スマホの窓に出す」を押し、「窓」から中に入れることも確かめる。依頼を足した版では、**前に出した世界はもう一度出すまで頼めない。** 出し直してから「依頼」で 1 枚頼み、PC の「処理」とスマホの両方に絵が出ることを確かめる。
6. おかしければ `npx wrangler rollback <控えた ID>`。足した表は、前の版では使われないだけで害は無い。棚は見えなくなるが、R2 の中身は残る。

## やめるとき

- 1 件だけ: 界の「スマホ」で「取り消す」。
- 棚の 1 つだけ: 界の「スマホ」で「棚から外す」か、スマホで「スマホから外す」。
- 全部: 先に棚のモデルをすべて外してから `npx wrangler delete`。預けたレビューも消える。R2 のバケットは別なので、空になったのを確かめて `npx wrangler r2 bucket delete kai-shelf`。界では「この PC の設定を消す」。先に設定だけを消すと、界からは取り消せなくなり、中身は期限まで残る。
