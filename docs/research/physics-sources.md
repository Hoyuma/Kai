# KAI-CE03　物理と VFX で外部エンジンを使う範囲

2026-12-29。界 `d8bdbf6` と [PR #30](https://github.com/Hoyuma/Kai/pull/30) の引き継ぎ `c446440` を基準にした文献調査。新しい外部製品や依存は導入していない。以下の外部方式は未試験で、性能・メモリ・機種間の一致は未計測。界で行った実験は [接触と現象](contact-effects.md) と [二方向の比較](contact-lab.md) を参照。

## 支点を動かす前に何を記録するか

[雪山](summit.md) では、同じ画角では先端に見えた影が、視点をずらすと離れた。接触を画面座標で決めると、カメラの違いを物理の違いと取り違える。まず世界座標の同じ点を追跡し、拘束前の位置と速度、拘束後の位置、接触面の法線、発生時刻を区別する。拘束で消えた移動量だけから衝撃力や圧縮された雪の質量は決められない。

仮説は、**同じ接触入力を与えれば、二つのカメラで跡の位置と粒子の発生時刻を共有でき、描画で起きたずれを分けられる**こと。自前の計測を基準に、外部の物理解法を比較する試験と、固定した同じ動きの描画を比較する試験を分ける。下表はそのための候補で、製品の対応機能を表すものではない。

## 一次資料から選んだ比較先

| 方式と読んだ範囲 | 比較する物理量と利用方法 | 採否と弱点 |
|---|---|---|
| Rapier　[衝突判定](https://rapier.rs/docs/user_guides/rust/advanced_collision_detection/) と [再現性](https://www.rapier.rs/docs/user_guides/templates/determinism/) の一部 | 接触の開始・終了と、拘束を解いた後の接触力のイベントを分ける。落下する棒では初回衝突時刻、反発後の高さ、接線変位、静止中の再発火を照合。イベントの有効化と力の閾値を記録する。 | 複数剛体の比較候補。単一の静止面を測るだけなら依存追加を保留。同じ入力・実行版・コンパイラを固定。別機種の一致には初期値を含む追加条件がある。 |
| Unreal Engine 5.9　[Niagara のイベント](https://dev.epicgames.com/documentation/en-us/unreal-engine/events-and-event-handlers-in-niagara-effects-for-unreal-engine) の一部 | 持続する粒子 ID、発生側、受信側を分ける。衝突モジュールの後で発生させ、粒子数と発生位置を比較。 | イベントを受ける粒子の試験候補。資料のイベント方式は CPU 専用。GPU で同じ仕組みが使えるとは仮定しない。 |
| Unreal Engine 5.9　[Chaos Destruction](https://dev.epicgames.com/documentation/unreal-engine/destruction-overview) の一部 | 破砕とクラスタ化をした Geometry Collection を衝突で分離し、再生用キャッシュと Niagara を併用する。分離時刻と粒子の開始を追う。 | 岩や硬い雪庇の崩落で検討。破片の結合と圧雪の塑性変形は別の現象。破砕の前処理、初回計算、キャッシュ容量、再生の時間を分けて測る。 |
| Blender　[Geometry Nodes の Simulation Zone](https://docs.blender.org/manual/en/5.2/modeling/geometry_nodes/simulation/simulation_zone.html)（5.2）・[布の衝突](https://docs.blender.org/manual/en/5.3/physics/cloth/settings/collisions.html)（5.3）の検索抜粋 | 前の状態を次の時刻に渡し、時間差を使う。足跡の再踏圧を連続再生とベイク後で比較。翼膜では布の自己衝突と他のメッシュとの距離を別々に変える。 | 履歴と薄膜の外部対照。衝突距離を増やすと浮きが出るため、貫通と同時に測る。ノードやベイクの版をまたぐ再利用、界への往復は未確認。 |
| Blender Cycles　[サンプリング](https://docs.blender.org/manual/en/5.0/render/cycles/render_settings/sampling.html)（5.0）の検索抜粋 | ピクセルごとの光路数と適応サンプリングの閾値を固定し、同じ視点・太陽・材質の接触影を比べる。 | 既存の静止画経路を対照に使う。ノイズ除去、絞り、色変換が違う場合は別条件。サンプルを増やしても、材質や照明の差は解消しない。 |
| Macklin・Müller・Chentanez (2016) [XPBD](https://matthias-research.github.io/pages/publications/XPBD.pdf) の一部（冒頭） | 時間刻みと反復回数で見かけの硬さが変わる問題を扱う。片端を固定した膜の伸びと、荷重を外した後の振動を調べる。 | しなる翼・枝の候補。完全固定の支点だけでは柔らかさを検証できない。曲げ・伸び・風荷重の同時調整を避ける。 |
| Stomakhin ほか (2013) [A Material Point Method for Snow Simulation](https://www.disneyanimation.com/publications/a-material-point-method-for-snow-simulation/) の要旨だけ | 粒子と格子を併用する弾塑性の雪。押す・抜く・同じ跡を押す場合の断面、縁への移動と圧密を比較する。 | 高精度の研究候補。材料定数、境界、格子幅、計算予算が未確定のため本体への導入を保留。簡易な凹みから質量保存を主張しない。 |

## 小さな試験から外部対照まで

1. [斜面と棒](contact-lab.md) の入力を使う。水平面を対照にして、単位 m、秒、Y 上、対象の版と親子関係を固定する。正面・横で同時刻に同じ点を再投影する。[接触の契約](../contracts/motion.md) では最下点と最大変位の点が異なる場合がある。尖った先端で確認後に面接触へ進む。圧痕を加えたときは、元の平面に対する負の距離と、くぼんだ面を貫く量を別に測る。
2. 同じ軌道を渡す試験では接触情報を固定し、最初に粒子を止めて支点と影だけを調べる。次に重力、風、乱数 seed、発生数、寿命を揃え、発生直後の位置・速度と再接触を調べる。外部へ渡す前後で軸・縮尺・時刻を照合する。[UE 交換実験](unreal-exchange.md) の範囲外にあるイベントや変形の交換は未実装。
3. 自由落下の試験では初期姿勢、速度、質量、衝突形状、摩擦、反発、重力、計算刻みを揃え、描画 fps だけ変える。比較先が異なる乱数生成器なら同じ seed でも結果は揃わない。発生状態そのものを共通にできなければ位置や速度の分布で比べる。
4. 影と雪の材質はピンホールで固定し、照明、法線、粗さを一つずつ替える。カメラだけを動かしたときの跡のずれと、静止時のちらつきを別記する。最後にシャッター区間を替え、遮蔽物を越えた残像を確認する。最悪時刻と部位を残し、全編平均だけで採用しない。
5. RTX 2070 SUPER 8 GB・RAM 32 GB で評価する際は計算、ベイク、読み戻し、描画、符号化の各時間とメモリの観測範囲を記録。キャッシュの有無と中断後の挙動を区別する。試験では [共有順番](../adr/0019-shared-pc-turns.md) と [外部処理の制約](../adr/0004-blender-process.md) を守る。現行の [動画契約 §20](../contracts/CONTRACTS.md) は中断時に描きかけを片付ける。外部のベイクを理由に再開方法を変えない。

## 利用条件と本体への反映

- [Rapier のリポジトリ](https://github.com/dimforge/rapier) で Apache-2.0 の表示を確認。採用時は選定版の依存一式と機能設定を再確認し、`cargo deny check` と同じ初期条件からの再試行を行う。今回は依存の変更なし。
- [Epic の EULA](https://www.unrealengine.com/eula/unrealengine)（2026-12-10 更新、冒頭と §19 の一部）では用途によってシートの扱いが異なる。映像だけを作る場合の例外を、ツールやエンジンを配布する場合まで広げない。[Blender の説明](https://www.blender.org/about/license/)（検索抜粋）は本体の GPL、Python API を使う公開スクリプト、生成した画像の扱いを分けている。別途取得した素材の条件は個別に確認する。
- 外部製品、配布用コード、論文の図とデータは取り込んでいない。論文付属実装の利用許諾は未確認。[空力の比較](../adr/0015-aero.md) で得た値を実物の荷重に換算しない。本体側の決定は [ADR 0049](../adr/0049-contact-effects.md) と [ADR 0050](../adr/0050-world-conditions.md) に従う。外部の物理方式の実機テスト・PR はない。描画については [KAI-CE01](contact-effects.md) の条件で Cycles と比較した。
