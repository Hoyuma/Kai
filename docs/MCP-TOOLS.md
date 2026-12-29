# MCP ツール

`cargo xtask cargo run -p kai-cli -- tools --markdown` が生成する。手で直さない。

`kai-cli call <ツール> '<JSON>'` でも同じものを呼べる。

## project_create

界の作品を新しく作る

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "80 文字以内の名前",
      "type": "string"
    },
    "sample": {
      "description": "true なら、山小屋と雪の峠の見本を入れて始める",
      "type": "boolean"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## project_list

作品の一覧 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

## edit_history

造形または指定した世界の世代・現在の操作・直前からの履歴 (15 件まで) とやり直せる操作 (16 件まで)。保存時刻・編集元・操作名を返す (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID。省くと造形の履歴",
      "type": "string"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## scene_inspect

シーンの階層・位置・寸法・使っている版と、編集に必要な generation を返す (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "作品名 (project_list で確認)",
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
        "alpha_mode": {
          "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
          "enum": [
            "opaque",
            "mask",
            "blend"
          ]
        },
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
        "clearcoat": {
          "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        },
        "clearcoat_roughness": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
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
            "height": {
              "description": "先端までの高さ m。原点は根元。材質は形と一緒に決まる",
              "type": "number"
            },
            "seed": {
              "minimum": 0,
              "type": "integer"
            },
            "shape": {
              "const": "conifer"
            },
            "snow": {
              "maximum": 1,
              "minimum": 0,
              "type": "number"
            }
          },
          "required": [
            "shape",
            "height"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "seed": {
              "minimum": 0,
              "type": "integer"
            },
            "shape": {
              "const": "rock"
            },
            "size": {
              "description": "およその大きさ [x, y, z] m",
              "items": {
                "type": "number"
              },
              "maxItems": 3,
              "minItems": 3,
              "type": "array"
            },
            "snow": {
              "maximum": 1,
              "minimum": 0,
              "type": "number"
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
      "description": "作品名 (project_list で確認)",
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

界の基本形状の寸法・材質を変えた新しい版を作る。元の版は残る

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
        "alpha_mode": {
          "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
          "enum": [
            "opaque",
            "mask",
            "blend"
          ]
        },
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
        "clearcoat": {
          "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        },
        "clearcoat_roughness": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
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
            "height": {
              "description": "先端までの高さ m。原点は根元。材質は形と一緒に決まる",
              "type": "number"
            },
            "seed": {
              "minimum": 0,
              "type": "integer"
            },
            "shape": {
              "const": "conifer"
            },
            "snow": {
              "maximum": 1,
              "minimum": 0,
              "type": "number"
            }
          },
          "required": [
            "shape",
            "height"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "seed": {
              "minimum": 0,
              "type": "integer"
            },
            "shape": {
              "const": "rock"
            },
            "size": {
              "description": "およその大きさ [x, y, z] m",
              "items": {
                "type": "number"
              },
              "maxItems": 3,
              "minItems": 3,
              "type": "array"
            },
            "snow": {
              "maximum": 1,
              "minimum": 0,
              "type": "number"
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
      "description": "作品名 (project_list で確認)",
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
        "alpha_mode": {
          "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
          "enum": [
            "opaque",
            "mask",
            "blend"
          ]
        },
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
        "clearcoat": {
          "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        },
        "clearcoat_roughness": {
          "maximum": 1,
          "minimum": 0,
          "type": "number"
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
      "description": "親の配置 ID",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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

作品の中 (ふつうは imports/) に置いた .glb / .blend を取り込む。作品の外は読めない。.blend は埋め込みスクリプトを実行せずに Blender で変換する処理になる

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "指定すると、そのモデルの新しい版になる",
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
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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

Blender を起動して部品を組み合わせたモデルを作り (箱などの基本の形と、断面をつないだ滑らかな曲面 loft)、原本 (.blend) と表示用 (GLB) を界に登録する処理。新しく作るときは name と parts、既存モデルの修正版は asset_id と edits (部品を足すなら parts も) を渡す。元の版は残る。新しいモデルは原点を基準に置かれるので、並べるときは node_update で動かす。wait_seconds で完了を待つか、job_status で確認する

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
              "alpha_mode": {
                "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
                "enum": [
                  "opaque",
                  "mask",
                  "blend"
                ]
              },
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
              "clearcoat": {
                "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              },
              "clearcoat_roughness": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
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
              "alpha_mode": {
                "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
                "enum": [
                  "opaque",
                  "mask",
                  "blend"
                ]
              },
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
              "clearcoat": {
                "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              },
              "clearcoat_roughness": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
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
      "description": "作品名 (project_list で確認)",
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

SolidCraft (CAD) で、blender_generate と同じ parts から厳密なソリッドを作り、原本 (.sc)・STEP・表示用 GLB を界に登録する処理。寸法精度の要る機械部品や、同じ形を Blender と比べたいときに使う。楕円の球・円柱、球・ドーナツの角の丸め、滑らかな曲面 (loft) は作れない。segments (bevel の中も) は使わない。新しく作るときは name と parts を渡す。部品ごとの修正 (edits) はできないので、既存モデルを直すときは asset_id と、作り直す parts の全部を渡す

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
              "alpha_mode": {
                "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
                "enum": [
                  "opaque",
                  "mask",
                  "blend"
                ]
              },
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
              "clearcoat": {
                "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
                "maximum": 1,
                "minimum": 0,
                "type": "number"
              },
              "clearcoat_roughness": {
                "maximum": 1,
                "minimum": 0,
                "type": "number"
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
      "description": "作品名 (project_list で確認)",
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

版を Blender の Cycles で描く処理。画像は derived/ に置く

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
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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

1 つの版のまわりの気流を GPU で解き、抵抗と上下の力、空気の速さの断面図を返す処理。形どうしを比べるための値で、実物の値ではない (流線形では抵抗が大きめに出る)。比べるときは front・ground・cells をそろえる。作品は変えない。車 1 台で 1〜3 分かかるので、job_status で待つ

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
      "description": "作品名 (project_list で確認)",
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

処理の状態・進み具合・結果・失敗の理由。job_id が無ければ新しい順の一覧 (読み取りのみ)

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
      "description": "作品名 (project_list で確認)",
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

待機中・実行中の処理を止める。界が起動したプロセスだけが止まる

```json
{
  "additionalProperties": false,
  "properties": {
    "job_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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

失敗・中止・中断した処理を同じ内容でやり直す。新しい処理になる

```json
{
  "additionalProperties": false,
  "properties": {
    "job_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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

モデルの版の一覧。取り消した版も残っている (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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

版の由来・パラメーター・検証結果・部品。界が今測り直した値も返す (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "作品名 (project_list で確認)",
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

2 つの版の寸法・面積・体積・材質の差 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "a": {
      "description": "版 ID",
      "type": "string"
    },
    "b": {
      "description": "版 ID",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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

表示に使う版を切り替える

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
      "description": "作品名 (project_list で確認)",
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

## preview_views

保存した版を同じ縮尺で正投影し、左上から正面・右、上・斜めの 2 × 2 に並べた PNG と、寸法・検査状態を返す。作品内の derived に 1 枚保存

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "revision_id": {
      "description": "保存した版の ID",
      "type": "string"
    },
    "side": {
      "description": "1 枠の辺 (px)。既定 512",
      "maximum": 1024,
      "minimum": 128,
      "type": "integer"
    },
    "wireframe": {
      "type": "boolean"
    }
  },
  "required": [
    "project",
    "revision_id"
  ],
  "type": "object"
}
```

## preview_capture

界のエンジンでシーン、または 1 つの版を描いた画像を返す。path は作品のフォルダからの相対パス (読み取りのみ)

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
      "description": "作品名 (project_list で確認)",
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

スマホ (iPhone) で見るレビュー用の HTML を 1 つ書き出す。指で回せる 3D、Cycles で全周を撮った画像、2 つの版の比較、寸法、コメント欄が入る。書き出すだけで送信はしない。人に頼まれたら、この処理の id を review_share に渡して届ける。未設定なら、path のファイルを非公開の場所 (非公開のアーティファクトなど) に置いて https のリンクを渡す。原本と依頼文は入らない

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
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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
      "description": "作品名 (project_list で確認)",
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
      "description": "完了した review_export の処理の id",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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

## shelf_send

人が PC の画面で決めた決定版を、スマホの棚へ送る。job_id は、その版を先頭にした、完了した review_export の処理の id。人に頼まれたときだけ使う。決定版を決める・外す・棚から外すことは人だけができ、ツールは無い。決定版は scene_inspect の finals で分かる。送信が許可されていなければ not_allowed、決定版でなければ not_final

```json
{
  "additionalProperties": false,
  "properties": {
    "job_id": {
      "description": "完了した review_export の処理の id",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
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

スマホの棚にある決定版 (shelf) と、預かり先にあるレビュー (リンク・期限・状態)、登録済みの端末、まだ受け取っていない返事の数 (読み取りのみ)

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

スマホから送られた返事を受け取り、対象の版がある作品に残す。作品は変わらない。受け取れなかったものは waiting に理由が出る

```json
{
  "additionalProperties": false,
  "properties": {},
  "required": [],
  "type": "object"
}
```

## mesh_detail

保存した版の表面に鱗・瓦・石・草を重ねる別モデルを作る。上限 2 万個。元の形は含まない。世界では元の配置を親にして置く

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "scene_inspect で見た generation。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "name": {
      "description": "追加モデルの名前",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "prompt": {
      "description": "制作の意図・根拠を残す",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "revision_id": {
      "description": "詳細化する元の保存版",
      "type": "string"
    },
    "rule": {
      "additionalProperties": false,
      "properties": {
        "bounds_m": {
          "items": {
            "description": "局所座標での最小 xyz、最大 xyz の順に指定 (m)",
            "items": {
              "type": "number"
            },
            "maxItems": 3,
            "minItems": 3,
            "type": "array"
          },
          "maxItems": 2,
          "minItems": 2,
          "type": "array"
        },
        "color": {
          "description": "追加部分の線形 RGB 0〜1。省略すると草は緑、他は元の材質の色係数",
          "items": {
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "direction": {
          "description": "モデルの局所座標での先端の向き。既定 [0,0,-1]。石や瓦を下に向けるには [0,-1,0]",
          "items": {
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "kind": {
          "description": "鱗・瓦・石積み・草",
          "enum": [
            "scale",
            "tile",
            "stone",
            "grass"
          ]
        },
        "material": {
          "description": "元の材質名。完全一致",
          "type": "string"
        },
        "min_dot": {
          "description": "向きの内積の下限。既定 0.5",
          "maximum": 1,
          "minimum": -1,
          "type": "number"
        },
        "normal": {
          "description": "この方向を向いた面だけを選ぶ。例えば上向き [0,1,0]",
          "items": {
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "part": {
          "description": "元の部品名か物体名。revision_inspect で確認",
          "type": "string"
        },
        "quality": {
          "description": "同じ根元で代理形状・プレビュー（既定）・詳細形状を選ぶ",
          "enum": [
            "proxy",
            "preview",
            "film"
          ]
        },
        "seed": {
          "description": "乱数の種。既定 0",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "spacing_m": {
          "description": "基準の幅 (m)。石の段の高さはその半分",
          "maximum": 100,
          "minimum": 0.002,
          "type": "number"
        },
        "variation": {
          "description": "色・表面のばらつき。既定 0.5",
          "maximum": 1,
          "minimum": 0,
          "type": "number"
        }
      },
      "required": [
        "kind",
        "spacing_m"
      ],
      "type": "object"
    }
  },
  "required": [
    "project",
    "name",
    "revision_id",
    "rule"
  ],
  "type": "object"
}
```

## world_window_plan

通信せずに窓の対象を固定。本人が指定した端末と視点だけを指定し、本人に ticket と照合用の target を提示。scope は PC 内に留める。本人がその端末で内容を確認して依頼するまで送れない (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "camera_ids": {
      "items": {
        "description": "本人が指定したカメラ ID",
        "type": "string"
      },
      "maxItems": 8,
      "minItems": 1,
      "type": "array",
      "uniqueItems": true
    },
    "device_id": {
      "description": "本人の受信端末 ID",
      "pattern": "^dev_[0-9a-f]{32}$",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation",
    "camera_ids",
    "device_id"
  ],
  "type": "object"
}
```

## world_window_send

本人が明示依頼し、指定端末で確認して発行した未使用の番号がある場合に限り、その端末に指定した窓だけを送る。PC の AI 送信許可も必要。代理操作・独断の送信・再送は禁止。棚や他端末への追加、原本・動画送信は不可

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "camera_ids": {
      "items": {
        "description": "本人が指定したカメラ ID",
        "type": "string"
      },
      "maxItems": 8,
      "minItems": 1,
      "type": "array",
      "uniqueItems": true
    },
    "device_id": {
      "description": "本人の受信端末 ID",
      "pattern": "^dev_[0-9a-f]{32}$",
      "type": "string"
    },
    "grant_id": {
      "description": "本人の端末で発行した一回の依頼番号",
      "pattern": "^win_[0-9a-f]{32}$",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "ticket": {
      "description": "world_window_plan の依頼文そのまま",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation",
    "camera_ids",
    "device_id",
    "ticket",
    "grant_id"
  ],
  "type": "object"
}
```

## world_create

作品の中に、新しい世界 (モデルを並べ、地形・空・光・カメラを持つシーン) を作る。造形のモデルと履歴は変わらない

```json
{
  "additionalProperties": false,
  "properties": {
    "name": {
      "description": "世界の名前",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    }
  },
  "required": [
    "project",
    "name"
  ],
  "type": "object"
}
```

## world_list

作品の中の世界の一覧 (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project"
  ],
  "type": "object"
}
```

## world_inspect

世界の配置・固定している版・地面との隙間・地形・道路・散布・光・カメラと、編集に必要な generation。設定済みなら weather・usage・impacts・bodies と、include_keyframes で動きのキーも返す (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "include_keyframes": {
      "description": "動きのキーを motions に ID ごとに返す。動きを直す前に読む",
      "type": "boolean"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id"
  ],
  "type": "object"
}
```

## world_contact

選んだ固定版の配置と指定平面（既定は水平）を動画のコマごとに検査。最低点が面の上下1 mm以内なら接触。drift_m は同一頂点の連続接触中の最大面内変位、測れなければ null。時刻は秒。地形と子部品を含まない (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "end": {
      "description": "終了秒",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "fps": {
      "enum": [
        24,
        30,
        60
      ]
    },
    "node_id": {
      "description": "対象の配置",
      "type": "string"
    },
    "plane_y_m": {
      "description": "原点での面の高さ m",
      "maximum": 10000.0,
      "minimum": -10000.0,
      "type": "number"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "slope_x": {
      "description": "X の勾配。25% は 0.25。既定0",
      "maximum": 2.0,
      "minimum": -2.0,
      "type": "number"
    },
    "slope_z": {
      "description": "Z の勾配。既定0",
      "maximum": 2.0,
      "minimum": -2.0,
      "type": "number"
    },
    "start": {
      "description": "開始秒",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "trace": {
      "description": "時刻・隙間・最下点・最大変位の列。跡のある地形内では最下点と変形格子の鉛直差 surface_gap_y_m も返す。600コマまで",
      "type": "boolean"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation",
    "node_id",
    "start",
    "end",
    "fps",
    "plane_y_m"
  ],
  "type": "object"
}
```

## world_clips

取り込んだ GLB の版から LINEAR のローカル回転を探す。preview で別の部位に試算。同じ引数と返された世代で world_edit の apply_clip に渡す。スキンや位置は移さない (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "preview": {
      "additionalProperties": false,
      "properties": {
        "animation": {
          "description": "アニメーション番号",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "axis_deg": {
          "items": {
            "description": "XYZ 軸の合わせ方、度",
            "maximum": 360.0,
            "minimum": -360.0,
            "type": "number"
          },
          "maxItems": 3,
          "minItems": 3,
          "type": "array"
        },
        "node_id": {
          "description": "適用先の配置 ID",
          "type": "string"
        },
        "overlay": {
          "description": "既存のキーに重ねる場合だけ true",
          "type": "boolean"
        },
        "repeats": {
          "description": "閉じた列の繰り返し回数",
          "maximum": 120,
          "minimum": 1,
          "type": "integer"
        },
        "revision_id": {
          "description": "元の GLB の版 ID",
          "type": "string"
        },
        "seconds": {
          "description": "全体の長さ",
          "maximum": 3600.0,
          "minimum": 0.1,
          "type": "number"
        },
        "source_node": {
          "description": "元のノード番号",
          "maximum": 4294967295,
          "minimum": 0,
          "type": "integer"
        },
        "start": {
          "description": "開始秒",
          "maximum": 86400.0,
          "minimum": 0.0,
          "type": "number"
        }
      },
      "required": [
        "node_id",
        "revision_id",
        "animation",
        "source_node",
        "seconds"
      ],
      "type": "object"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "revision_id": {
      "description": "元の GLB の版 ID",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "revision_id"
  ],
  "type": "object"
}
```

## world_motion

部位の動きと転用元を探す。preview で変更後の区間を試算。返った世代で world_edit の apply_motion に同じ指定を渡す。複数操作は順に適用する (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "preview": {
      "additionalProperties": false,
      "properties": {
        "clip": {
          "description": "羽ばたき・尾振り・風揺れ・別の部位から相対回転を転用",
          "enum": [
            "flap",
            "sweep",
            "sway",
            "reuse"
          ]
        },
        "cycles": {
          "description": "回数。reuse では省略",
          "maximum": 120,
          "minimum": 1,
          "type": "integer"
        },
        "degrees": {
          "description": "角度。負で反転、0 不可。reuse では省略",
          "maximum": 120.0,
          "minimum": -120.0,
          "type": "number"
        },
        "node_id": {
          "description": "配置の ID",
          "type": "string"
        },
        "overlay": {
          "description": "既存の動きに重ねる場合だけ true。隣接区間の補間も変わりうる",
          "type": "boolean"
        },
        "seconds": {
          "description": "全体の秒数",
          "maximum": 3600.0,
          "minimum": 0.1,
          "type": "number"
        },
        "source_id": {
          "description": "reuse のときだけ。元の配置 ID。ローカル軸が合うことを確認する",
          "type": "string"
        },
        "start": {
          "description": "開始秒",
          "maximum": 86400.0,
          "minimum": 0.0,
          "type": "number"
        }
      },
      "required": [
        "node_id",
        "clip",
        "seconds"
      ],
      "type": "object"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id"
  ],
  "type": "object"
}
```

## world_edit

世界を直す。操作の列をまとめて適用し、1 つでも失敗すれば何も変わらない。列全体が 1 回の取り消しで戻る。結果の ids は、操作ごとの対象の ID

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "label": {
      "description": "履歴に残す説明",
      "type": "string"
    },
    "operations": {
      "description": "上から順に適用する。1 つでも失敗すれば、何も変わらない",
      "items": {
        "oneOf": [
          {
            "additionalProperties": false,
            "properties": {
              "name": {
                "description": "世界の名前",
                "type": "string"
              },
              "op": {
                "const": "rename"
              }
            },
            "required": [
              "op",
              "name"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "asset_id": {
                "description": "置くモデル",
                "type": "string"
              },
              "location": {
                "description": "m。snap を使うなら y は地面からの高さ",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "name": {
                "description": "",
                "type": "string"
              },
              "op": {
                "const": "place"
              },
              "parent": {
                "description": "まとまりの配置 ID",
                "type": "string"
              },
              "revision_id": {
                "description": "固定する版。省くと、造形でいま使っている版",
                "type": "string"
              },
              "rotation_deg": {
                "description": "内在的 XYZ。度",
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
              "snap": {
                "description": "ground = 一番低い所を地面に合わせる。align = さらに地面の傾きに合わせる",
                "enum": [
                  "ground",
                  "align"
                ]
              }
            },
            "required": [
              "op",
              "asset_id"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "children": {
                "items": {
                  "type": "string"
                },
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
              "name": {
                "description": "",
                "type": "string"
              },
              "op": {
                "const": "group"
              }
            },
            "required": [
              "op",
              "name"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "clear_parent": {
                "type": "boolean"
              },
              "keyframes": {
                "items": {
                  "additionalProperties": false,
                  "properties": {
                    "ease": {
                      "description": "次のキーまでの進み方。既定は linear。smooth は滑らかな出入りで、続く smooth の間では止まらない。smooth_stop は、このキーでいったん止まってから滑らかに出る",
                      "enum": [
                        "linear",
                        "smooth",
                        "smooth_stop"
                      ]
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
                "description": "m。snap を使うなら y は地面からの高さ",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "materials": {
                "description": "名前の合う材質だけを差し替える。全体を置き換え、空なら元に戻す",
                "items": {
                  "additionalProperties": false,
                  "description": "metallic-roughness の材質。色は線形 RGBA 0〜1",
                  "properties": {
                    "alpha_mode": {
                      "description": "base_color の 4 つ目の使い方。世界の表示だけに効く。blend は屈折しない",
                      "enum": [
                        "opaque",
                        "mask",
                        "blend"
                      ]
                    },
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
                    "clearcoat": {
                      "description": "塗装の上の透明な層。世界の表示と Cycles に効く",
                      "maximum": 1,
                      "minimum": 0,
                      "type": "number"
                    },
                    "clearcoat_roughness": {
                      "maximum": 1,
                      "minimum": 0,
                      "type": "number"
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
                "maxItems": 256,
                "type": "array"
              },
              "name": {
                "description": "",
                "type": "string"
              },
              "node_id": {
                "description": "",
                "type": "string"
              },
              "op": {
                "const": "update"
              },
              "parent": {
                "description": "まとまりの配置 ID",
                "type": "string"
              },
              "revision_id": {
                "description": "置いたモデルの版を替える",
                "type": "string"
              },
              "rotation_deg": {
                "description": "内在的 XYZ。度",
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
              "snap": {
                "description": "ground = 一番低い所を地面に合わせる。align = さらに地面の傾きに合わせる",
                "enum": [
                  "ground",
                  "align"
                ]
              },
              "visible": {
                "type": "boolean"
              }
            },
            "required": [
              "op",
              "node_id"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "node_id": {
                "description": "",
                "type": "string"
              },
              "offset": {
                "description": "m",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "op": {
                "const": "duplicate"
              }
            },
            "required": [
              "op",
              "node_id"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "id": {
                "description": "配置・道路・散布・ライト・カメラの ID。モデルと履歴は消えない",
                "type": "string"
              },
              "op": {
                "const": "remove"
              }
            },
            "required": [
              "op",
              "id"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "op": {
                "const": "set_terrain"
              },
              "terrain": {
                "additionalProperties": false,
                "properties": {
                  "cells": {
                    "description": "1 辺の区切り。偶数。既定 512",
                    "maximum": 1024,
                    "minimum": 16,
                    "type": "integer"
                  },
                  "focus": {
                    "description": "中心の細かさ。1 で等間隔、小さいほど中心に集める。既定 0.15",
                    "maximum": 1.0,
                    "minimum": 0.05,
                    "type": "number"
                  },
                  "generator": {
                    "description": "計算の版。既定1。平地・斜面で2は外側にも粒の法線を使用",
                    "maximum": 2,
                    "minimum": 1,
                    "type": "integer"
                  },
                  "relief": {
                    "oneOf": [
                      {
                        "additionalProperties": false,
                        "properties": {
                          "kind": {
                            "const": "flat"
                          }
                        },
                        "required": [
                          "kind"
                        ],
                        "type": "object"
                      },
                      {
                        "additionalProperties": false,
                        "properties": {
                          "direction_deg": {
                            "description": "登る向き。0 が +Z、90 が +X",
                            "maximum": 360.0,
                            "minimum": -360.0,
                            "type": "number"
                          },
                          "grade_percent": {
                            "description": "勾配 %",
                            "maximum": 200.0,
                            "minimum": -200.0,
                            "type": "number"
                          },
                          "kind": {
                            "const": "slope"
                          }
                        },
                        "required": [
                          "kind",
                          "grade_percent",
                          "direction_deg"
                        ],
                        "type": "object"
                      },
                      {
                        "additionalProperties": false,
                        "properties": {
                          "feature_m": {
                            "description": "山 1 つの広さ",
                            "maximum": 20000.0,
                            "minimum": 10.0,
                            "type": "number"
                          },
                          "height_m": {
                            "description": "山の高さの目安",
                            "maximum": 6000.0,
                            "minimum": 0.0,
                            "type": "number"
                          },
                          "kind": {
                            "const": "mountains"
                          },
                          "rolling_m": {
                            "description": "谷の中のなだらかな起伏",
                            "maximum": 200.0,
                            "minimum": 0.0,
                            "type": "number"
                          },
                          "valley_m": {
                            "description": "道から山の裾まで",
                            "maximum": 10000.0,
                            "minimum": 0.0,
                            "type": "number"
                          }
                        },
                        "required": [
                          "kind",
                          "height_m",
                          "feature_m",
                          "valley_m",
                          "rolling_m"
                        ],
                        "type": "object"
                      },
                      {
                        "additionalProperties": false,
                        "properties": {
                          "high_m": {
                            "type": "number"
                          },
                          "kind": {
                            "const": "height_map"
                          },
                          "low_m": {
                            "type": "number"
                          },
                          "resource": {
                            "description": "world_resource_import が返した名前",
                            "type": "string"
                          }
                        },
                        "required": [
                          "kind",
                          "resource",
                          "low_m",
                          "high_m"
                        ],
                        "type": "object"
                      }
                    ]
                  },
                  "seed": {
                    "minimum": 0,
                    "type": "integer"
                  },
                  "size_m": {
                    "description": "1 辺 m。中心は原点",
                    "maximum": 20000.0,
                    "minimum": 10.0,
                    "type": "number"
                  },
                  "surface": {
                    "additionalProperties": false,
                    "properties": {
                      "rock": {
                        "description": "線形 RGB",
                        "items": {
                          "maximum": 1,
                          "minimum": 0,
                          "type": "number"
                        },
                        "maxItems": 3,
                        "minItems": 3,
                        "type": "array"
                      },
                      "rock_slope_deg": {
                        "description": "岩が出始める傾き",
                        "maximum": 90.0,
                        "minimum": 0.0,
                        "type": "number"
                      },
                      "snow": {
                        "description": "雪の量",
                        "maximum": 1.0,
                        "minimum": 0.0,
                        "type": "number"
                      },
                      "snow_color": {
                        "description": "線形 RGB",
                        "items": {
                          "maximum": 1,
                          "minimum": 0,
                          "type": "number"
                        },
                        "maxItems": 3,
                        "minItems": 3,
                        "type": "array"
                      },
                      "snow_line_m": {
                        "description": "これより高いと雪が増える",
                        "type": "number"
                      },
                      "soil": {
                        "description": "線形 RGB",
                        "items": {
                          "maximum": 1,
                          "minimum": 0,
                          "type": "number"
                        },
                        "maxItems": 3,
                        "minItems": 3,
                        "type": "array"
                      }
                    },
                    "required": [],
                    "type": "object"
                  }
                },
                "required": [
                  "size_m",
                  "relief"
                ],
                "type": "object"
              }
            },
            "required": [
              "op",
              "terrain"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "op": {
                "const": "clear_terrain"
              }
            },
            "required": [
              "op"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "id": {
                "description": "直すときだけ",
                "type": "string"
              },
              "name": {
                "description": "",
                "type": "string"
              },
              "op": {
                "const": "set_road"
              },
              "road": {
                "additionalProperties": false,
                "properties": {
                  "markings": {
                    "description": "白線",
                    "type": "boolean"
                  },
                  "points": {
                    "description": "中心線が通る点",
                    "items": {
                      "description": "[x, z] m",
                      "items": {
                        "type": "number"
                      },
                      "maxItems": 2,
                      "minItems": 2,
                      "type": "array"
                    },
                    "maxItems": 200,
                    "minItems": 2,
                    "type": "array"
                  },
                  "shoulder_m": {
                    "description": "元の地形に戻るまで。既定 12",
                    "maximum": 200.0,
                    "minimum": 0.5,
                    "type": "number"
                  },
                  "snow": {
                    "description": "残る雪",
                    "maximum": 1.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "width_m": {
                    "description": "既定 7",
                    "maximum": 60.0,
                    "minimum": 1.0,
                    "type": "number"
                  }
                },
                "required": [
                  "points"
                ],
                "type": "object"
              }
            },
            "required": [
              "op",
              "name",
              "road"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "asset_id": {
                "description": "",
                "type": "string"
              },
              "id": {
                "description": "直すときだけ",
                "type": "string"
              },
              "name": {
                "description": "",
                "type": "string"
              },
              "op": {
                "const": "set_scatter"
              },
              "revision_id": {
                "description": "省くと、新しい散布ではいまの版、直すときは固定済みの版",
                "type": "string"
              },
              "rules": {
                "additionalProperties": false,
                "properties": {
                  "align": {
                    "description": "0 で真上、1 で斜面に垂直",
                    "maximum": 1.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "along_road": {
                    "additionalProperties": false,
                    "properties": {
                      "offset_m": {
                        "description": "舗装の端から外へ",
                        "maximum": 100.0,
                        "minimum": -100.0,
                        "type": "number"
                      },
                      "road": {
                        "description": "道路の番号 (0 から)",
                        "maximum": 15,
                        "minimum": 0,
                        "type": "integer"
                      },
                      "side": {
                        "enum": [
                          "left",
                          "right",
                          "both"
                        ]
                      }
                    },
                    "required": [
                      "offset_m",
                      "side"
                    ],
                    "type": "object"
                  },
                  "center": {
                    "description": "[x, z] m",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 2,
                    "minItems": 2,
                    "type": "array"
                  },
                  "clump": {
                    "description": "0 で一様、1 で群れになる",
                    "maximum": 1.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "height_m": {
                    "description": "置く標高の範囲",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 2,
                    "minItems": 2,
                    "type": "array"
                  },
                  "max_count": {
                    "description": "既定 5000",
                    "maximum": 20000,
                    "minimum": 1,
                    "type": "integer"
                  },
                  "road_distance_m": {
                    "description": "舗装の端からの距離の範囲。既定 [3, 100000]",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 2,
                    "minItems": 2,
                    "type": "array"
                  },
                  "scale": {
                    "description": "拡大率の範囲。既定 [0.8, 1.2]",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 2,
                    "minItems": 2,
                    "type": "array"
                  },
                  "seed": {
                    "minimum": 0,
                    "type": "integer"
                  },
                  "sink_m": {
                    "description": "埋める深さ",
                    "maximum": 100.0,
                    "minimum": -100.0,
                    "type": "number"
                  },
                  "size": {
                    "description": "[x, z] の広さ m",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 2,
                    "minItems": 2,
                    "type": "array"
                  },
                  "slope_deg": {
                    "description": "置く傾きの範囲。既定 [0, 35]",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 2,
                    "minItems": 2,
                    "type": "array"
                  },
                  "spacing_m": {
                    "description": "隣との最短の間隔",
                    "maximum": 1000.0,
                    "minimum": 0.05,
                    "type": "number"
                  }
                },
                "required": [
                  "size",
                  "spacing_m"
                ],
                "type": "object"
              },
              "visible": {
                "type": "boolean"
              }
            },
            "required": [
              "op",
              "name",
              "asset_id",
              "rules"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "environment": {
                "additionalProperties": false,
                "properties": {
                  "aerosol": {
                    "description": "塵の量。1 が澄んだ大気",
                    "maximum": 20.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "altitude_m": {
                    "description": "標高",
                    "maximum": 8000.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "exposure_ev": {
                    "description": "2 の累乗の露出。昼の空の下で 1 前後",
                    "maximum": 24.0,
                    "minimum": -16.0,
                    "type": "number"
                  },
                  "ground_albedo": {
                    "description": "地平線の下の地面の反射率",
                    "items": {
                      "maximum": 1,
                      "minimum": 0,
                      "type": "number"
                    },
                    "maxItems": 3,
                    "minItems": 3,
                    "type": "array"
                  },
                  "haze": {
                    "anyOf": [
                      {
                        "additionalProperties": false,
                        "properties": {
                          "height_m": {
                            "description": "霞の高さ",
                            "maximum": 20000.0,
                            "minimum": 1.0,
                            "type": "number"
                          },
                          "visibility_km": {
                            "description": "見通せる距離",
                            "maximum": 1000.0,
                            "minimum": 0.05,
                            "type": "number"
                          }
                        },
                        "required": [
                          "visibility_km"
                        ],
                        "type": "object"
                      },
                      {
                        "type": "null"
                      }
                    ],
                    "description": "null で外す"
                  },
                  "hdri": {
                    "anyOf": [
                      {
                        "additionalProperties": false,
                        "properties": {
                          "intensity": {
                            "description": "",
                            "maximum": 1000.0,
                            "minimum": 0.0,
                            "type": "number"
                          },
                          "mode": {
                            "description": "lighting = 照明と反射に使う。backdrop = 背景に見えるだけ",
                            "enum": [
                              "lighting",
                              "backdrop"
                            ]
                          },
                          "resource": {
                            "description": "world_resource_import が返した名前",
                            "type": "string"
                          },
                          "rotation_deg": {
                            "type": "number"
                          }
                        },
                        "required": [
                          "resource",
                          "mode"
                        ],
                        "type": "object"
                      },
                      {
                        "type": "null"
                      }
                    ],
                    "description": "null で外す"
                  },
                  "sky_intensity": {
                    "description": "空の倍率",
                    "maximum": 1000.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "sun_azimuth_deg": {
                    "description": "0 が +Z (南)、90 が +X (東)",
                    "maximum": 360.0,
                    "minimum": -360.0,
                    "type": "number"
                  },
                  "sun_elevation_deg": {
                    "description": "太陽の高度",
                    "maximum": 90.0,
                    "minimum": -10.0,
                    "type": "number"
                  },
                  "sun_intensity": {
                    "description": "実際の太陽を 1 とする倍率",
                    "maximum": 1000.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "time": {
                    "anyOf": [
                      {
                        "additionalProperties": false,
                        "properties": {
                          "day_of_year": {
                            "description": "",
                            "maximum": 366,
                            "minimum": 1,
                            "type": "integer"
                          },
                          "hour": {
                            "description": "太陽時。12 が南中",
                            "maximum": 24.0,
                            "minimum": 0.0,
                            "type": "number"
                          },
                          "latitude_deg": {
                            "description": "",
                            "maximum": 90.0,
                            "minimum": -90.0,
                            "type": "number"
                          }
                        },
                        "required": [
                          "latitude_deg",
                          "day_of_year",
                          "hour"
                        ],
                        "type": "object"
                      },
                      {
                        "type": "null"
                      }
                    ],
                    "description": "null で外す"
                  }
                },
                "required": [],
                "type": "object"
              },
              "op": {
                "const": "set_environment"
              }
            },
            "required": [
              "op",
              "environment"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "light": {
                "additionalProperties": false,
                "properties": {
                  "color": {
                    "description": "線形 RGB",
                    "items": {
                      "maximum": 1,
                      "minimum": 0,
                      "type": "number"
                    },
                    "maxItems": 3,
                    "minItems": 3,
                    "type": "array"
                  },
                  "cone_deg": {
                    "description": "スポットの全角",
                    "maximum": 179.0,
                    "minimum": 1.0,
                    "type": "number"
                  },
                  "direction": {
                    "description": "スポットの向き",
                    "items": {
                      "type": "number"
                    },
                    "maxItems": 3,
                    "minItems": 3,
                    "type": "array"
                  },
                  "id": {
                    "description": "直すときだけ",
                    "type": "string"
                  },
                  "kind": {
                    "enum": [
                      "point",
                      "spot"
                    ]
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
                  "name": {
                    "description": "",
                    "type": "string"
                  },
                  "power_w": {
                    "description": "放射束 W (Blender と同じ)。表示中で光を出す先頭 8 灯が影を落とす",
                    "maximum": 1000000000.0,
                    "minimum": 0.0,
                    "type": "number"
                  },
                  "visible": {
                    "type": "boolean"
                  }
                },
                "required": [
                  "name",
                  "kind",
                  "location",
                  "power_w"
                ],
                "type": "object"
              },
              "op": {
                "const": "set_light"
              }
            },
            "required": [
              "op",
              "light"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "exposure_ev": {
                "description": "省くと環境の露出",
                "maximum": 24.0,
                "minimum": -16.0,
                "type": "number"
              },
              "focal_length_mm": {
                "description": "既定 35",
                "maximum": 2000.0,
                "minimum": 1.0,
                "type": "number"
              },
              "id": {
                "description": "直すときだけ",
                "type": "string"
              },
              "keyframes": {
                "items": {
                  "additionalProperties": false,
                  "properties": {
                    "ease": {
                      "description": "次のキーまでの進み方。既定は linear。smooth は滑らかな出入りで、続く smooth の間では止まらない。smooth_stop は、このキーでいったん止まってから滑らかに出る",
                      "enum": [
                        "linear",
                        "smooth",
                        "smooth_stop"
                      ]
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
                    "look_at": {
                      "description": "見る点 m",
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
              "look_at": {
                "description": "見る点 m",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "name": {
                "description": "",
                "type": "string"
              },
              "near_m": {
                "description": "既定 0.1",
                "maximum": 100.0,
                "minimum": 0.001,
                "type": "number"
              },
              "op": {
                "const": "set_camera"
              },
              "rotation_deg": {
                "description": "度。向きは look_at でも指定できる",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "sensor_height_mm": {
                "description": "既定 24",
                "maximum": 200.0,
                "minimum": 1.0,
                "type": "number"
              }
            },
            "required": [
              "op",
              "name",
              "location"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "camera_id": {
                "description": "",
                "type": "string"
              },
              "op": {
                "const": "use_camera"
              }
            },
            "required": [
              "op",
              "camera_id"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "drag_kg_s": {
                "description": "線形抵抗 kg/s",
                "maximum": 100.0,
                "minimum": 0.0,
                "type": "number"
              },
              "friction": {
                "description": "摩擦係数",
                "maximum": 2.0,
                "minimum": 0.0,
                "type": "number"
              },
              "mass_kg": {
                "description": "質量 kg",
                "maximum": 10000.0,
                "minimum": 0.01,
                "type": "number"
              },
              "node_id": {
                "description": "親子とキーのない配置を地形上で並進。単独操作で時刻0から240Hz。回転固定",
                "type": "string"
              },
              "op": {
                "const": "simulate_body"
              },
              "particles": {
                "description": "最初の接触での飛散数",
                "maximum": 128,
                "minimum": 0,
                "type": "integer"
              },
              "preset": {
                "enum": [
                  "snow",
                  "powder",
                  "sand",
                  "soil"
                ]
              },
              "restitution": {
                "description": "反発係数",
                "maximum": 1.0,
                "minimum": 0.0,
                "type": "number"
              },
              "seconds": {
                "description": "秒",
                "maximum": 10.0,
                "minimum": 0.1,
                "type": "number"
              },
              "seed": {
                "description": "固定乱数",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "velocity_m_s": {
                "description": "初速 XYZ 各 ±100 m/s",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              }
            },
            "required": [
              "op",
              "node_id",
              "seconds",
              "velocity_m_s",
              "mass_kg",
              "drag_kg_s",
              "friction",
              "restitution",
              "particles",
              "seed",
              "preset"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "gravity_m_s2": {
                "description": "重力 m/s²",
                "maximum": 30.0,
                "minimum": 0.1,
                "type": "number"
              },
              "op": {
                "const": "set_weather"
              },
              "seed": {
                "description": "固定乱数",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "snowfall": {
                "description": "原点周辺の降雪。0で停止",
                "maximum": 256,
                "minimum": 0,
                "type": "integer"
              },
              "temperature_c": {
                "description": "気温 °C 記録のみ",
                "maximum": 100.0,
                "minimum": -100.0,
                "type": "number"
              },
              "wind_m_s": {
                "description": "世界風 XYZ 各 ±30 m/s",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              }
            },
            "required": [
              "op",
              "wind_m_s",
              "gravity_m_s2",
              "temperature_c",
              "snowfall",
              "seed"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "baked_light": {
                "description": "照明焼込済み",
                "type": "boolean"
              },
              "node_id": {
                "description": "配置 ID",
                "type": "string"
              },
              "op": {
                "const": "set_usage"
              },
              "partial": {
                "description": "未観測部分あり",
                "type": "boolean"
              },
              "role": {
                "description": "接触可・遠景・風揺れ専用",
                "enum": [
                  "solid",
                  "backdrop",
                  "foliage"
                ]
              }
            },
            "required": [
              "op",
              "node_id",
              "role",
              "partial",
              "baked_light"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "op": {
                "const": "clear_impacts"
              }
            },
            "required": [
              "op"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "depth_m": {
                "description": "押し込み m。0で変形なし",
                "maximum": 0.2,
                "minimum": 0.0,
                "type": "number"
              },
              "end": {
                "description": "終了秒",
                "maximum": 86400.0,
                "minimum": 0.0,
                "type": "number"
              },
              "fps": {
                "enum": [
                  24,
                  30,
                  60
                ]
              },
              "node_id": {
                "description": "対象の配置",
                "type": "string"
              },
              "op": {
                "const": "bake_contact"
              },
              "particles": {
                "description": "飛散数。跡と飛散には同じ傾きの地形が必要",
                "maximum": 128,
                "minimum": 0,
                "type": "integer"
              },
              "pin": {
                "description": "単独操作。接触区間を拘束しキーを置換。計測・ベイクは600コマまで",
                "type": "boolean"
              },
              "plane_y_m": {
                "description": "原点での面の高さ m",
                "maximum": 10000.0,
                "minimum": -10000.0,
                "type": "number"
              },
              "preset": {
                "enum": [
                  "snow",
                  "powder",
                  "sand",
                  "soil"
                ]
              },
              "radius_m": {
                "description": "跡の半径 m",
                "maximum": 2.0,
                "minimum": 0.02,
                "type": "number"
              },
              "seed": {
                "description": "固定乱数",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "slope_x": {
                "description": "X の勾配。25% は 0.25。既定0",
                "maximum": 2.0,
                "minimum": -2.0,
                "type": "number"
              },
              "slope_z": {
                "description": "Z の勾配。既定0",
                "maximum": 2.0,
                "minimum": -2.0,
                "type": "number"
              },
              "start": {
                "description": "開始秒",
                "maximum": 86400.0,
                "minimum": 0.0,
                "type": "number"
              },
              "wind_m_s": {
                "description": "世界風に足す局所風 各 ±30 m/s。既定0",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              }
            },
            "required": [
              "op",
              "node_id",
              "start",
              "end",
              "fps",
              "plane_y_m",
              "pin",
              "preset",
              "radius_m",
              "depth_m",
              "particles",
              "seed"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "animation": {
                "description": "アニメーション番号",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "axis_deg": {
                "items": {
                  "description": "XYZ 軸の合わせ方、度",
                  "maximum": 360.0,
                  "minimum": -360.0,
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "node_id": {
                "description": "適用先の配置 ID",
                "type": "string"
              },
              "op": {
                "const": "apply_clip"
              },
              "overlay": {
                "description": "既存のキーに重ねる場合だけ true",
                "type": "boolean"
              },
              "repeats": {
                "description": "閉じた列の繰り返し回数",
                "maximum": 120,
                "minimum": 1,
                "type": "integer"
              },
              "revision_id": {
                "description": "元の GLB の版 ID",
                "type": "string"
              },
              "seconds": {
                "description": "全体の長さ",
                "maximum": 3600.0,
                "minimum": 0.1,
                "type": "number"
              },
              "source_node": {
                "description": "元のノード番号",
                "maximum": 4294967295,
                "minimum": 0,
                "type": "integer"
              },
              "start": {
                "description": "開始秒",
                "maximum": 86400.0,
                "minimum": 0.0,
                "type": "number"
              }
            },
            "required": [
              "op",
              "node_id",
              "revision_id",
              "animation",
              "source_node",
              "seconds"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "clip": {
                "description": "羽ばたき・尾振り・風揺れ・別の部位から相対回転を転用",
                "enum": [
                  "flap",
                  "sweep",
                  "sway",
                  "reuse"
                ]
              },
              "cycles": {
                "description": "回数。reuse では省略",
                "maximum": 120,
                "minimum": 1,
                "type": "integer"
              },
              "degrees": {
                "description": "角度。負で反転、0 不可。reuse では省略",
                "maximum": 120.0,
                "minimum": -120.0,
                "type": "number"
              },
              "node_id": {
                "description": "配置の ID",
                "type": "string"
              },
              "op": {
                "const": "apply_motion"
              },
              "overlay": {
                "description": "既存の動きに重ねる場合だけ true。隣接区間の補間も変わりうる",
                "type": "boolean"
              },
              "seconds": {
                "description": "全体の秒数",
                "maximum": 3600.0,
                "minimum": 0.1,
                "type": "number"
              },
              "source_id": {
                "description": "reuse のときだけ。元の配置 ID。ローカル軸が合うことを確認する",
                "type": "string"
              },
              "start": {
                "description": "開始秒",
                "maximum": 86400.0,
                "minimum": 0.0,
                "type": "number"
              }
            },
            "required": [
              "op",
              "node_id",
              "clip",
              "seconds"
            ],
            "type": "object"
          },
          {
            "additionalProperties": false,
            "properties": {
              "amount": {
                "description": "dolly は進む m、orbit は度 (正なら真上から見て反時計回り)、truck は右へ m。負なら逆",
                "type": "number"
              },
              "camera_id": {
                "description": "",
                "type": "string"
              },
              "ease": {
                "description": "既定は smooth",
                "enum": [
                  "smooth",
                  "linear"
                ]
              },
              "kind": {
                "description": "寄る・回り込む・横に流す。直せるキーとして入り、重なる区間のキーを置き換える",
                "enum": [
                  "dolly",
                  "orbit",
                  "truck"
                ]
              },
              "look_at": {
                "description": "寄る先・回る中心 m。省くと、dolly は正面、orbit は画面の中央に見える物か地面",
                "items": {
                  "type": "number"
                },
                "maxItems": 3,
                "minItems": 3,
                "type": "array"
              },
              "op": {
                "const": "move_camera"
              },
              "seconds": {
                "description": "動きの長さ",
                "maximum": 3600.0,
                "minimum": 0.1,
                "type": "number"
              },
              "start": {
                "description": "始まる時刻 (秒)。既定 0",
                "maximum": 80000.0,
                "minimum": 0.0,
                "type": "number"
              }
            },
            "required": [
              "op",
              "camera_id",
              "kind",
              "amount",
              "seconds"
            ],
            "type": "object"
          }
        ]
      },
      "maxItems": 200,
      "minItems": 1,
      "type": "array"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation",
    "operations"
  ],
  "type": "object"
}
```

## world_undo

この世界の直前の編集を取り消す。ほかの世界と造形は変わらない

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation"
  ],
  "type": "object"
}
```

## world_redo

取り消したこの世界の編集をやり直す

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation"
  ],
  "type": "object"
}
```

## world_probe

地面の高さ・傾き・法線・乗っている道路を、指定した点で調べる (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "points": {
      "items": {
        "description": "[x, z] m",
        "items": {
          "type": "number"
        },
        "maxItems": 2,
        "minItems": 2,
        "type": "array"
      },
      "maxItems": 1000,
      "minItems": 1,
      "type": "array"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "points"
  ],
  "type": "object"
}
```

## world_capture

界のレンダラーで世界を描いた画像を返す。camera_id が無ければ使用中のカメラ。eye と look_at で、カメラを置かずに見ることもできる (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "camera_id": {
      "description": "",
      "type": "string"
    },
    "eye": {
      "description": "見る位置 m",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "height": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "look_at": {
      "description": "見る点 m",
      "items": {
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "quality": {
      "enum": [
        "draft",
        "standard",
        "high"
      ]
    },
    "time": {
      "description": "動きの時刻 (秒)",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "width": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id"
  ],
  "type": "object"
}
```

## world_plan_shot

world_inspect で見たカメラと世界の一点で構図を試算。寄りや別角度の候補を横縦画角・画枠内の位置・ぼけ径で選ぶ。遮蔽は world_capture の絵で確認。ピント送りは time ごとの結果 lens を同じ版・カメラ・時刻・サイズの world_render に渡す。シャッターは計画のみ (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "camera_id": {
      "description": "撮影カメラ ID",
      "type": "string"
    },
    "fps": {
      "enum": [
        24,
        30,
        60
      ]
    },
    "height": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "lens": {
      "additionalProperties": false,
      "properties": {
        "aperture_blades": {
          "description": "絞り羽根の枚数。0 または省略で円形",
          "enum": [
            0,
            3,
            4,
            5,
            6,
            7,
            8,
            9,
            10,
            11,
            12,
            13,
            14,
            15,
            16
          ],
          "type": "integer"
        },
        "f_stop": {
          "description": "絞り値。小さいほどぼけが強い",
          "maximum": 64.0,
          "minimum": 0.5,
          "type": "number"
        },
        "focus_distance_m": {
          "description": "光軸に沿った合焦距離 m。近面と焦点距離より遠く",
          "maximum": 100000.0,
          "minimum": 0.001,
          "type": "number"
        }
      },
      "required": [
        "f_stop",
        "focus_distance_m"
      ],
      "type": "object"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "rack": {
      "additionalProperties": false,
      "properties": {
        "end": {
          "description": "終了秒",
          "maximum": 86400.0,
          "minimum": 0.0,
          "type": "number"
        },
        "start": {
          "description": "開始秒。time 必須",
          "maximum": 86400.0,
          "minimum": 0.0,
          "type": "number"
        },
        "to_m": {
          "description": "送り先の合焦距離 m",
          "maximum": 100000.0,
          "minimum": 0.001,
          "type": "number"
        }
      },
      "required": [
        "start",
        "end",
        "to_m"
      ],
      "type": "object"
    },
    "shutter_deg": {
      "description": "シャッター角。180度で1コマの半分",
      "maximum": 360.0,
      "minimum": 1.0,
      "type": "number"
    },
    "target_m": {
      "items": {
        "description": "世界座標 XYZ m",
        "maximum": 100000.0,
        "minimum": -100000.0,
        "type": "number"
      },
      "maxItems": 3,
      "minItems": 3,
      "type": "array"
    },
    "time": {
      "description": "動きの時刻 (秒)",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "width": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation",
    "camera_id",
    "width",
    "height",
    "lens",
    "target_m",
    "fps",
    "shutter_deg"
  ],
  "type": "object"
}
```

## world_render

世界を Blender の Cycles で描く。lens 指定時はカメラの焦点距離とセンサー高を使い、被写界深度を付けた PNG 1 枚を exports/ へ。絞りと露出は独立。霞は未対応。省略時は界と同条件で比べて 2 枚を derived/ へ置く。時刻を変えて連続撮影する時は毎回同じ base_generation と camera_id を指定

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "camera_id": {
      "description": "省くと使用中のカメラ",
      "type": "string"
    },
    "cpu": {
      "description": "Cycles を CPU で動かす。省略時は GPU 優先。比較時の界の描画には GPU が要る",
      "type": "boolean"
    },
    "height": {
      "description": "px",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "lens": {
      "additionalProperties": false,
      "properties": {
        "aperture_blades": {
          "description": "絞り羽根の枚数。0 または省略で円形",
          "enum": [
            0,
            3,
            4,
            5,
            6,
            7,
            8,
            9,
            10,
            11,
            12,
            13,
            14,
            15,
            16
          ],
          "type": "integer"
        },
        "f_stop": {
          "description": "絞り値。小さいほどぼけが強い",
          "maximum": 64.0,
          "minimum": 0.5,
          "type": "number"
        },
        "focus_distance_m": {
          "description": "光軸に沿った合焦距離 m。近面と焦点距離より遠く",
          "maximum": 100000.0,
          "minimum": 0.001,
          "type": "number"
        }
      },
      "required": [
        "f_stop",
        "focus_distance_m"
      ],
      "type": "object"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "samples": {
      "description": "既定 128",
      "maximum": 4096,
      "minimum": 1,
      "type": "integer"
    },
    "time": {
      "description": "動きの時刻 (秒)",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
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
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id"
  ],
  "type": "object"
}
```

## world_movie

動く世界を、1 本の動画 (MP4) にして exports/ へ書く処理。界のレンダラーで 1 枚ずつ描き、Blender の中の変換でまとめる。Blender が無ければ連番の画像を残す。頼んだときの世界の版を描き、後の編集は入らない。5 秒の 1080p で 20〜30 秒かかるので、job_status で待つ。結果に、枚数・長さ・SHA-256・世界の世代が入る

```json
{
  "additionalProperties": false,
  "properties": {
    "camera_id": {
      "description": "省くと使用中のカメラ",
      "type": "string"
    },
    "end": {
      "description": "終わり (秒)。省くと動きの終わり。枚数は (終わり − 始まり) × fps で、3,600 枚まで",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "fps": {
      "description": "既定 30",
      "enum": [
        24,
        30,
        60
      ]
    },
    "height": {
      "description": "偶数。既定 1080",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "quality": {
      "description": "描く細かさと、動画の圧縮の弱さ",
      "enum": [
        "draft",
        "standard",
        "high"
      ]
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "start": {
      "description": "始まり (秒)。既定 0",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "wait_seconds": {
      "description": "完了を待つ秒数。過ぎたら途中の状態を返す",
      "maximum": 50,
      "minimum": 0,
      "type": "integer"
    },
    "width": {
      "description": "偶数。既定 1920",
      "maximum": 4096,
      "minimum": 64,
      "type": "integer"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id"
  ],
  "type": "object"
}
```

## world_unreal_export

Unreal 用に世代を固定し GLB と台帳を新規出力。動的効果は time を指定した1コマの変形と粒だけ。効果のない sequence はカメラと動く配置を毎コマ記録。Editor の起動・送信はしない。transfer_id は検査に使う

```json
{
  "additionalProperties": false,
  "properties": {
    "base_generation": {
      "description": "world_inspect で見た、この世界の generation (造形の generation とは別)。違えば conflict になる",
      "minimum": 0,
      "type": "integer"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "sequence": {
      "additionalProperties": false,
      "properties": {
        "camera_id": {
          "description": "Sequencer の撮影カメラ",
          "type": "string"
        },
        "end": {
          "description": "終了秒",
          "maximum": 86400.0,
          "minimum": 0.0,
          "type": "number"
        },
        "fps": {
          "enum": [
            24,
            30,
            60
          ]
        },
        "start": {
          "description": "開始秒",
          "maximum": 86400.0,
          "minimum": 0.0,
          "type": "number"
        }
      },
      "required": [
        "camera_id",
        "start",
        "end",
        "fps"
      ],
      "type": "object"
    },
    "time": {
      "description": "秒。sequenceと併用不可",
      "maximum": 86400.0,
      "minimum": 0.0,
      "type": "number"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "base_generation"
  ],
  "type": "object"
}
```

## world_unreal_inspect

Unreal 側の result.json と元の世界を照合し、位置・外接箱の差と未照合数、カメラの方向と画角差を返す。作品には反映しない (読み取りのみ)

```json
{
  "additionalProperties": false,
  "properties": {
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "transfer_id": {
      "description": "world_unreal_export で返った ID",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "transfer_id"
  ],
  "type": "object"
}
```

## world_export

世界の形・材質・テクスチャ・カメラを 1 つの GLB にして exports/ へ書く。空と光は入らない。同じ名前があれば上書きせず失敗する

```json
{
  "additionalProperties": false,
  "properties": {
    "file": {
      "description": "例: world.glb",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "world_id": {
      "description": "世界の ID (world_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "world_id",
    "file"
  ],
  "type": "object"
}
```

## world_resource_import

imports/ に置いた HDRI (.hdr、横縦 2:1) か高さマップ (.png) を、世界で使えるように登録する。返った resource を world_edit に渡す

```json
{
  "additionalProperties": false,
  "properties": {
    "path": {
      "description": "例: imports/sky.hdr",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    }
  },
  "required": [
    "project",
    "path"
  ],
  "type": "object"
}
```

## asset_copy

同じ保存先にある別の作品から、モデルの 1 つの版を原本ごと複製する。元の作品は変わらない。由来と SHA-256 が残る

```json
{
  "additionalProperties": false,
  "properties": {
    "asset_id": {
      "description": "複製元のモデル",
      "type": "string"
    },
    "from_project": {
      "description": "複製元の作品",
      "type": "string"
    },
    "project": {
      "description": "作品名 (project_list で確認)",
      "type": "string"
    },
    "request_id": {
      "description": "再送しても二重に適用しないための依頼 ID。依頼ごとに新しい値を使い、再送のときだけ同じ値にする",
      "type": "string"
    },
    "revision_id": {
      "description": "省くと、複製元でいま使っている版",
      "type": "string"
    }
  },
  "required": [
    "project",
    "from_project",
    "asset_id"
  ],
  "type": "object"
}
```

