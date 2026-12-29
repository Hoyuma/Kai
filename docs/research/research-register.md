# KAI-R19　研究の記録版と追試の台帳

2026-12-29。PR [#30](https://github.com/Hoyuma/Kai/pull/30) の文書版 `c446440`（界のコードは main `d8bdbf6`）を基準に、研究一覧から抜けた報告や他の履歴の実験を探した。Windows、PowerShell 7.6.9、Git 2.56.0.windows.1 での文書調査。機器の再計測は行っていない。

**現行 14 件のうち 3 件に一覧からの直接リンクがなかった。別ブランチには独立報告 4 件と既存 4 件の追補がある。** この台帳で旧報告に ID を割り当て、[一覧](README.md) に入口を補った。実験当時の記述を保つため原文は移動せず、重複分は記録版を参照する。

## 基準版で読めるもの

日付は 2026 年の報告中の確認日・実施日。記録版はファイルを更新した最後のコミットで、実験に用いた実行ファイルの版は各報告の記載による。表の § は [契約](../contracts/CONTRACTS.md)、INV は [不変条件と関連試験](../contracts/invariants.md) を指す。

| ID・日付 | 報告と記録版 | 判断・失敗と追試の手掛かり |
|---|---|---|
| KAI-R01　12/28 | [曲面](surfaces.md) `60b48de` | 断面を通す。曲率の跳びは残る。論文の未読範囲に注意。ADR 0011、[寸法と形](../../crates/kai-geom/tests/it/loft.rs) |
| KAI-R02　12/28 | [光・材質・空](light-and-material.md) `193863a` | 空の散乱を近似。多数灯の分類は保留。ADR 0013、§11、[Cycles 対照](../../crates/kai-cli/tests/it/world.rs) |
| KAI-R03　12/28 | [地形と配置](terrain-and-placement.md) `60b48de` | 中心を細かくした格子を採用。遠方へ走る条件が弱い。ADR 0014、INV-014 |
| KAI-R04　12/28、29 追記 | [シーンの構造と交換](scene-structure.md) `8b5e15b` | glTF は同じ形を共有、測光単位の変換は保留。UE の実機確認は R10 に続く。ADR 0012、§10、INV-013 |
| KAI-R05　12/28 | [近くの映り込み](near-reflections.md) `193863a` | 画面外が消える方式を却下。映り込みの写しと輪郭のちらつきを検査。ADR 0022、§17、INV-019、PR #22 |
| KAI-R06　12/28、29 | [拡散光の遮りと跳ね返り](diffuse-occlusion.md) `4a46623` | 採用後の比較で谷が悪化。三案を保留。ADR 0023、§18、INV-020、PR #23・#26 |
| KAI-R07　12/29 | [冬の峠](winter-pass.md) `4a46623` | 塔の見切れと翼の接近を修正。表示落ちあり。灯の影、四方向、連番を分ける。ADR 0026・0027、INV-022・023、PR #26 |
| KAI-R08　12/29 | [品質ゲート](quality-gates.md) `e8211dd` | 待ちと実行を分離。負荷時の全失敗の説明は未完。ADR 0019・0030、[運用状況](../STATUS.md) |
| KAI-R09　12/29 | [比較撮影と接地](cinematic-study.md) `e8211dd` | 未使用頂点の誤接触を再現。水平面が基準。ADR 0045、[契約](../contracts/motion.md)、[親の動きと接地の試験](../../crates/kai-testkit/tests/it/world.rs)、PR #27・#28 |
| KAI-R10　12/29 | [UE との受け渡し](unreal-exchange.md) `d07842e` | 軸と未使用頂点による寸法の誤差を切り分けた。ADR 0035・0039・0044・0048、[交換契約](../contracts/unreal.md)、PR #27〜#29 |
| KAI-R11　12/29 | [素材と滑翔](asset-study.md) `29d70d4` | 雪と空の明るさ、半回転の反転、滑翔で減った振幅を区別。ADR 0046・0047、[回転クリップ](../contracts/clips.md)、PR #29 |
| KAI-R12　12/29 | [一人称の雪山](summit.md) `c446440` | 代表画像と全編で結果が異なる。視差、支点、露出、袖の遅れを別評価。外部実験、PR #30 |
| KAI-R13　12/29 | [雪山の引き継ぎ](summit-handoff.md) `c446440` | 復元と照合、別視点、導入順を記録。参照映像の実寸は不明。PR #30 |
| KAI-R14　12/29 | [原資料台帳](archive-catalog.md) `c446440` | 冬の峠 3 組、旧案、非公開成果の対応。保管が確認できても再生成可能とは限らない。PR #30 |

R09・R10・R11 が基準版の一覧から抜けていた 3 件。R09・R11 は一覧とこの表、R10 はこの表から原文へ進める。R05 と R06 の比較図計 4 点は各報告の付属資料として数えた。

## 別の履歴で公開済みの原文

`origin/docs/research-records` の [a1deef9](https://github.com/Hoyuma/Kai/commit/a1deef9241a277e12b520752853dacee5c1526d8) は同じ `d8bdbf6` から分かれた 2026-12-29 の記録。基準版には含まれない。記録日から実施日や現在のサービス条件を推定しない。

| ID | 原文 | 判断・残る問題 |
|---|---|---|
| KAI-R15 | [空力](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/aerodynamics.md) | 地面に近い格子が粗く、前後配分の判断を保留。ADR 0015、§12、PR #12 |
| KAI-R16 | [動画](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/movie.md) | 円からのずれ、時刻の丸め、符号化の差。長尺は別試験。ADR 0025、§20、INV-022、PR #25 |
| KAI-R17 | [スマホへの届け方](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/phone-delivery.md) | 受け取る PC の取り違え。実回線試験が残る。ADR 0010・0021、§9・16・19、INV-018・021 |
| KAI-R18 | [外部エンジンと AI](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/external-engines.md) | 修正後の伸びと色の丸めを検出。分割数を揃えた比較は未実施。ADR 0004・0005・0008、§6・7 |

同じコミットの追補は、[R01 の車体と曲率](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/surfaces.md)、[R08 の GPU 停止](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/quality-gates.md)、[R09 の三方式の明るさ](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/cinematic-study.md)、[R11 の動きを保ったまま急さを減らす試行](https://github.com/Hoyuma/Kai/blob/a1deef9241a277e12b520752853dacee5c1526d8/docs/research/asset-study.md)。翼と尾で主因が違い、尾の変化が悪化した 48 版も記録されている。追補を読むには、当該オブジェクトのある複製で `git show a1deef9:docs/research/asset-study.md` のように指定する。

## 統合時の照合（2026-12-29、PR #31）

- #30 の c446440 は #31 の祖先。R12〜14 の本文を同じパス、同じ内容で一度だけ引き継ぐ。別の原稿を作らない。
- 研究専用の a1deef9 は別履歴として保つ。当初の仮マージで競合したのは一覧だけ。制作欄の R09・R11 を専用ブランチと同じ順序・見出しにし、R10 はこの表で案内する。専用ブランチの統合時にはその表に R10 が加わる。R15〜18 の ID は上の 4 件に割り当て済み。追補 4 件は元の ID に含め、別の研究として増やさない。
- 司令塔での照合は `git merge-tree --write-tree --name-only HEAD origin/docs/research-records` を使用する。報告本体 4 件と追補 4 件の比較先を上記のコミットに固定し、研究専用ブランチの更新や公開は行わない。

## PR #31 統合後の追試

2026-12-29、main `4baba6e` から [KAI-SM01](summit-exchange.md)。KAI-R10 の動画交換、[雪山の固定版](summit-handoff.md)、KAI-CE02・04 を引き継ぐ。時刻指定交換は ADR 0053、INV-013・025。同じ ID の非公開台帳で原資料・再構築・失敗した描画を分ける。

## 棚卸しの再現と限界

```powershell
git ls-tree -r --name-only c446440 docs/research
git log --all --pretty=format: --name-only -- docs/research | Where-Object { $_ } | Sort-Object -Unique
git log --all --oneline -- docs/research
git diff --stat c446440...a1deef9 -- docs/research
git show --pretty=format: 29d2a3a -- docs/research | git patch-id --stable
git show --pretty=format: 107ad21 -- docs/research | git patch-id --stable
git worktree list --porcelain | Select-String '^worktree ' | ForEach-Object {
    git -C ($_.Line.Substring(9)) ls-files --others --exclude-standard -- docs/
    git -C ($_.Line.Substring(9)) ls-files --others --ignored --exclude-standard -- docs/
}
```

- 調査時に手元で参照できた全履歴で 23 パス。基準版 19 パスは一覧、14 報告、図 4 点。ほかの 4 パスは R15〜18。上の 2 コミットに加え `72e746c / a612eee`、`7915fdb / 8b5e15b`、`3867d61 / 9cfe780` でも研究文書の差分の patch ID がそれぞれ一致したため、重複と扱った。空白等を無視した差分照合であり、ファイル全体のバイト一致は検査していない。
- 調査開始時の 7 作業ツリーの `docs/` で未追跡・無視対象の報告は見つからなかった。ローカル原資料は R14 の照合結果を使用。R12・R13・R14 と一覧は本文、その他の研究報告・テスト・過去の計画は一部を確認した。原本、復旧用コピー、端末の全領域、参照のない Git オブジェクト、未記録の会話は調べていない。過去の全実験を回収できたかは不明。
- 今回新たにコードや素材を転載していない。過去の報告で実験の版、依存や素材のライセンス、実機の条件、実施日、数値の根拠が読み取れない部分は不明。追試時に原文の出典と照合して補い、元の結果を残す。旧指示で直接 Cargo を呼ぶ箇所も今は [ADR 0019](../adr/0019-shared-pc-turns.md) に従う。
