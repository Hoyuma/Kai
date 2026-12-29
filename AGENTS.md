# 界の開発ルール (全エージェント共通)

Claude Code・Codex・その他の自動化に同じ強さで適用する。**AI が作り、機械が守り、人が決める。**

## 始めるとき

1. `git status` と今のブランチを確認する。自分が作っていない変更は消さない・上書きしない。
2. [docs/STATUS.md](docs/STATUS.md) を読む。
3. [docs/README.md](docs/README.md) から、触る範囲の契約と ADR を読む。
4. `cargo xtask fast` が通ることを確認する。

## 重要な場所

| 場所 | 役割 |
|---|---|
| `crates/kai-geom` | 形状・計測・GLB・補間。ファイルも GPU も知らない研究の中核 |
| `crates/kai-core` | Application Service (`service.rs`)、保存 (`store.rs`)、ジョブ、Blender、ツール一覧 (`tools.rs`) |
| `crates/kai-core/worker/kai_worker.py` | Blender の中で動く唯一の Python |
| `crates/kai-core/src/solidcraft.rs` | SolidCraft のスクリプトを組み立てる唯一の場所。使うコマンドは `COMMANDS` だけ |
| `crates/kai-core/assets/review.html` | スマホのレビュー画面。書き出したものは通信しない (預かり先から配るときだけ `review-send.js` を足す)。描画は `kai-render` の WGSL をそのまま使うので、uniform の並びを変えたら両方直す |
| `crates/kai-core/src/relay.rs` | スマホへ何を送ってよいかの判断 |
| `crates/kai-core/src/window.rs`・`assets/window.html` | 世界を全周の画像にした「窓」と、その画面 |
| `crates/kai-net` | 界が通信する唯一の場所 (WinHTTP) と、鍵の保管 |
| `cloud/` | スマホへの預かり先 (Cloudflare Worker)。配置は人の了承を得てから |
| `crates/kai-render` | 独自レンダラー (wgpu・WGSL) |
| `crates/kai-flow` | 気流の計算 (wgpu・WGSL)。形を格子に写すのは `kai-geom/src/flow.rs`、結果の読み方と検査は `kai-core/src/aero.rs` |
| `crates/kai-app` / `crates/kai-cli` | 画面 / CLI と MCP。処理は持たない |
| `crates/kai-testkit` | 偽の Blender と、保存・ジョブ・ツールの結合テスト |
| `crates/xtask` | Architecture Guard と品質ゲート |
| `fixtures/project-v1` | 形式 1 の基準作品。**書き換えない**。形式を変えるなら新しい版を足す |

## 守ること

- 約束を変えるときは、契約と ADR を先に直す。過去の ADR は消さず、新しい番号で覆す。
- 新しい操作は `kai-core` の Service に作り、UI と MCP の両方から同じものを呼ぶ。ツールを変えたら `docs/MCP-TOOLS.md` を生成し直す。
- テストを通すために、assertion を弱める・ignore にする・Guard の例外を足すことをしない。
- 不変条件のテストを足したら、直前に `// Integrity: INV-xxx` を書き、manifest に登録する。ID は再利用しない。
- 確かめていないことを「確認済み」と書かない。測っていない数字を載せない。Blender・GPU・画面・Claude Code・Codex は、それぞれ別に確かめる。
- PC はほかのセッションと分け合う ([ADR 0019](docs/adr/0019-shared-pc-turns.md))。重い検査は `cargo xtask` から流す。順番待ちと時間の上限は xtask が守る。1 つだけ動かすときも `cargo xtask cargo test -p <名前> …` を使い、`cargo test`・`build`・`clippy`・`check` を直接流さない。
- 「順番待ち」と出たら、そのまま待つ。ほかのセッションの処理を止めない・鍵のファイルを消さない・空くのを見張って自分で始める仕組みを作らない。
- GPU は `kai-render` の共有の口から使う。テストごとに開かない。
- 見た目だけの機能を置かない。未実装なら画面と `engine_list` に「未実装」と出す。
- `crates/kai-net` のほかに通信するコード、任意のコードを実行する口、利用者の設定ファイルを書き換える処理を足さない。
- 作品・素材・鍵・Blender 本体を Git に入れない。`git add -f` は使わない。
- 研究・制作で試したことは、失敗や不採用も含め、公開できる報告を [docs/research/](docs/research/README.md) に書いて Git に残す。新しい研究 ID を付けて一覧に登録し、同じ変更で再現手順と採否、次に試すことを残す。追試は同じ ID から辿れるようにする。公開できない原資料は Git の外で保管し、所在と照合方法は非公開台帳に記す。回収できない記録は不明と書く。
- `git reset --hard`・`git clean`・force push・公開済み履歴の書き換えをしない。

## 終えるとき

1. `cargo xtask full`。Blender・描画・画面に触れたら `cargo xtask full e2e` (順番を持ったまま続ける)。依存を変えたら `cargo deny check`。
2. 画面を変えたら `docs/design/` のモックとスクリーンショットを直す。
3. `docs/STATUS.md` に、確かめたこと・確かめていないこと・次の一手・再現コマンドを書く。
4. 意図した差分だけをコミットする。push と公開は、人に頼まれたときだけ。作者のメールは GitHub の noreply アドレスを使う (公開リポジトリのため)。
5. PR では CI の `integrity` を通し、Codex のレビューは再現テストを付けて直し、返信してから解決済みにする。マージは人が決める。
