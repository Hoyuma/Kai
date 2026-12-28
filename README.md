# 界 - kai -

AI と人が一緒に 3D を作り、**なぜ現実的なのかを測って確かめる**ための、Windows のローカルデスクトップアプリ。
目的と範囲は [仕様](docs/spec/SPEC.md)、いま動くものと残りは [STATUS](docs/STATUS.md)、文書の地図は [docs/README.md](docs/README.md)。

![スマホで回して確かめる](docs/design/screens/phone-3d.jpg) ![レンダリングを回す](docs/design/screens/phone-turn.jpg)

![世界: 地形・道路・森・空の中に車を置く](docs/design/screens/world.png)

![試作車の 2 つの版を並べて比べる](docs/design/screens/compare.png)

## 必要なもの

- Windows 10 / 11 (x64)、Vulkan か DirectX 12 が使える GPU
- [Rust](https://rustup.rs/) と Visual Studio Build Tools (C++)。版は `rust-toolchain.toml` で固定
- [Blender](https://www.blender.org/download/) 4.2 以降 (確認済みは 5.3.1)。無くても、界だけの機能は使える

- [SolidCraft](https://github.com/tangency-labs/solidcraft/releases) 0.75 以降 (任意)。寸法精度の要る部品を CAD のソリッドとして作る。ポータブル版を `<ユーザー>\SolidCraft\` に展開するか、`KAI_SOLIDCRAFT` に `solidcraft-cli.exe` を指定する

Blender は `C:\Program Files\Blender Foundation\` と `<ユーザー>\Blender\` から自動で探す。ほかの場所なら環境変数 `KAI_BLENDER` に `blender.exe` を指定する。

## 入れる・更新する

[Inno Setup 6](https://jrsoftware.org/inno-setup) を入れた PC で、インストーラーを作る。

```powershell
cargo xtask installer
```

できた `target\installer\kai-setup-<版>.exe` を実行する。管理者の権限は要らない。更新も同じで、`Cargo.toml` の版を上げて作り直し、上書きで実行する。

**AI アプリの中からは実行しない。** Claude アプリの中から実行すると、入れたものと作品の置き場が、そのアプリの中だけに見える場所に入ることがある。エクスプローラーから実行する。

作品は `%LOCALAPPDATA%\Kai\Works\` に、1 作品 1 フォルダで保存される。更新でもアンインストールでも消えない。フォルダごとコピーすればバックアップや移動ができる。場所は環境変数 `KAI_WORKSPACE` か `--workspace` で変えられる。
前の置き場 (`<ユーザー>\KaiProjects`) に作品があれば、ホームの「引き継ぐ」で、複製と照合をして移せる。元は変えない。

### 入れずに動かす (開発)

```powershell
cargo xtask cargo build --release
```
```powershell
.\target\release\kai.exe --workspace <作品を置くフォルダ>
```

## 使い方

| したいこと | 操作 |
|---|---|
| 初めて触る | ホームの「見本から始める」 |
| 操作を探す | `Ctrl+K` に名前を打つ。ショートカットの一覧は `F1` |
| 形を置く | 左の「形を足す」。箱・球・円柱・平面 |
| 見る | 左ドラッグで回転、右ドラッグで平行移動、ホイールで拡大。`F` 全体、`W` ワイヤー、`1` `3` `7` 正面・右・上 |
| 動かす | `G` で移動に切り替えてドラッグ (Shift で上下)。または右の数値 |
| 寸法を変える | 右の「形の寸法」→「この寸法で新しい版を作る」 |
| 版を比べる・戻す | モデルを選び、左の「版」で「比べる」「この版を使う」 |
| 外部エンジンで部品を作る | 左の「部品を作る…」で Blender か SolidCraft を選ぶ |
| Blender で直す | 「Blender で開く」で複製を直し、保存して「取り込む」 |
| 外で作ったものを入れる | 「取り込む」か、窓にファイルを落とす (.glb / .blend)、または `kai-cli import <作品> <ファイル>` |
| スマホで見る | AI に「スマホで見せて」と頼む。または右の「決定してスマホへ」を 1 → 2 → 3 と進む。返事は「返事を貼る」 |
| 世界を作る | 上の「世界」→「新しい世界」。左の「モデルの棚」から「置く」「散らす」、右で空・地形・道路・ライト |
| 撮る | 上の「撮影」→「いまの視点にカメラを置く」→「静止画を撮る」。動画は「カメラの動き」で動きを付けて「動画を書き出す」(MP4 には Blender が要る。無ければ連番の画像)。「Cycles で描いて比べる」で差を数値にする |
| 動きを付ける | 下の「動き」で時刻を選び、姿勢を記録して再生 |

GLB で読めるもの・読めないものは [契約 §2](docs/contracts/CONTRACTS.md)。テクスチャは「世界」で表示し、「造形」では表示しない。

## AI から使う (MCP)

界を入れたら、画面の下の「エンジン」にある「設定をコピー」で、それぞれの AI に貼る設定が取れる。次のコマンドでも同じものが出る。どちらも**見せるだけ**で、利用者の設定ファイルは書き換えない。

### Claude Code

```powershell
& "$env:LOCALAPPDATA\Programs\Kai\kai-cli.exe" mcp-config claude | Out-File -Encoding utf8 .mcp.json
```

このフォルダで Claude Code を開き、`kai` の利用を許可する (`.mcp.json` は PC ごとの場所を含むので Git に入れない)。

### Codex

```powershell
& "$env:LOCALAPPDATA\Programs\Kai\kai-cli.exe" mcp-config codex
```

出力を `<ユーザー>\.codex\config.toml` の末尾に貼り、Codex を再起動する。

### つながったか確かめる

AI に「界のプロジェクト一覧を見せて」と頼む。続けて「2×1×0.5 m の赤い箱を Blender で作って、寸法を確かめて」と頼むと、Blender まで通っているか分かる。
ツールの一覧は [MCP-TOOLS.md](docs/MCP-TOOLS.md)。AI が読み書きできるのは保存先のプロジェクトの中だけで、任意の Python やコマンドは実行できない。

界は通信しない。ただし、つないだ AI は受け取った結果 (名前・寸法・依頼文・プレビュー画像) を自分のサービスへ送る。

## 開発

```powershell
cargo xtask fast
```
```powershell
cargo xtask full
```
```powershell
cargo xtask e2e
```

`fast` は構造の検査だけ (1 秒程度)、`full` は全テスト、`e2e` は実物の Blender と GPU を使う。重い検査は PC 全体で同時に 1 つだけ動き、使われていれば待つ。決まりは [AGENTS.md](AGENTS.md)。

Blender (GPL) と SolidCraft は同梱せず、利用者が導入したものを別のプロセスとして使う。

## ライセンス

[MIT](LICENSE)。依存ライブラリはそれぞれのライセンスに従う (`cargo deny check` で確認)。
