# 画面

- モック (構成の正本): [mock.html](mock.html)
- 実装の画面: [試作車](screens/main.png)・[2 つの版の比較](screens/compare.png)・[部品を作る窓](screens/part-dialog.png)
- 画面は E2E テストが試作車 (`fixtures/screens/car.json`) を作って撮る。画面を変えたら撮り直す:

```powershell
$env:KAI_UI_SHOTS="$PWD\docs\design\screens"; cargo test -p kai-app -- --ignored compares
```

## 方針

- 3D ビューが主役。左は「何があるか」、右は「選んだものの中身」、下は「いま動いている処理」。
- 暗いグレーの上で、色は意味にだけ使う: 水色 = 選択・進行中、緑 = 合格・完了、黄 = 未検証・注意、赤 = 失敗。
- 生成したエンジンと表示しているエンジンを、ビューの左下にいつも出す。
- 選択中のモデルは枠で示し、材質の色を変えない。材質の判断を誤らせないため。
- 文字は OS の日本語フォント (Yu Gothic UI) を読み込む。アプリには同梱しない。

## モックとの差

- 部品の寸法は「この寸法で新しい版を作る」を押して確定する。動かすたびに版が増えるのを避けるため。
