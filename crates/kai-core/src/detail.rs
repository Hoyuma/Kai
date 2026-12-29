//! 版の表面に重ねる独立したモデルを、既存の登録経路から追加する。
use crate::model::{FileRole, Provenance};
use crate::service::{Created, Incoming};
use crate::tools::{Tool, args, base, created, int, obj, project, request, s, vec3, with};
use crate::{Edit, Kai, KaiError, Result, Store};
use kai_geom::detail::{Rule, generate};
use kai_geom::glb::{self, ExportNode};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetailParams {
    pub revision_id: String,
    pub name: String,
    pub rule: Rule,
    pub prompt: Option<String>,
}

impl Kai {
    pub fn mesh_detail(&self, store: &Store, edit: &Edit, params: DetailParams) -> Result<Created> {
        if let Some(done) = self.replayed(store, edit)? {
            return Ok(done);
        }
        params.rule.check()?;
        if params.name.trim().is_empty() || params.name.chars().count() > 80 {
            return Err(KaiError::invalid("名前は 1〜80 文字で指定してください"));
        }
        let source = store.revision(&params.revision_id)?;
        if source.id != params.revision_id {
            return Err(KaiError::corrupt("指定された版 ID と記録が異なります"));
        }
        let (model, count) = generate(&store.load_model(&source)?, &params.rule)?;
        let mut warnings = source.warnings;
        let note = "表面に重ねる部分だけのモデルです。元の形や版を替えた場合は、規則から生成し直してください";
        if !warnings.iter().any(|w| w == note) {
            warnings.push(note.into());
        }
        let bytes =
            glb::write(&[ExportNode { name: params.name.clone(), parent: None, transform: Default::default(), model: Some(&model) }])?;
        let path = store.path(&self.write_new(store, "derived", &format!("detail-{}.glb", uuid::Uuid::new_v4().simple()), &bytes)?)?;
        let incoming = Incoming {
            asset_id: None,
            base_revision: None,
            name: params.name,
            note: format!("表面の細部を追加 ({count} 個、元の版 r{})", source.number),
            provenance: Provenance {
                engine: "kai".into(),
                engine_version: env!("CARGO_PKG_VERSION").into(),
                prompt: params.prompt,
                params: json!({"generator":"surface_v1","revision_id":source.id,"rule":params.rule,"count":count}),
                job_id: None,
                original_name: None,
            },
            recipe: None,
            files: vec![(FileRole::Display, "display.glb".into(), path.clone())],
            model,
            solid: None,
            checks: vec![],
            warnings,
            transform: Default::default(),
        };
        let result = self.register_on(store, edit, incoming, Some((&source.asset_id, &source.id)));
        let _ = std::fs::remove_file(path);
        result
    }
}

pub(crate) fn tool() -> Tool {
    let rule = obj(
        &["kind", "spacing_m"],
        json!({
           "kind":{"enum":["scale","tile","stone","grass"],"description":"鱗・瓦・石積み・草"},
           "quality":{"enum":["proxy","preview","film"],"description":"同じ根元で代理形状・プレビュー（既定）・詳細形状を選ぶ"},
           "seed":int("乱数の種。既定 0",0,u32::MAX),
           "spacing_m":{"type":"number","minimum":0.002,"maximum":100,"description":"基準の幅 (m)。石の段の高さはその半分"},
           "direction":vec3("モデルの局所座標での先端の向き。既定 [0,0,-1]。石や瓦を下に向けるには [0,-1,0]"),
           "part":s("元の部品名か物体名。revision_inspect で確認"),
           "material":s("元の材質名。完全一致"),
           "normal":vec3("この方向を向いた面だけを選ぶ。例えば上向き [0,1,0]"),
           "min_dot":{"type":"number","minimum":-1,"maximum":1,"description":"向きの内積の下限。既定 0.5"},
           "bounds_m":{"type":"array","minItems":2,"maxItems":2,"items":vec3("局所座標での最小 xyz、最大 xyz の順に指定 (m)")},
           "color":vec3("追加部分の線形 RGB 0〜1。省略すると草は緑、他は元の材質の色係数"),
           "variation":{"type":"number","minimum":0,"maximum":1,"description":"色・表面のばらつき。既定 0.5"}
        }),
    );
    Tool {
        name: "mesh_detail",
        read_only: false,
        description: "保存した版の表面に鱗・瓦・石・草を重ねる別モデルを作る。上限 2 万個。元の形は含まない。世界では元の配置を親にして置く",
        schema: obj(
            &["project", "name", "revision_id", "rule"],
            with(
                with(project(), with(request(), base())),
                json!({
                    "name":s("追加モデルの名前"),"revision_id":s("詳細化する元の保存版"),"rule":rule,"prompt":s("制作の意図・根拠を残す")
                }),
            ),
        ),
        run: |k, v| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                project: String,
                request_id: Option<String>,
                base_generation: Option<u64>,
                name: String,
                revision_id: String,
                rule: Rule,
                prompt: Option<String>,
            }
            if v["rule"]["kind"].is_null() || v["rule"]["spacing_m"].is_null() {
                return Err(KaiError::invalid("rule に kind と spacing_m を指定してください"));
            }
            let payload = v.to_string();
            let a: Input = args(v)?;
            let store = k.open_project(&a.project)?;
            let edit = k.edit_with(&format!("{}の表面の細部を追加", a.name), a.base_generation, a.request_id, payload);
            let made =
                k.mesh_detail(&store, &edit, DetailParams { name: a.name, revision_id: a.revision_id, rule: a.rule, prompt: a.prompt })?;
            let params = store.revision(&made.revision_id)?.provenance.params;
            let mut output = created(&store, made)?;
            output.value["detail"] = params;
            Ok(output)
        },
    }
}
