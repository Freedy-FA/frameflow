//! Stickman direction is a data protocol. Only built-in drawing code runs.
//! The editor owns the resulting projects, export jobs and their revision checks.
mod render;
mod script;
mod sound;

use super::{
    Answer, AppState, Clip, Content, Editor, Export, LIMIT, Layer, MAX_CLIPS, Marker, Media,
    Project, Timeline, precision::CaptionPreset, seed,
};
use crate::{
    materials::Material,
    studio::{Ai, config},
};
use anyhow::{Context, Result, ensure};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::header,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) fn assets() -> Router<AppState> {
    const JS: &str = "text/javascript; charset=utf-8";
    Router::new()
        .route(
            "/assets/director.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, JS)],
                    include_str!("../../../../web/director/director.js"),
                )
            }),
        )
        .route(
            "/assets/director-paint.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, JS)],
                    include_str!("../../../../web/director/paint.js"),
                )
            }),
        )
        .route(
            "/assets/director.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../../../../web/director/director.css"),
                )
            }),
        )
}

fn styles() -> Vec<[String; 3]> {
    serde_json::from_str(include_str!("styles.json")).expect("internal styles")
}
fn vocabulary() -> Value {
    serde_json::from_str(include_str!("vocabulary.json")).expect("internal actions")
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Request {
    action: String,
    source: String,
    input: String,
    style: String,
    aspect: String,
    language: String,
    character: String,
    planner: String,
    seconds: u32,
    board: Option<Board>,
    shot: Option<usize>,
    model_consent: bool,
    approved: bool,
    rights_confirmed: bool,
    export: bool,
}
impl Default for Request {
    fn default() -> Self {
        Self {
            action: String::new(),
            source: String::new(),
            input: "script".into(),
            style: "B1".into(),
            aspect: "vertical".into(),
            language: "auto".into(),
            character: String::new(),
            planner: "local".into(),
            seconds: 0,
            board: None,
            shot: None,
            model_consent: false,
            approved: false,
            rights_confirmed: false,
            export: true,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Board {
    title: String,
    style: String,
    aspect: String,
    character: String,
    actor: String,
    language: String,
    voice: String,
    captions: bool,
    effects: bool,
    music: Option<Uuid>,
    shots: Vec<Shot>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Shot {
    line: String,
    visual: String,
    scene: String,
    action: String,
    prop: String,
    camera: String,
    effect: String,
    frames: u32,
    beat: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    material_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    narration: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    take: Option<Take>,
    #[serde(skip_serializing_if = "String::is_empty")]
    label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drawing: Vec<Stroke>,
    start: u32,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stroke {
    points: Vec<[u8; 2]>,
    color: String,
    width: u8,
    fill: Option<String>,
}
impl Stroke {
    fn valid(&self) -> bool {
        let hex = |v: &str| {
            v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|c| c.is_ascii_hexdigit())
        };
        hex(&self.color)
            && self.fill.as_deref().is_none_or(hex)
            && (1..=16).contains(&self.width)
            && (2..=256).contains(&self.points.len())
            && self.points.iter().flatten().all(|p| *p <= 100)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Take {
    id: Uuid,
    key: String,
    frames: u32,
    spoken: Option<(u32, u32)>,
}

impl Board {
    fn check(&self) -> Result<()> {
        let vocab = vocabulary();
        ensure!(styles().iter().any(|v| v[0] == self.style), "未知画风");
        ensure!(
            matches!(self.aspect.as_str(), "vertical" | "landscape")
                && matches!(self.language.as_str(), "zh" | "en"),
            "画幅或语言无效"
        );
        ensure!(
            matches!(self.voice.as_str(), "local" | "off" | "model")
                && vocab["actor"][&self.actor].is_string(),
            "配音方式或主角造型无效"
        );
        ensure!(
            !self.title.trim().is_empty()
                && self.title.chars().count() <= 120
                && self.character.chars().count() <= 200
                && !self.character.trim().is_empty(),
            "请核对标题和角色描述"
        );
        ensure!(
            (1..=MAX_CLIPS).contains(&self.shots.len()),
            "单个工程支持 1–120 镜"
        );
        for (i, x) in self.shots.iter().enumerate() {
            let n = i + 1;
            ensure!(
                x.drawing.len() <= 48
                    && x.drawing.iter().all(Stroke::valid)
                    && (x.prop != "custom" || !x.drawing.is_empty()),
                "第 {n} 镜的自绘道具无效，每镜最多 48 笔，坐标范围 0–100"
            );
            for (key, val) in [
                ("action", &x.action),
                ("prop", &x.prop),
                ("scene", &x.scene),
                ("camera", &x.camera),
                ("effect", &x.effect),
            ] {
                ensure!(
                    vocab[key][val].is_string(),
                    "第 {n} 镜的 {key} 不在动作表中"
                );
            }
            let max = if self.style == "B4" {
                90
            } else if self.style.starts_with('A') {
                360
            } else {
                900
            };
            ensure!(
                (30..=max).contains(&x.frames) && (15..=85).contains(&x.beat) && x.start <= LIMIT,
                "第 {n} 镜需 30–{max} 帧，动作位置 15–85%"
            );
            ensure!(
                !x.visual.trim().is_empty()
                    && x.visual.chars().count() <= 350
                    && x.line.chars().count() <= 120
                    && x.label.chars().count() <= 20
                    && !x.line.chars().any(char::is_control),
                "第 {n} 镜画面说明需 1–350 字，台词限一行 120 字，画面关键词限 20 字"
            );
        }
        ensure!(
            self.shots.iter().map(|x| x.frames).sum::<u32>() <= LIMIT,
            "请按 30 分钟以内分章"
        );
        Ok(())
    }
    fn info(&self) -> Value {
        let mut t = 0;
        let prompts: Vec<_> = self
            .shots
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let start = t;
                t += x.frames;
                json!({"shot":i+1,"start":start,"end":t,"cue":start+x.frames*x.beat/100,
                "effect":if self.effects{&x.effect}else{"none"},"prompt":script::prompt(self,i)})
            })
            .collect();
        let description = self
            .shots
            .iter()
            .map(|x| x.line.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        json!({"board":self,"prompts":prompts,"frames":t,"publication":{
            "title":self.title,"description":description.chars().take(320).collect::<String>(),
            "comment":if self.language=="zh"{format!("「{}」中，你最想把哪一步换个做法？",self.title)}else{format!("What would you try differently in “{}”?",self.title)}
        }})
    }
}

fn assemble(board: &Board, takes: &[Take]) -> Result<Timeline> {
    let v = vocabulary();
    let mut t = seed::blank(board.title.clone(), board.aspect.clone());
    t.description = board.info()["publication"]["description"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    t.tags = vec!["火柴人动画".to_owned(), board.style.clone()];
    t.caption_style.hidden = !board.captions;
    t.caption_style.preset = match board.style.as_str() {
        "B2" | "B5" | "B9" | "B15" => CaptionPreset::Box,
        "B4" | "B7" | "B8" | "B14" => CaptionPreset::Gold,
        "B3" | "B12" => CaptionPreset::Mint,
        _ => CaptionPreset::Classic,
    };
    for (x, m) in board.shots.iter().zip(takes) {
        let mut c = Clip::new(Media::Material(m.id), m.frames);
        if let Some((start, end)) = m.spoken
            && !x.line.trim().is_empty()
        {
            c.cues.push(super::captions::Cue {
                start,
                end,
                text: x.line.clone(),
                group: t.clips.len() as u32 + 1,
                words: vec![],
            });
        } else {
            c.caption = x.line.clone();
        }
        c.markers.push(Marker {
            at: m.frames * x.beat / 100,
            text: format!(
                "{} · {}",
                v["action"][&x.action].as_str().unwrap(),
                v["prop"][&x.prop].as_str().unwrap()
            ),
        });
        t.clips.push(c);
    }
    if let Some(id) = board.music {
        t.layers.push(Layer {
            animation: None,
            hidden: false,
            locked: false,
            start: 0,
            frames: t.total(),
            content: Content::Sound {
                media: Media::Music(id),
                in_frame: 0,
                volume: 16,
                audio_role: "配乐".into(),
                repeat: true,
                fade: 0,
                fade_out: None,
                duck: true,
                voice: false,
            },
        });
    }
    t.validate()?;
    Ok(t)
}

pub(super) async fn handle(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(r): Json<Request>,
) -> Answer {
    let mut output = execute(&s, &ed, &r).await?;
    output["action"] = json!(r.action);
    output["version"] = json!(1);
    Ok(Json(output))
}

async fn execute(s: &AppState, ed: &Editor, r: &Request) -> Result<Value> {
    match r.action.as_str() {
        "catalog" => {
            return Ok(json!({"styles":styles(),"vocabulary":vocabulary(),
            "fps":30,"max_shots":MAX_CLIPS,"max_frames":LIMIT,
            "plan":{"action":"plan","input":"script","source":"他把一枚硬币抛向空中。她伸手接住了它。","style":"B2","aspect":"vertical"},
            "usage":"plan → edit board → prompts / preview (shot 1-based) → take or render with approved and rights_confirmed. A: generate one shot or supply material_id. Use model_consent only for agreed remote operations."}));
        }
        "plan" => return Ok(script::plan(s, r).await?.info()),
        _ => {}
    }
    let board = r.board.as_ref().context("请先提供已核对的 board")?;
    board.check()?;
    let index = || {
        r.shot
            .filter(|n| (1..=board.shots.len()).contains(n))
            .map(|n| n - 1)
            .context("请提供从 1 开始的有效镜号 shot")
    };
    if r.action == "prompts" {
        return Ok(board.info());
    }
    if r.action == "generate" {
        let i = index()?;
        ensure!(
            board.style.starts_with('A') && r.approved && r.rights_confirmed && r.model_consent,
            "仅 A 模式支持视频模型，请确认分镜、使用权和模型调用"
        );
        let item = Ai::new(config(s).await?)?
            .generate(
                &s.config,
                &script::prompt(board, i),
                "video",
                &board.aspect,
                board.shots[i].frames as f64 / 30.,
            )
            .await?;
        return Ok(json!({"shot":i+1,"material_id":item.id,"seconds":item.duration_seconds}));
    }
    let preview = matches!(r.action.as_str(), "preview" | "sample");
    ensure!(
        matches!(r.action.as_str(), "preview" | "sample" | "take" | "render"),
        "未知导演操作"
    );
    if !preview {
        ensure!(
            r.approved && r.rights_confirmed,
            "请先审看分镜与样片，确认有权使用本次素材和声音"
        )
    }
    let single = if matches!(r.action.as_str(), "render" | "sample") {
        ensure!(r.shot.is_none(), "整片渲染不接受单镜编号");
        None
    } else {
        Some(index()?)
    };
    let mut indices: Vec<usize> =
        single.map_or_else(|| (0..board.shots.len()).collect(), |i| vec![i]);
    if r.action == "sample" {
        let mut end = 0;
        indices.retain(|i| {
            let start = end;
            end += board.shots[*i].frames;
            start < 600
        });
    }
    if let Some(music) = board.music
        && single.is_none()
    {
        ensure!(r.rights_confirmed, "请先核对配乐使用权");
        ed.cache.resolve(s, Media::Music(music)).await?;
    }
    for &i in &indices {
        let x = &board.shots[i];
        if board.style.starts_with('A') {
            ensure!(
                x.material_id.is_some(),
                "请先为第 {} 镜生成或选择视频原件",
                i + 1
            );
        }
        if let Some(id) = x.material_id {
            let m = Material::load(&s.config.data_dir, id).await?;
            ensure!(
                m.duration_seconds.is_some() && m.fits(x.start as f64 / 30., x.frames as f64 / 30.),
                "第 {} 镜需足够长的视频，请调整入点或时长",
                i + 1
            );
        }
        if x.narration.is_some() || x.material_id.is_some() {
            ensure!(r.rights_confirmed, "请先确认有权使用所选外部素材或录音")
        }
        if board.voice == "model"
            && x.narration.is_none()
            && !x.line.trim().is_empty()
            && (preview || !render::reusable(s, board, i).await?)
        {
            ensure!(r.model_consent, "请明确允许将台词发送至配音模型");
        }
    }
    let _permit = ed.encoders.acquire().await.context("渲染已关闭")?;
    let mut studio = render::Studio::default();
    let result = if r.action == "sample" {
        studio.sample(s, board, &indices, r.model_consent).await
    } else {
        studio
            .create(s, board, &indices, preview, r.model_consent)
            .await
    };
    studio.close().await;
    drop(_permit);
    let takes = match result? {
        render::Output::Sample(data, frames) => {
            return Ok(json!({"mp4":data,"frames":frames,"shot":r.shot}));
        }
        render::Output::Takes(takes) => takes,
    };
    if let Some(i) = single {
        return Ok(json!({"take":takes[0],"shot":i+1}));
    }
    let t = assemble(board, &takes)?;
    let p = Project::new(t);
    ed.cache.catalog(s, &p.timeline).await?;
    super::save(s, ed, &p, None).await?;
    let mut result = json!({"project_id":p.id,"revision":p.revision,"takes":takes,"frames":p.timeline.total(),"srt":p.timeline.transcript_srt()});
    if r.export {
        match super::export(
            State(s.clone()),
            Extension(ed.clone()),
            Path(p.id),
            Json(Export {
                revision: p.revision,
                rights_confirmed: true,
                aspect: None,
                request_id: Some(Uuid::new_v4()),
            }),
        )
        .await
        {
            Ok(Json(task)) => result["task_id"] = json!(task.id),
            Err(e) => result["export_error"] = json!(e.0.to_string()),
        }
    }
    Ok(result)
}
