# 品質ゲートで時間を使う場所

2026-12-29。[ADR 0030](../adr/0030-quality-gates.md)。

## Windows CI の基準

GitHub Actions のジョブの開始・終了時刻とログの一部 (cache、xtask、失敗の前後) を確認した。取得と後処理は rust-cache のステップ全体。Tests は xtask が出した値で、従来はコンパイル・リンク・実行・manifest の照合を含む。

| 実行と先頭の SHA | 一致 | 復元した量 (バイト) | 取得 (秒) | cargo xtask test 全体 (秒) | うち Tests (秒) | 後処理 (秒) |
|---|---|---:|---:|---:|---:|---:|
| [PR 16](https://github.com/Hoyuma/Kai/actions/runs/52269427344/job/161642424385) 4cd5a51 | 部分 | 539313466 | 35 | 166 | 155.626 | 26 |
| [PR 15](https://github.com/Hoyuma/Kai/actions/runs/52268399227/job/161638987012) 17da2d3 | 完全 | 547066844 | 36 | 203 | 191.988 | 0 |
| [PR 25 統合後](https://github.com/Hoyuma/Kai/actions/runs/52323385640/job/161823543611) 69dfbe4 | 完全 | 547079108 | 36 | 277 | 255.629 (失敗) | 0 |

指定の 2 件のうち、短い方は docs/uplift-plan の [PR 16](https://github.com/Hoyuma/Kai/pull/16)。部分一致のときは後処理もかかる。SHA が異なり、取得時間だけでコンパイル量も判断できないため、キャッシュの設定はまだ変えない。

PR 25 統合後は testkit だけで 69.62 秒 (125 件合格、1 件失敗)。動画と静止画の依頼が重なる試験で、手元の Worker の HTTP 応答のヘッダー終端を読めなかった。GPU の試験ではない。[PR の検査](https://github.com/Hoyuma/Kai/actions/runs/52322544515) が通っていても、統合後に見つかった失敗がある。

[PR 15](https://github.com/Hoyuma/Kai/pull/15) は作成から最初のレビュー送信まで 1 分 50 秒、マージまで 13 分 57 秒。[PR 25](https://github.com/Hoyuma/Kai/pull/25) は 2 分 18 秒と 37 分 50 秒、最後のコミットからマージまで 4 分 37 秒。マージから main CI 終了まで 5 分 43 秒。GitHub 上の作成、レビュー送信、コミット、マージと CI 終了の時刻差。待ち時間には並行した開発と検査も含み、レビュー単体の作業時間は分からない。配信・インストールの時刻はここから求められない。

## 同じ実行で内訳を取る

[Cargo test](https://doc.rust-lang.org/cargo/commands/cargo-test.html)、[timings](https://doc.rust-lang.org/cargo/reference/timings.html)、[fetch](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html) の該当部分を参照。CI は Windows の test ジョブで対象ホストの依存を取得し、同じチェックアウトで次の計測を行う。手元では作業フォルダごとのビルド先を使う。

```powershell
git rev-parse HEAD
git status -sb
rustc -Vv
cargo xtask cargo fetch --locked --target host-tuple
$env:KAI_TEST_TIMINGS = '1'
cargo xtask full e2e
```

- 検査の順番を取るまでの時間は開発用の共有ロック。作品側の描画ジョブの順番や GPU の初期化とは別。
- Test build と E2E build は同じ引数・プロファイルで `--no-run --timings`。実行用バイナリのコンパイルとリンクを合わせた段。Cargo の compiler-artifact の fresh から再生成と変更なしの件数を出す。手元では target/cargo-timings の時刻ごとの HTML にクレート別の情報も残る。
- Tests と E2E は既存のコマンド。Cargo の再確認と、文書テストがあればそのビルドも含む。試験プログラムごとの実行時間はログの test result 行で読める。Executed tests と Executed E2E は出力と manifest の照合。
- 計測を有効にすると Cargo の起動が各段 1 回増える。ビルドエラーは失敗として扱い、成功しても自動試験と照合を通るまで合格にしない。依存の最適化を省く CI と、通常の開発用ビルドの所要時間は比較しない。

## 短い検査を同条件で比較

この PC (Windows、i9-9900K、Rust 1.100.1 x86_64-pc-windows-msvc) で e098e3a の xtask とこの変更を含む xtask を別名で残し、同じ作業フォルダの同じソースに対して交互に `fast` を実行。1 組の予熱後、前後を入れ替えながら各 20 回。毎回 9 ルール・110 ファイル・不変条件 22 件・登録 168 件を確認した。共有 PC のためほかの処理は止めていない。単位は ms。

| 中央値 (最小〜最大) | 変更前 | 変更後 |
|---|---:|---:|
| Guard | 25 (24〜25) | 25 (24〜31) |
| manifest | 48 (47〜53) | 24 (23〜26) |
| 各回の 2 段の合計 | 73 (71〜77) | 49 (47〜55) |
| xtask 起動を含む経過時間 | 85.90 (83.09〜90.18) | 62.04 (60.25〜68.70) |

経過時間は PowerShell の Stopwatch でビルド済み xtask を起動して出力を受け取るまで。Cargo の起動・コンパイルを含まない。注記を探したソースを同じ検査内で使い、関数名を調べる式を 1 行ごとに組み立てる処理を取り除いた。結果のキャッシュはない。これだけでは分単位の CI 改善にはならない。

作業フォルダの確認では target の下に Cargo.toml と crates/xtask/Cargo.toml だけの別の作業フォルダを作り、後者のディレクトリから両方の `fast` を実行。変更前は元のフォルダを検査して成功し、変更後は 1 ファイルしかないことと manifest がないことを検出して終了コード 1 を返した。この例を INV-008 の自動試験にも加えた。

## 孫プロセスの確認で待っていた 5 秒

同じ PC の `cargo xtask cargo test -p xtask turn::tests::a_grandchild_stays_in_the_group_after_its_parent_is_gone -- --exact` で、テスト実行 5.10 秒。出力のリダイレクトだけを変えても 5.10 秒。親の cmd が終わっても、生存を確かめるために起動した孫が出力のパイプを保持していた。上限まで出力を待つ必要がないこの試験に限り、既存の出力を収集しないモードを使うと 0.08 秒。どの回も同じ最適化の Windows ビルド、同じ親と孫の起動、孫が残ることと停止後に残らないことの両方を検査。ビルド済みの各 1 回で、Cargo 表示のビルド時間は前後とも 0.14 秒。最初の実行は共有ロック待ち 150.708 秒、最後は 0 秒で、いずれもテスト時間に含めていない。

`cargo xtask cargo test -p xtask` 全体は変更途中の 12 件 6.20 秒から、作業フォルダの回帰試験を加えた 13 件 1.19 秒。いずれも合格。出力を握ったまま時間制限を超える別の試験はそのまま実行した。本番の時間制限、出力の読み取り、プロセスの停止処理は変えていない。xtask の部分だけの測定で、CI 全体の短縮量は次のジョブで確認する。GPU・Blender の初期化、fixture 作成、リンク単独の時間は未分離。

## Windows の失敗を分けて再現

- [ADR 0033](../adr/0033-pin-path.md) の記録差し替えでは、削除共有を許すハンドルが作品外の削除待ち領域を指す現象を再現した。通常の検査で確定できない記録は削除共有を外し、親から改めて照合する。所在を証明できないものは拒否する。以前の個別の失敗に同じ原因があったかは追跡不能。
- PR 25 統合時の HTTP 失敗を調べ、手元の Worker に未認証の POST /api/asks/example/cancel を HTTP/1.0 で送った。ヘッダーに長さ 2 を指定し、本文 {} を 0・1・30 ms 後に送る。各 12 回で修正前は順に 0・1・12 回、Windows の接続中断 (10053) で失敗。未読の本文を読み終えてから応答するようにした後は 0・0・0 回。回帰試験 `early_rejection_survives_the_request_body_arriving_later` は 80 ms 後に送り 403 とヘッダー終端を検査する。本番 Worker には変更なし。過去の CI のリクエストがこの順序だったかは記録がなく不明。
