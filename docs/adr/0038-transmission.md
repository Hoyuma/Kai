# ADR 0038　GLB の透過と屈折率を Cycles に渡す

採用。[ADR 0013](0013-world-rendering.md) に追加。[契約](../contracts/transmission.md)。

界の世界では透過材を安価なアルファ混合で表示する。アルファは本来「表面が覆う割合」であり、材質内を抜ける光の割合と異なる。そこで表示時だけ近似し、ファイルには元の alphaMode と透過の係数を別々に残す。例えば角膜を OPAQUE、表面のアルファ 1、透過 1 とすれば、世界の表示で虹彩が見え、撮影では表面の欠損を作らず Blender の標準 glTF 読み込みに渡せる。

Khronos の [transmission](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_materials_transmission) と [ior のスキーマ](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Khronos/KHR_materials_ior/schema/material.KHR_materials_ior.schema.json) の係数、既定値と範囲を参照。特殊な ior=0 はファイルで維持し、実際の描画には注意を出す。規格に基づく実装で外部コードの取り込みはない。テクスチャによる部分透過、体積吸収、界独自の屈折描画は未対応。実際の光の曲がり方は形状・法線・入射角と読み込む Blender にも依存する。
