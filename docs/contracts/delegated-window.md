# 本人からの一回の依頼（ADR 0056・§16）

1. world_window_plan はローカルのみ。project, world_id, base_generation, camera_ids（順序付き一意 1〜8、必須）、device_id（自分の登録端末に表示される dev_ と小文字16進32桁）から ticket, target, allow_ai を返す。同じ名前（前後の空白を除く）の別カメラがある視点は選べない。scope は作品 ID と head、世界 ID と世代・head、固定版一覧、選択したカメラ ID 列、宛先と鍵の識別、端末を含む版固定情報。PC に留める。ticket は次の配列を空白なし UTF-8 JSON にした文字列。[ "kai.window.1", httpsのorigin, device_id, 作品名, 世界名, 世代番号, [場所名…], scope全体のSHA-256小文字16進 ]。照合は ticket の文字列そのものの SHA-256（target）。端末には作品・世界・場所の名前、世代、宛先、照合用の指紋のみ。原本、世界の座標、鍵、内部の ID 一覧は出さない。
2. 本人が登録端末の専用画面で ticket を貼り、対象・世代・全視点・指紋・この端末だけ・期限を確認して依頼を明示確定する。Worker は origin、現在の登録、対象端末との一致を確認し、サーバーで ticket から target を計算。ランダムな grant_id（win_ と小文字16進32桁）を発行。発行から10分、1回。端末で取消可能。PC 側から発行不可。
3. world_window_send は plan と同じ引数に ticket, grant_id が必須。一般の AI 送信許可と ticket 完全一致を求める。認証済み PC の /api/pc/windows/{grant_id} で GET → {state:"approved",target,device_id,expires}（Unix ms）を描画前に照合。描画後も設定・版・対象を再照合。PUT 同パス JSON {target,device_id,digest,size}（digest は HTML の SHA-256、最大15 MiB）で一度だけ開始 → {state:"open"}。PUT /{n} で 0 起算 1 MiB 分割 → {ok:true}。対象を再検査し POST /ready {} → {state:"ready"} でのみ成功。端末は /api/pc/ を使えない。鍵、登録コード、画像を監査ログに残さない。
4. Worker は各段階で状態、登録、期限、取消を検査。完了直前に全量と digest を照合。重複、未完、使用済みを断る。閲覧は同じ登録端末だけ、完了から24時間以内。解除・取消・期限切れで閲覧不可とし内容を破棄。棚、他端末、圏外保存、静止画依頼には混ぜない。監査には依頼番号、端末、target、時刻、状態を残す。PC 側でも対象と送信結果を追えるようにする。失敗・通信途絶時も勝手に新しい送信を始めない。

PC では承認を照合した後、描画前に作品内の `windows/<grant_id>-approved.json` に依頼・対象・端末・期限と呼出元を記録する。同じ番号の再開始は拒否。終了時は別ファイル `windows/<grant_id>-result.json` に結果を新規保存する。ready 応答を確認できない場合と終了記録の欠落は配達不明として扱い、本人の端末で確認する。範囲を固定するため revision.json の内容と表示用 GLB を再照合し、承認後の描画では他作品のキャッシュを使わない。PC の送信許可・鍵・宛先は各転送前にも調べる。作品に対する通常の編集は転送から完了確認まで排他にする。

選択した視点の名前は前後の空白を除いて、未選択も含む同じ世界の全カメラから一意に識別できるものに限る。旧 Worker が依頼照会に not_found を返した場合は描画前に unsupported とし、手動の共有棚へ切り替えない。


## 利用手順

1. 対応版の預かり先と PC を用意する。本人が PC の設定で AI 送信を許可し、自分の登録スマホで「窓の受信箱」を開く。端末番号は登録コードや Cookie と異なる。登録コード・PC の鍵は AI に渡さない。
2. 本人が作品・世界・視点を指定。AI は project_list、world_list、world_inspect で名前・版を確認し、world_window_plan に該当する ID だけを渡す。CLI は `kai-cli call world_window_plan @plan.json`。plan.json は MCP と同じ JSON で、[必須項目](../MCP-TOOLS.md#world_window_plan)だけを渡す。
3. AI から受け取った ticket を本人がスマホに貼る。名前、世代、場所の並び、target と宛先を確認し、この端末に限る依頼を確定する。本人は発行された番号だけを伝える。中止する場合は受信箱で取り消す。
4. 同じ入力に ticket と grant_id を加え、`kai-cli call world_window_send @send.json` または同じ MCP ツールで実行。内容が変わった場合は改めて本人の判断を待つ。通信断を含む unconfirmed は未送信とは限らない。受信箱で確認してから次を決める。控えは作品内 windows/ の番号別 approved と result。監査ファイルや端末番号を公開しない。
