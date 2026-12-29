# ADR 0041　読み込んだカメラと独立した Cine Camera の二系統を測る

[ADR 0039](0039-interchange-axis.md)・[契約](../contracts/unreal.md) を補足する。GLB は縦画角を持つが焦点距離とセンサー高を別々には伝えない。Interchange のカメラは軸補正後のまま観測し、台帳の姿勢と mm 値で新規レベルに別の Cine Camera Actor を作る。ロールも区別するため正面と上をそれぞれ照合する。比較の横幅は縦画角を保つ 16:9 とする。動画の解像度や未指定の絞りは推定しない。

Epic の [CineCameraComponent](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/CineCameraComponent?application_version=5.6)、[CameraComponent](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/CameraComponent?application_version=5.6)、[EditorActorSubsystem](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/EditorActorSubsystem?application_version=5.6)、[MathLibrary](https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/MathLibrary?application_version=5.6) の公開 Python API を参照。実機での画面端の一致や MRQ のクロップは別途検証する。
