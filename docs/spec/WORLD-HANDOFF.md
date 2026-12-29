# 世界構築と Unreal 連携への引き継ぎ

## KAI-SM02 の再開

[制作と測定の記録](../research/dawn.md)と非公開台帳を先に照合する。旧研究 KAI-R12、KAI-SM01 世代 7、朝焼けの固定版は別に保護。作品棚から project_list、world_list、world_inspect(include_keyframes=true) で取り違えを検査する。VFX の連続検証は合成試験に限定し、通常の動的 sequence を受け付けない。

本人が依頼した版と視点だけを [ADR 0056](../adr/0056-delegated-window.md) の端末別受信箱に一度届けられる。端末で本人が依頼を確定する。一般許可だけで送らず、PC 画面や端末の操作を代行しない。旧版に代替経路はない。動画は PC 保管。

## 第2セッション終了後の再開手順

[作品棚の登録結果と検証範囲](../research/summit-exchange.md#pc-作品棚への引き継ぎ)を読む。Unreal では [ADR 0053](../adr/0053-unreal-sample.md) により時刻指定の 1 コマまで交換できる。連続する動的 VFX は引き続き拒否する。

次期の高度化は VFX 担当の区切りと利用者からの次期依頼を確認してから始める。インストール版の MCP で `project_list` → `world_list` → `world_inspect`（`include_keyframes=true`）の順に確認する。KAI-SM01 の世代 7 を非公開台帳の世界 ID・head・モデル固定版と照合し、別の作業用コピーで研究する。KAI-R12 は比較用に保護する。

---

以下は PR #31 時点の記録。当時の未対応範囲と区別する。

2026-12-29　[PR #31](https://github.com/Hoyuma/Kai/pull/31) の統合対象。#30 の実験は [雪山の引き継ぎ](../research/summit-handoff.md)、実装後の計測と失敗は [KAI-CE01〜04](../research/README.md#接触物理vfx) を参照する。

## 開始時に確認すること

1. 最新の main、作業ツリー、進行中の PR、[共有 PC の順番](../adr/0019-shared-pc-turns.md) と [開発ルール](../../AGENTS.md) を確認する。手元のインストール、原作品と復旧用保管先は作業先にしない。
2. [世界条件](../contracts/world-conditions.md)、[接触](../contracts/motion.md)、[保存 §3 と動画 §20](../contracts/CONTRACTS.md)、[Unreal](../contracts/unreal.md)、ADR 0049〜0052 を読む。世界 ID、世代、配置 ID と固定版、右手系 +Y 上、m、秒を共有する。UI と MCP の入口は同じ Service を使う。
3. `cargo xtask fast` の後、[二方向の再現手順](../research/contact-lab.md) を使い別の合成作品を作る。まず `--mode measure`、次に同時刻の正面・横と夕方の別カット。山岳は [KAI-CE04](../research/contact-alpine.md) の自作形状を使う。テストの基準作品は複製して使う。

## 利用できる範囲

- world_inspect で世代と固定版を読み、include_keyframes で動きも取得する。world_contact では元の面への法線距離と変形後の三角形への鉛直差を区別する。再生時刻 0 と原形は異なる。
- world_edit で set_weather、set_usage、bake_contact、simulate_body を使う。接触・落下は世代指定の単独操作。世界風は植生、降雪、飛散に反映する。並進はベイク時の世界条件で固定する。clear_impacts は位置キーを残す。元の動きまで戻す場合は world_undo、やり直しは world_redo。
- 形式 4 の利用後は Undo しても旧版では開けない。復旧時は描画・再送の扱いを [ADR 0052](../adr/0052-recovered-movie.md) と照合する。窓のローカル記録は版 2。版 1 の窓から新たに撮るには人が出し直す必要がある。未観測範囲・照明の焼き込みは自己申告。遠景の峰に当たり判定はなく、逆方向の山は作っていない。

## 次の研究

1. 動的な VFX・変形地形は現在 Unreal へ交換すると unsupported。静的 GLB は原形であり、効果を渡したことにはならない。次のセッションで、同じ版と時刻・単位・座標変換・粒の寿命と固定シード・地形差分・欠落時の拒否をどう記録し照合するかを先に契約と新 ADR にする。現行の拒否を外すだけの変更は避ける。
2. 雪の凹みは指定深さの近似で、実荷重や圧密から計算していない。瞬時の変形を押し込む時間、離脱時の速度差、粒の光散乱と再堆積を個別に比較する。時間方向の単純平均では二重像が出た。
3. 並進の検証範囲は姿勢固定の単体、平地・一定斜面。任意地形、多点荷重、物体間衝突、関節・骨格、布・翼膜、流体や車輪は研究課題。温度は記録のみ。
4. PC への配備、スマホ実機、長尺、強制中断と復旧、他機種や他 GPU、本番配信は今回の合格範囲に含めない。実施した試験と未検証事項は [STATUS](../STATUS.md) で分けて確認する。
