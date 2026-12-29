# ADR 0007: Unreal Engine は拡張点だけを用意する

- 状態: 受け渡しの順序は [ADR 0035](0035-unreal-exchange.md) で変更。以下は当初の計画。

`engine_list` では `not_implemented` として出し、ジョブは受け付けない。巨大な SDK を初期版の前提にしない。

検証の順番:
1. `UnrealEditor-Cmd` を最小のプロジェクトで起動し、終了コード・時間・ディスク量を測る。
2. 界の GLB を Interchange で取り込み、寸法と軸 (cm・Z-up・左手系) が往復で一致するか測る。
3. 同じ形状・材質・光で、界・Cycles・Unreal の描画を並べて差を数値にする。
4. 使えると分かってから、`kai-core` の Blender と同じ境界にアダプターを足す。
