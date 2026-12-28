# MCP ツール

`cargo run -p kai-cli -- tools --markdown` が生成する。手で直さない。

`kai-cli call <ツール> '<JSON>'` でも同じものを呼べる。

## project_create

界のプロジェクトを新しく作る

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "80 文字以内の名前",
      "type": "string"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## project_list

プロジェクトの一覧 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

## scene_inspect

シーンの階層・位置・寸法・使っているリビジョンと、編集に必要な generation を返す (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## mesh_create_primitive

界のエンジンで基本形状を作ってシーンに置く

```json
{
  "additionalProperties": false,
  "properties": {
    "location": {
      "description": "m",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "material": {
      "additionalProperties": false,
      "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
      "properties": {
        "base_color": {
          "items": {
            "maximum": 1,
            "minimum": 0,
            "type": "number"
          },
          "maxItems": 4,
          "minItems": 4,
          "type": "array"
        },
        "double_sided": {
          "type": "boolean"
        },
        "emissive": {
          "description": "発光 (線形 RGB)",
          "items": {
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "metallic": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        },
        "name": {
          "type": "string"
        },
        "roughness": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        }
      },
      "type": "object"
    },
    "name": {
      "description": "モデルの名前",
      "type": "string"
    },
    "note": {
      "description": "変更の説明",
      "type": "string"
    },
    "primitive": {
      "description": "基本形状。原点は中心、単位は m",
      "oneOf": [
        {
          "additionalProperties": false,
          "properties": {
            "shape": {
              "const": "box"
            },
            "size": {
              "description": "[x, y, z] m",
              "items": {
                "type": "number"
              },
              "maxItems": 3,
              "minItems": 3,
              "type": "array"
            }
          },
          "required": [
            "shape",
            "size"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "radius": {
              "type": "number"
            },
            "segments": {
              "description": "4 の倍数",
              "maximum": 512,
              "minimum": 4,
              "type": "integer"
            },
            "shape": {
              "const": "sphere"
            }
          },
          "required": [
            "shape",
            "radius"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "height": {
              "description": "Y 方向",
              "type": "number"
            },
            "radius": {
              "type": "number"
            },
            "segments": {
              "description": "4 の倍数",
              "maximum": 512,
              "minimum": 4,
              "type": "integer"
            },
            "shape": {
              "const": "cylinder"
            }
          },
          "required": [
            "shape",
            "radius",
            "height"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "shape": {
              "const": "plane"
            },
            "size": {
              "description": "[x, z] m",
              "items": {
                "type": "number"
              },
              "maxItems": 2,
              "minItems": 2,
              "type": "array"
            }
          },
          "required": [
            "shape",
            "size"
          ],
          "type": "object"
        }
      ]
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "prompt": {
      "description": "人の依頼文。履歴に残る",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "rotation_deg": {
      "description": "度",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "scale": {
      "description": "拡大率",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    }
  },
  "required": [
    "project",
    "name",
    "primitive"
  ],
  "type": "object"
}
```

## mesh_revise_primitive

界の基本形状の寸法・材質を変えた新しいリビジョンを作る。元の版は残る

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "モデルの ID",
      "type": "string"
    },
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "material": {
      "additionalProperties": false,
      "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
      "properties": {
        "base_color": {
          "items": {
            "maximum": 1,
            "minimum": 0,
            "type": "number"
          },
          "maxItems": 4,
          "minItems": 4,
          "type": "array"
        },
        "double_sided": {
          "type": "boolean"
        },
        "emissive": {
          "description": "発光 (線形 RGB)",
          "items": {
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "metallic": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        },
        "name": {
          "type": "string"
        },
        "roughness": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        }
      },
      "type": "object"
    },
    "note": {
      "description": "変更の説明",
      "type": "string"
    },
    "primitive": {
      "description": "基本形状。原点は中心、単位は m",
      "oneOf": [
        {
          "additionalProperties": false,
          "properties": {
            "shape": {
              "const": "box"
            },
            "size": {
              "description": "[x, y, z] m",
              "items": {
                "type": "number"
              },
              "maxItems": 3,
              "minItems": 3,
              "type": "array"
            }
          },
          "required": [
            "shape",
            "size"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "radius": {
              "type": "number"
            },
            "segments": {
              "description": "4 の倍数",
              "maximum": 512,
              "minimum": 4,
              "type": "integer"
            },
            "shape": {
              "const": "sphere"
            }
          },
          "required": [
            "shape",
            "radius"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "height": {
              "description": "Y 方向",
              "type": "number"
            },
            "radius": {
              "type": "number"
            },
            "segments": {
              "description": "4 の倍数",
              "maximum": 512,
              "minimum": 4,
              "type": "integer"
            },
            "shape": {
              "const": "cylinder"
            }
          },
          "required": [
            "shape",
            "radius",
            "height"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "shape": {
              "const": "plane"
            },
            "size": {
              "description": "[x, z] m",
              "items": {
                "type": "number"
              },
              "maxItems": 2,
              "minItems": 2,
              "type": "array"
            }
          },
          "required": [
            "shape",
            "size"
          ],
          "type": "object"
        }
      ]
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "prompt": {
      "description": "人の依頼文",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    }
  },
  "required": [
    "project",
    "asset_id",
    "primitive",
    "base_generation"
  ],
  "type": "object"
}
```

## node_update

シーンに置いたモデルの位置・回転・拡大・材質・表示・親・キーフレームを変える。指定した項目だけが変わる

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "clear_material": {
      "description": "材質の差し替えをやめる",
      "type": "boolean"
    },
    "clear_parent": {
      "type": "boolean"
    },
    "keyframes": {
      "description": "全体を置き換える。空なら動きを消す",
      "items": {
        "additionalProperties": false,
        "properties": {
          "location": {
            "description": "m",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "rotation_deg": {
            "description": "度",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "scale": {
            "description": "拡大率",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "time": {
            "description": "秒",
            "type": "number"
          }
        },
        "required": [
          "time",
          "location"
        ],
        "type": "object"
      },
      "maxItems": 10000,
      "type": "array"
    },
    "location": {
      "description": "m",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "material": {
      "additionalProperties": false,
      "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
      "properties": {
        "base_color": {
          "items": {
            "maximum": 1,
            "minimum": 0,
            "type": "number"
          },
          "maxItems": 4,
          "minItems": 4,
          "type": "array"
        },
        "double_sided": {
          "type": "boolean"
        },
        "emissive": {
          "description": "発光 (線形 RGB)",
          "items": {
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "metallic": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        },
        "name": {
          "type": "string"
        },
        "roughness": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        }
      },
      "type": "object"
    },
    "name": {
      "description": "",
      "type": "string"
    },
    "node_id": {
      "description": "",
      "type": "string"
    },
    "parent": {
      "description": "親のノード ID",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "rotation_deg": {
      "description": "度",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "scale": {
      "description": "拡大率",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "visible": {
      "type": "boolean"
    }
  },
  "required": [
    "project",
    "node_id",
    "base_generation"
  ],
  "type": "object"
}
```

## node_remove

シーンから外す。モデルと履歴は消えず、scene_undo で戻せる

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "node_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    }
  },
  "required": [
    "project",
    "node_id",
    "base_generation"
  ],
  "type": "object"
}
```

## scene_undo

直前の編集を取り消す

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "base_generation"
  ],
  "type": "object"
}
```

## scene_redo

取り消した編集をやり直す

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "base_generation"
  ],
  "type": "object"
}
```

## asset_import

プロジェクトの中 (ふつうは imports/) に置いた .glb / .blend を取り込む。プロジェクトの外は読めない。.blend は埋め込みスクリプトを実行せずに Blender で変換するジョブになる

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "指定すると、そのモデルの新しいリビジョンになる",
      "type": "string"
    },
    "made_with": {
      "description": "作ったソフトと版。例: SolidCraft 0.75.0",
      "type": "string"
    },
    "name": {
      "description": "",
      "type": "string"
    },
    "note": {
      "description": "",
      "type": "string"
    },
    "path": {
      "description": "例: imports/car.glb",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "prompt": {
      "description": "制作時の依頼文",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "solid_path": {
      "description": "GLB に添える STEP",
      "type": "string"
    },
    "source_path": {
      "description": "GLB に添える編集用の原本 (.sc / .blend / .FCStd / .step)",
      "type": "string"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "project",
    "path"
  ],
  "type": "object"
}
```

## asset_export

exports/ へ書き出す。同じ名前があれば上書きせず失敗する。revision_id が無ければシーン全体の GLB

```json
{
  "additionalProperties": false,
  "properties": {
    "file": {
      "description": "例: car.glb",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "revision_id": {
      "description": "",
      "type": "string"
    },
    "role": {
      "description": "display = GLB、source = .blend などの原本",
      "enum": [
        "display",
        "source",
        "solid"
      ]
    }
  },
  "required": [
    "project",
    "file"
  ],
  "type": "object"
}
```

## engine_list

使えるエンジンと、それぞれの版・対応機能 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

## blender_generate

Blender を起動して部品を組み合わせたモデルを作り (箱などの基本の形と、断面をつないだ滑らかな曲面 loft)、原本 (.blend) と表示用 (GLB) を界に登録するジョブ。新しく作るときは name と parts、既存モデルの修正版は asset_id と edits (部品を足すなら parts も) を渡す。元の版は残る。新しいモデルは原点を基準に置かれるので、並べるときは node_update で動かす。wait_seconds で完了を待つか、job_status で確認する

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "修正版を作るモデルの ID",
      "type": "string"
    },
    "edits": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "bevel": {
            "additionalProperties": false,
            "properties": {
              "segments": {
                "description": "丸めの分割数。solidcraft_generate では使わない",
                "maximum": 16,
                "minimum": 1,
                "type": "integer"
              },
              "width": {
                "description": "m",
                "type": "number"
              }
            },
            "required": [
              "width"
            ],
            "type": "object"
          },
          "delete": {
            "type": "boolean"
          },
          "location": {
            "description": "新しい位置 m",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "material": {
            "additionalProperties": false,
            "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
            "properties": {
              "base_color": {
                "items": {
                  "maximum": 1,
                  "minimum": 0,
                  "type": "number"
                },
                "maxItems": 4,
                "minItems": 4,
                "type": "array"
              },
              "double_sided": {
                "type": "boolean"
              },
              "emissive": {
                "description": "発光 (線形 RGB)",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "metallic": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              },
              "name": {
                "type": "string"
              },
              "roughness": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              }
            },
            "type": "object"
          },
          "object": {
            "description": "直す部品の名前 (revision_inspect の parts の object)",
            "type": "string"
          },
          "rotation_deg": {
            "description": "度",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "size": {
            "description": "新しい外形 m。くり抜いた部品では、穴と角の丸めも一緒に伸び縮みする (警告が付く)",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          }
        },
        "required": [
          "object"
        ],
        "type": "object"
      },
      "maxItems": 500,
      "type": "array"
    },
    "name": {
      "description": "新しいモデルの名前",
      "type": "string"
    },
    "note": {
      "description": "変更の説明",
      "type": "string"
    },
    "parts": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "bevel": {
            "additionalProperties": false,
            "properties": {
              "segments": {
                "description": "丸めの分割数。solidcraft_generate では使わない",
                "maximum": 16,
                "minimum": 1,
                "type": "integer"
              },
              "width": {
                "description": "m",
                "type": "number"
              }
            },
            "required": [
              "width"
            ],
            "type": "object"
          },
          "cuts": {
            "description": "くり抜く形",
            "items": {
              "additionalProperties": false,
              "properties": {
                "location": {
                  "description": "部品の中心 (loft は原点) からの位置 m",
                  "items": {
                    "type": "number"
                  },
                  "maxItems": 3,
                  "minItems": 3,
                  "type": "array"
                },
                "loft": {
                  "additionalProperties": false,
                  "properties": {
                    "closed": {
                      "description": "最後の断面を最初につなぐ (輪・縁取り)",
                      "type": "boolean"
                    },
                    "creases": {
                      "description": "点の列に沿う折れ目",
                      "items": {
                        "additionalProperties": false,
                        "properties": {
                          "first": {
                            "description": "効き始める断面。省くと最初から",
                            "maximum": 127,
                            "minimum": 0,
                            "type": "integer"
                          },
                          "last": {
                            "description": "効き終わる断面。省くと最後まで",
                            "maximum": 127,
                            "minimum": 0,
                            "type": "integer"
                          },
                          "point": {
                            "description": "断面の中の点の番号 (0 から)",
                            "maximum": 127,
                            "minimum": 0,
                            "type": "integer"
                          },
                          "strength": {
                            "description": "0 で滑らか、1 で角",
                            "maximum": 1,
                            "minimum": 0,
                            "type": "number"
                          }
                        },
                        "required": [
                          "point",
                          "strength"
                        ],
                        "type": "object"
                      },
                      "maxItems": 128,
                      "type": "array"
                    },
                    "mirror": {
                      "description": "半分だけ書き、この軸の向きに折り返す。折り返す面の上に置けるのは最初と最後の点だけ",
                      "enum": [
                        "x",
                        "y",
                        "z"
                      ]
                    },
                    "repeat": {
                      "additionalProperties": false,
                      "properties": {
                        "axis": {
                          "description": "部品の原点を通る軸",
                          "enum": [
                            "x",
                            "y",
                            "z"
                          ]
                        },
                        "count": {
                          "description": "等間隔に並べる数",
                          "maximum": 64,
                          "minimum": 2,
                          "type": "integer"
                        }
                      },
                      "required": [
                        "axis",
                        "count"
                      ],
                      "type": "object"
                    },
                    "section_creases": {
                      "description": "断面に沿う折れ目",
                      "items": {
                        "additionalProperties": false,
                        "properties": {
                          "section": {
                            "description": "断面の番号 (0 から)",
                            "maximum": 127,
                            "minimum": 0,
                            "type": "integer"
                          },
                          "strength": {
                            "description": "0 で滑らか、1 で角",
                            "maximum": 1,
                            "minimum": 0,
                            "type": "number"
                          }
                        },
                        "required": [
                          "section",
                          "strength"
                        ],
                        "type": "object"
                      },
                      "maxItems": 128,
                      "type": "array"
                    },
                    "sections": {
                      "description": "断面の並び。面はすべての点を通る",
                      "items": {
                        "description": "輪を回る順の点。数はすべての断面で同じ。両端の断面は、全部同じ点にすると 1 点に閉じる",
                        "items": {
                          "description": "location からの位置 m",
                          "items": {
                            "type": "number"
                          },
                          "maxItems": 3,
                          "minItems": 3,
                          "type": "array"
                        },
                        "maxItems": 128,
                        "minItems": 2,
                        "type": "array"
                      },
                      "maxItems": 128,
                      "minItems": 2,
                      "type": "array"
                    },
                    "steps": {
                      "description": "[断面の間, 点の間] の分割。既定 [4, 4]",
                      "items": {
                        "maximum": 16,
                        "minimum": 1,
                        "type": "integer"
                      },
                      "maxItems": 2,
                      "minItems": 2,
                      "type": "array"
                    }
                  },
                  "required": [
                    "sections"
                  ],
                  "type": "object"
                },
                "rotation_deg": {
                  "description": "内在的 XYZ オイラー角。度",
                  "items": {
                    "type": "number"
                  },
                  "maxItems": 3,
                  "minItems": 3,
                  "type": "array"
                },
                "segments": {
                  "description": "丸い形の分割数。4 の倍数",
                  "maximum": 256,
                  "minimum": 4,
                  "type": "integer"
                },
                "shape": {
                  "description": "cylinder と cone の軸は Y。torus は XZ 平面に寝て、太さは size の y。loft は断面をつないだ滑らかな曲面で、size の代わりに loft を渡す。bevel は付けられない",
                  "enum": [
                    "box",
                    "sphere",
                    "cylinder",
                    "cone",
                    "torus",
                    "loft"
                  ]
                },
                "size": {
                  "description": "界の軸での外形 [x, y, z] m。Y が上。loft 以外では必須",
                  "items": {
                    "type": "number"
                  },
                  "maxItems": 3,
                  "minItems": 3,
                  "type": "array"
                }
              },
              "required": [
                "shape"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "location": {
            "description": "中心の位置 m",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "loft": {
            "additionalProperties": false,
            "properties": {
              "closed": {
                "description": "最後の断面を最初につなぐ (輪・縁取り)",
                "type": "boolean"
              },
              "creases": {
                "description": "点の列に沿う折れ目",
                "items": {
                  "additionalProperties": false,
                  "properties": {
                    "first": {
                      "description": "効き始める断面。省くと最初から",
                      "maximum": 127,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "last": {
                      "description": "効き終わる断面。省くと最後まで",
                      "maximum": 127,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "point": {
                      "description": "断面の中の点の番号 (0 から)",
                      "maximum": 127,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "strength": {
                      "description": "0 で滑らか、1 で角",
                      "maximum": 1,
                      "minimum": 0,
                      "type": "number"
                    }
                  },
                  "required": [
                    "point",
                    "strength"
                  ],
                  "type": "object"
                },
                "maxItems": 128,
                "type": "array"
              },
              "mirror": {
                "description": "半分だけ書き、この軸の向きに折り返す。折り返す面の上に置けるのは最初と最後の点だけ",
                "enum": [
                  "x",
                  "y",
                  "z"
                ]
              },
              "repeat": {
                "additionalProperties": false,
                "properties": {
                  "axis": {
                    "description": "部品の原点を通る軸",
                    "enum": [
                      "x",
                      "y",
                      "z"
                    ]
                  },
                  "count": {
                    "description": "等間隔に並べる数",
                    "maximum": 64,
                    "minimum": 2,
                    "type": "integer"
                  }
                },
                "required": [
                  "axis",
                  "count"
                ],
                "type": "object"
              },
              "section_creases": {
                "description": "断面に沿う折れ目",
                "items": {
                  "additionalProperties": false,
                  "properties": {
                    "section": {
                      "description": "断面の番号 (0 から)",
                      "maximum": 127,
                      "minimum": 0,
                      "type": "integer"
                    },
                    "strength": {
                      "description": "0 で滑らか、1 で角",
                      "maximum": 1,
                      "minimum": 0,
                      "type": "number"
                    }
                  },
                  "required": [
                    "section",
                    "strength"
                  ],
                  "type": "object"
                },
                "maxItems": 128,
                "type": "array"
              },
              "sections": {
                "description": "断面の並び。面はすべての点を通る",
                "items": {
                  "description": "輪を回る順の点。数はすべての断面で同じ。両端の断面は、全部同じ点にすると 1 点に閉じる",
                  "items": {
                    "description": "location からの位置 m",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 3,
                    "minItems": 3,
                    "type": "array"
                  },
                  "maxItems": 128,
                  "minItems": 2,
                  "type": "array"
                },
                "maxItems": 128,
                "minItems": 2,
                "type": "array"
              },
              "steps": {
                "description": "[断面の間, 点の間] の分割。既定 [4, 4]",
                "items": {
                  "maximum": 16,
                  "minimum": 1,
                  "type": "integer"
                },
                "maxItems": 2,
                "minItems": 2,
                "type": "array"
              }
            },
            "required": [
              "sections"
            ],
            "type": "object"
          },
          "material": {
            "additionalProperties": false,
            "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
            "properties": {
              "base_color": {
                "items": {
                  "maximum": 1,
                  "minimum": 0,
                  "type": "number"
                },
                "maxItems": 4,
                "minItems": 4,
                "type": "array"
              },
              "double_sided": {
                "type": "boolean"
              },
              "emissive": {
                "description": "発光 (線形 RGB)",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "metallic": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              },
              "name": {
                "type": "string"
              },
              "roughness": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              }
            },
            "type": "object"
          },
          "name": {
            "description": "部品の名前。重複不可",
            "type": "string"
          },
          "rotation_deg": {
            "description": "内在的 XYZ オイラー角。度",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "segments": {
            "description": "丸い形の分割数。4 の倍数",
            "maximum": 256,
            "minimum": 4,
            "type": "integer"
          },
          "shape": {
            "description": "cylinder と cone の軸は Y。torus は XZ 平面に寝て、太さは size の y。loft は断面をつないだ滑らかな曲面で、size の代わりに loft を渡す。bevel は付けられない",
            "enum": [
              "box",
              "sphere",
              "cylinder",
              "cone",
              "torus",
              "loft"
            ]
          },
          "size": {
            "description": "界の軸での外形 [x, y, z] m。Y が上。loft 以外では必須",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          }
        },
        "required": [
          "name",
          "shape"
        ],
        "type": "object"
      },
      "maxItems": 500,
      "type": "array"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "prompt": {
      "description": "人の依頼文。履歴に残る",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## solidcraft_generate

SolidCraft (CAD) で、blender_generate と同じ parts から厳密なソリッドを作り、原本 (.sc)・STEP・表示用 GLB を界に登録するジョブ。寸法精度の要る機械部品や、同じ形を Blender と比べたいときに使う。楕円の球・円柱、球・ドーナツの角の丸め、滑らかな曲面 (loft) は作れない。segments (bevel の中も) は使わない。新しく作るときは name と parts を渡す。部品ごとの修正 (edits) はできないので、既存モデルを直すときは asset_id と、作り直す parts の全部を渡す

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "修正版を作るモデルの ID",
      "type": "string"
    },
    "name": {
      "description": "新しいモデルの名前",
      "type": "string"
    },
    "note": {
      "description": "変更の説明",
      "type": "string"
    },
    "parts": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "bevel": {
            "additionalProperties": false,
            "properties": {
              "segments": {
                "description": "丸めの分割数。solidcraft_generate では使わない",
                "maximum": 16,
                "minimum": 1,
                "type": "integer"
              },
              "width": {
                "description": "m",
                "type": "number"
              }
            },
            "required": [
              "width"
            ],
            "type": "object"
          },
          "cuts": {
            "description": "くり抜く形",
            "items": {
              "additionalProperties": false,
              "properties": {
                "location": {
                  "description": "部品の中心 (loft は原点) からの位置 m",
                  "items": {
                    "type": "number"
                  },
                  "maxItems": 3,
                  "minItems": 3,
                  "type": "array"
                },
                "rotation_deg": {
                  "description": "内在的 XYZ オイラー角。度",
                  "items": {
                    "type": "number"
                  },
                  "maxItems": 3,
                  "minItems": 3,
                  "type": "array"
                },
                "segments": {
                  "description": "丸い形の分割数。4 の倍数",
                  "maximum": 256,
                  "minimum": 4,
                  "type": "integer"
                },
                "shape": {
                  "description": "cylinder と cone の軸は Y。torus は XZ 平面に寝て、太さは size の y",
                  "enum": [
                    "box",
                    "sphere",
                    "cylinder",
                    "cone",
                    "torus"
                  ]
                },
                "size": {
                  "description": "界の軸での外形 [x, y, z] m。Y が上",
                  "items": {
                    "type": "number"
                  },
                  "maxItems": 3,
                  "minItems": 3,
                  "type": "array"
                }
              },
              "required": [
                "shape",
                "size"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "location": {
            "description": "中心の位置 m",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "material": {
            "additionalProperties": false,
            "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
            "properties": {
              "base_color": {
                "items": {
                  "maximum": 1,
                  "minimum": 0,
                  "type": "number"
                },
                "maxItems": 4,
                "minItems": 4,
                "type": "array"
              },
              "double_sided": {
                "type": "boolean"
              },
              "emissive": {
                "description": "発光 (線形 RGB)",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "metallic": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              },
              "name": {
                "type": "string"
              },
              "roughness": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              }
            },
            "type": "object"
          },
          "name": {
            "description": "部品の名前。重複不可",
            "type": "string"
          },
          "rotation_deg": {
            "description": "内在的 XYZ オイラー角。度",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "segments": {
            "description": "丸い形の分割数。4 の倍数",
            "maximum": 256,
            "minimum": 4,
            "type": "integer"
          },
          "shape": {
            "description": "cylinder と cone の軸は Y。torus は XZ 平面に寝て、太さは size の y",
            "enum": [
              "box",
              "sphere",
              "cylinder",
              "cone",
              "torus"
            ]
          },
          "size": {
            "description": "界の軸での外形 [x, y, z] m。Y が上",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          }
        },
        "required": [
          "name",
          "shape",
          "size"
        ],
        "type": "object"
      },
      "maxItems": 500,
      "minItems": 1,
      "type": "array"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "prompt": {
      "description": "人の依頼文。履歴に残る",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "project",
    "parts"
  ],
  "type": "object"
}
```

## blender_render

リビジョンを Blender の Cycles で描くジョブ。画像は derived/ に置く

```json
{
  "additionalProperties": false,
  "properties": {
    "height": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "pitch_deg": {
      "type": "number"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "revision_id": {
      "description": "",
      "type": "string"
    },
    "samples": {
      "description": "",
      "maximum": 1024,
      "minimum": 1,
      "type": "integer"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    },
    "width": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "yaw_deg": {
      "type": "number"
    }
  },
  "required": [
    "project",
    "revision_id"
  ],
  "type": "object"
}
```

## blender_open

原本の複製を Blender の画面で開く。人が画面で直したいときに使う

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "revision_id": {
      "description": "",
      "type": "string"
    }
  },
  "required": [
    "project",
    "revision_id"
  ],
  "type": "object"
}
```

## aero_analyze

1 つのリビジョンのまわりの気流を GPU で解き、抵抗と上下の力、空気の速さの断面図を返すジョブ。形どうしを比べるための値で、実物の値ではない (流線形では抵抗が大きめに出る)。比べるときは front・ground・cells をそろえる。作品は変えない。車 1 台で 1〜3 分かかるので、job_status で待つ

```json
{
  "additionalProperties": false,
  "properties": {
    "cells": {
      "description": "形の長さを割る数。既定 180。大きいほど細かく遅い",
      "maximum": 240,
      "minimum": 16,
      "type": "integer"
    },
    "front": {
      "description": "形の前の向き。空気は前から後ろへ流れる",
      "enum": [
        "+x",
        "-x",
        "+z",
        "-z"
      ]
    },
    "ground": {
      "description": "走る床の上に置く。既定 true。false なら宙に浮かせる",
      "type": "boolean"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "revision_id": {
      "description": "調べる版",
      "type": "string"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    },
    "wheels": {
      "description": "転がる車輪。前輪と後輪は別の組にし、左右は同じ組にする。省くと回さない",
      "items": {
        "additionalProperties": false,
        "properties": {
          "parts": {
            "description": "一緒に回る部品の名前の始まり (例: タイヤ前, リム前)",
            "items": {
              "type": "string"
            },
            "minItems": 1,
            "type": "array"
          }
        },
        "required": [
          "parts"
        ],
        "type": "object"
      },
      "maxItems": 8,
      "type": "array"
    }
  },
  "required": [
    "project",
    "revision_id",
    "front"
  ],
  "type": "object"
}
```

## job_status

ジョブの状態・進み具合・結果・失敗の理由。job_id が無ければ新しい順の一覧 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "include_log": {
      "description": "エンジンのログの末尾も返す",
      "type": "boolean"
    },
    "job_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## job_cancel

待機中・実行中のジョブを止める。界が起動したプロセスだけが止まる

```json
{
  "additionalProperties": false,
  "properties": {
    "job_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "job_id"
  ],
  "type": "object"
}
```

## job_retry

失敗・中止・中断したジョブを同じ内容でやり直す。新しいジョブになる

```json
{
  "additionalProperties": false,
  "properties": {
    "job_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "project",
    "job_id"
  ],
  "type": "object"
}
```

## revision_list

モデルのリビジョン一覧。取り消した版も残っている (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "asset_id"
  ],
  "type": "object"
}
```

## revision_inspect

リビジョンの由来・パラメーター・検証結果・部品。界が今測り直した値も返す (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "revision_id": {
      "description": "",
      "type": "string"
    }
  },
  "required": [
    "project",
    "revision_id"
  ],
  "type": "object"
}
```

## revision_compare

2 つのリビジョンの寸法・面積・体積・材質の差 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "a": {
      "description": "リビジョン ID",
      "type": "string"
    },
    "b": {
      "description": "リビジョン ID",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "a",
    "b"
  ],
  "type": "object"
}
```

## revision_activate

表示に使うリビジョンを切り替える

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "",
      "type": "string"
    },
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "revision_id": {
      "description": "",
      "type": "string"
    }
  },
  "required": [
    "project",
    "asset_id",
    "revision_id",
    "base_generation"
  ],
  "type": "object"
}
```

## preview_capture

界のエンジンでシーン、または 1 つのリビジョンを描いた画像を返す。path はプロジェクトのフォルダからの相対パス (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "height": {
      "description": "px",
      "maximum": 2048,
      "minimum": 64,
      "type": "integer"
    },
    "pitch_deg": {
      "maximum": 89,
      "minimum": -89,
      "type": "number"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "revision_id": {
      "description": "",
      "type": "string"
    },
    "width": {
      "description": "px",
      "maximum": 2048,
      "minimum": 64,
      "type": "integer"
    },
    "wireframe": {
      "type": "boolean"
    },
    "yaw_deg": {
      "description": "0 で正面 (+Z 側)、90 で +X 側から見る",
      "type": "number"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## review_export

スマホ (iPhone) で見るレビュー用の HTML を 1 つ書き出す。指で回せる 3D、Cycles で全周を撮った画像、2 つの版の比較、寸法、コメント欄が入る。書き出すだけで送信はしない。人に頼まれたら、このジョブの id を review_share に渡して届ける。未設定なら、path のファイルを非公開の場所 (非公開のアーティファクトなど) に置いて https のリンクを渡す。原本と依頼文は入らない

```json
{
  "additionalProperties": false,
  "properties": {
    "frames": {
      "description": "全周を撮る枚数。0 なら撮らず Blender も使わない。1 は不可。既定 36",
      "maximum": 72,
      "minimum": 0,
      "type": "integer"
    },
    "height": {
      "description": "px。既定 1800",
      "maximum": 2048,
      "minimum": 256,
      "type": "integer"
    },
    "pitch_deg": {
      "maximum": 80,
      "minimum": -80,
      "type": "number"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "revision_ids": {
      "description": "見せる版。2 つなら切り替えて比べられる",
      "items": {
        "type": "string"
      },
      "maxItems": 2,
      "minItems": 1,
      "type": "array"
    },
    "samples": {
      "description": "既定 64",
      "maximum": 512,
      "minimum": 1,
      "type": "integer"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    },
    "width": {
      "description": "px。既定 1206",
      "maximum": 2048,
      "minimum": 256,
      "type": "integer"
    }
  },
  "required": [
    "project",
    "revision_ids"
  ],
  "type": "object"
}
```

## review_import

人がスマホの「返事をコピー」で得た文字を受け取り、レビューとして残す。作品は変わらない。判定が revise なら、コメントを読んで新しい版を作る

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "reply": {
      "description": "貼り付けられた文字をそのまま。前後の文が混ざっていてもよい",
      "type": "string"
    }
  },
  "required": [
    "project",
    "reply"
  ],
  "type": "object"
}
```

## review_list

受け取ったレビューの一覧。コメントは人の意見で、位置はモデルの座標 (m)。スマホから送られた返事は、先に review_receive で受け取る (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## review_share

完了した review_export を、人が設定した自分用の預かり先へ送り、登録済みのスマホで開ける https のリンクを返す。人に頼まれたときだけ使う。人が PC の画面で送信を許可していなければ not_allowed になるので、そのときは人に頼む。同じ job_id と request_id なら何度送っても 1 つ

```json
{
  "additionalProperties": false,
  "properties": {
    "expires_days": {
      "description": "見られる日数。既定 7",
      "maximum": 30,
      "minimum": 1,
      "type": "integer"
    },
    "job_id": {
      "description": "完了した review_export のジョブの id",
      "type": "string"
    },
    "project": {
      "description": "プロジェクト名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    }
  },
  "required": [
    "project",
    "job_id"
  ],
  "type": "object"
}
```

## review_shares

預かり先にあるレビュー (リンク・期限・状態) と、登録済みの端末、まだ受け取っていない返事の数 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

## review_revoke

預けたレビューを取り消す。スマホから見られなくなる。PC の作品と、受け取り済みの返事は変わらない

```json
{
  "additionalProperties": false,
  "properties": {
    "share_id": {
      "description": "review_share か review_shares の share_id",
      "type": "string"
    }
  },
  "required": [
    "share_id"
  ],
  "type": "object"
}
```

## review_receive

スマホから送られた返事を受け取り、対象の版があるプロジェクトに残す。作品は変わらない。受け取れなかったものは waiting に理由が出る

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

