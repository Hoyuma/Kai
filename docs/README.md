# docs の地図と正本の決まり

| 種類 | 置き場 | 答える問い | 変更のしかた |
|---|---|---|---|
| SPEC | [spec/SPEC.md](spec/SPEC.md) | 何を実現したいか | 人が決める。変えるときは理由を残す |
| ADR | [adr/](adr/) | なぜその設計か | 番号は再利用しない。覆すときは新しい ADR を足し、元に「置き換え」と書く |
| CONTRACTS | [contracts/CONTRACTS.md](contracts/CONTRACTS.md)・[contracts/invariants.md](contracts/invariants.md) | 実装が必ず守る約束 | **実装より先に**直す |
| TESTS | `crates/*/`・[contracts/integrity-manifest.json](contracts/integrity-manifest.json) | 約束を守れているか | 弱めない・飛ばさない |
| STATUS | [STATUS.md](STATUS.md) | いま何が動き、何が未確認か | 作業の終わりに毎回更新する |
| 画面 | [design/README.md](design/README.md) | どう見えるべきか・実際どう見えるか | 画面を変えたら同じ変更で直す |
| 利用できる MCP ツール | [MCP-TOOLS.md](MCP-TOOLS.md) | 引数と結果 | `kai-cli tools --markdown` で生成する。手で直さない |
| 研究 | [research/](research/README.md) | 何を読み、何を試し、なぜ採らなかったか | 読んだ範囲と計測の条件を必ず書く |
| 過去の計画 | [archive/](archive/) | 当時の記録 | 保守しない。現行仕様として読まない |

食い違いを見つけたら、SPEC → CONTRACTS → ADR → 実装の順に優先し、どちらを直したかを ADR か STATUS に残す。
