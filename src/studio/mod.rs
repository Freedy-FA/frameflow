//! Multi-reference studio. No network or billable action runs on page load.
mod ai;
mod distribution;
mod drafts;
pub(crate) mod editor;
mod finish;
mod rhythm;
mod settings;
mod skills;
mod studies;
mod trends;

use crate::{
    AppState, materials,
    models::{Stage, VideoTask},
};
use ai::Ai;
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use settings::Settings;
use tokio::{fs, process::Command};
use uuid::Uuid;

pub(crate) use distribution::Publisher;
pub use distribution::{Delivery, has_unfinished_deliveries, interrupt};

struct Error(anyhow::Error);
impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Self(e)
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":format!("{:#}",self.0)})),
        )
            .into_response()
    }
}
type Answer<T> = std::result::Result<Json<T>, Error>;

async fn local(req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    let hostname = host.split(':').next().unwrap_or_default();
    let origin = headers.get("origin").and_then(|h| h.to_str().ok());
    if !matches!(hostname, "localhost" | "127.0.0.1")
        || origin.is_some_and(|v| v != format!("http://{host}"))
        || headers.get("x-frameflow").is_none_or(|h| h != "studio")
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"请从本机工作台操作"})),
        )
            .into_response();
    }
    let mut res = next.run(req).await;
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    res
}

pub fn routes() -> Router<AppState> {
    let api = Router::new()
        .merge(editor::routes())
        .merge(drafts::routes())
        .merge(skills::routes())
        .merge(rhythm::routes())
        .merge(studies::routes())
        .merge(trends::routes())
        .route("/settings", get(read_settings).post(save_settings))
        .route("/test", post(test))
        .route("/style", post(style))
        .route("/style/combine", post(combine))
        .route("/plan", post(plan))
        .route("/generate", post(generate))
        .route(
            "/music",
            post(music).layer(DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route(
            "/narration",
            post(narration).layer(DefaultBodyLimit::max(128 * 1024 * 1024)),
        )
        .route("/produce", post(produce))
        .merge(distribution::routes())
        .layer(middleware::from_fn(local));
    Router::new()
        .nest("/api/studio", api)
        .merge(editor::assets())
        .merge(trends::assets())
        .route(
            "/assets/drafts.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/drafts.js"),
                )
            }),
        )
        .route(
            "/assets/reuse.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/reuse.js"),
                )
            }),
        )
        .route(
            "/assets/episodes.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/episodes.js"),
                )
            }),
        )
        .route(
            "/assets/stickman.jpg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/jpeg")],
                    include_bytes!("../../web/stickman/strip.jpg").as_slice(),
                )
            }),
        )
        .route(
            "/assets/coast.jpg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/jpeg")],
                    include_bytes!("../../web/coast/strip.jpg").as_slice(),
                )
            }),
        )
        .route(
            "/assets/rhythm.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/rhythm.js"),
                )
            }),
        )
        .route(
            "/assets/studies.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/studies.js"),
                )
            }),
        )
        .route(
            "/assets/skills.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/skills.js"),
                )
            }),
        )
        .route(
            "/assets/distribution.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/distribution.js"),
                )
            }),
        )
        .route(
            "/assets/studio.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/studio.js"),
                )
            }),
        )
        .route(
            "/assets/studio.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../../web/studio.css"),
                )
            }),
        )
}

async fn config(s: &AppState) -> Result<Settings> {
    Settings::load(&s.config.data_dir).await
}
async fn read_settings(State(s): State<AppState>) -> Answer<Value> {
    Ok(Json(config(&s).await?.public()))
}

#[derive(Deserialize)]
struct Update {
    #[serde(flatten)]
    settings: Settings,
    #[serde(default)]
    clear_api: bool,
}
async fn save_settings(State(s): State<AppState>, Json(u): Json<Update>) -> Answer<Value> {
    let cfg = u.settings.merge(&config(&s).await?, u.clear_api)?;
    cfg.save(&s.config.data_dir).await?;
    Ok(Json(cfg.public()))
}
async fn test(State(s): State<AppState>, Json(u): Json<Update>) -> Answer<Value> {
    let cfg = u.settings.merge(&config(&s).await?, u.clear_api)?;
    Ok(Json(Ai::new(cfg)?.test().await?))
}
#[derive(Deserialize)]
struct Style {
    references: Vec<String>,
    transcribe: bool,
    #[serde(default)]
    listen: bool,
    consent: bool,
}
async fn style(State(s): State<AppState>, Json(r): Json<Style>) -> Answer<ai::Report> {
    if !r.consent {
        return Err(Error(anyhow::anyhow!(
            "请先确认有权分析并发送所选参考片的样本"
        )));
    }
    Ok(Json(
        Ai::new(config(&s).await?)?
            .analyze(&s, &r.references, r.transcribe, r.listen)
            .await?,
    ))
}
#[derive(Deserialize)]
struct Combine {
    groups: Vec<ai::Report>,
    consent: bool,
}

async fn combine(State(s): State<AppState>, Json(r): Json<Combine>) -> Answer<ai::Report> {
    if !r.consent {
        return Err(Error(anyhow::anyhow!("请先确认向模型发送风格分析结果")));
    }
    Ok(Json(Ai::new(config(&s).await?)?.combine(r.groups).await?))
}

async fn plan(State(s): State<AppState>, Json(b): Json<ai::Brief>) -> Answer<ai::Plan> {
    Ok(Json(Ai::new(config(&s).await?)?.write_plan(&s, b).await?))
}
#[derive(Deserialize)]
struct Generate {
    prompt: String,
    kind: String,
    aspect: String,
    seconds: f64,
}
async fn generate(
    State(s): State<AppState>,
    Json(g): Json<Generate>,
) -> Answer<materials::Material> {
    Ok(Json(
        Ai::new(config(&s).await?)?
            .generate(&s.config, &g.prompt, &g.kind, &g.aspect, g.seconds)
            .await?,
    ))
}
async fn music(State(s): State<AppState>, form: Multipart) -> Answer<Value> {
    import_audio(s, form, "180").await
}
async fn narration(State(s): State<AppState>, form: Multipart) -> Answer<Value> {
    // One second beyond the timeline limit lets the editor reject an
    // overlong recording instead of silently accepting a truncated take.
    import_audio(s, form, "1801").await
}
async fn import_audio(s: AppState, mut form: Multipart, limit: &str) -> Answer<Value> {
    let result: Result<Value> = async {
        let f = form.next_field().await?.context("请选择音乐")?;
        ensure!(f.name() == Some("file"), "请选择音乐文件");
        let data = f.bytes().await?;
        let dir = s.config.data_dir.join("music");
        fs::create_dir_all(&dir).await?;
        let id = Uuid::new_v4();
        let path = dir.join(format!("{id}.m4a"));
        let raw = dir.join(format!("{id}.tmp"));
        fs::write(&raw, &data).await?;
        let output = Command::new(&s.config.ffmpeg_command)
            .kill_on_drop(true)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "mp3,wav,flac,mov,mp4,m4a,3gp,3g2,mj2,ogg,aac,matroska,webm",
                "-i",
            ])
            .arg(&raw)
            .args([
                "-vn",
                "-t",
                limit,
                "-map",
                "0:a:0",
                "-map_metadata",
                "-1",
                "-c:a",
                "aac",
                "-b:a",
                "160k",
            ])
            .arg(&path)
            .output()
            .await;
        let _ = fs::remove_file(raw).await;
        if !output?.status.success() {
            let _ = fs::remove_file(path).await;
            anyhow::bail!("无法解码音乐，请换用 MP3、M4A 或 WAV");
        }
        Ok(json!({"id":id}))
    }
    .await;
    Ok(Json(result?))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Production {
    // Older drafts were always created through the model planner.
    #[serde(default)]
    pub local_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<skills::Selection>,
    #[serde(default)]
    pub references: Vec<String>,
    #[serde(default)]
    pub report: ai::Report,
    pub topic: String,
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend: Option<trends::Origin>,
    pub level: String,
    pub plan: ai::Plan,
    pub aspect: String,
    pub subtitles: bool,
    pub voice: bool,
    pub music: Option<Uuid>,
}

#[derive(Deserialize)]
struct Create {
    production: Production,
    #[serde(flatten)]
    submit: distribution::Submit,
}

async fn start(s: &AppState, r: Create, cfg: &Settings) -> Result<(VideoTask, materials::Library)> {
    ensure!(r.submit.rights_confirmed, "请确认有权使用所选素材");
    let mut p = r.production;
    if let Some(trend) = &p.trend {
        trend.validate()?;
    }
    let (rules, timing, _) = if p.level == "episode" {
        ensure!(
            p.local_only && p.references.is_empty() && p.skill.is_none(),
            "本机续作请使用独立分镜"
        );
        let rules = p.report.rules.as_ref().context("缺少本期调色设置")?;
        rules.validate()?;
        (Some(rules.clone()), vec![], 0)
    } else {
        skills::source(s, &p.references, p.skill.as_ref()).await?
    };
    if let Some(rules) = rules {
        p.report = ai::Report::from_rules(rules);
    } else {
        p.report.recaps.clear();
    }
    ensure!(
        (matches!(p.level.as_str(), "mood" | "story" | "timing" | "episode")
            || p.skill.is_some() && matches!(p.level.as_str(), "adapt" | "look"))
            && !p.topic.trim().is_empty(),
        "请确认新主题和复刻程度"
    );
    if matches!(p.level.as_str(), "timing" | "adapt") {
        let timing = if p.level == "adapt" {
            rhythm::fit(&timing, p.plan.scenes.len())?
        } else {
            timing
        };
        ensure!(
            !timing.is_empty()
                && timing.len() == p.plan.scenes.len()
                && timing
                    .iter()
                    .zip(&p.plan.scenes)
                    .all(|(a, b)| (a - b.seconds).abs() < 0.0005),
            "逐镜模式时长需与参考片或 Skill 一致"
        );
    }
    if p.voice {
        ensure!(
            !cfg.speech.is_empty() && !cfg.voice.is_empty() && !cfg.base_url.is_empty(),
            "请配置配音模型和音色"
        );
        ensure!(
            p.plan.scenes.iter().any(|s| !s.line.trim().is_empty()),
            "请填写口播文案或关闭配音"
        );
    }
    let mut library = materials::list(&s.config.data_dir).await?;
    let cut = finish::timeline(&p, &library)?;
    p.local_only = p.local_only
        && matches!(p.level.as_str(), "timing" | "adapt" | "look" | "episode")
        && !p.voice
        && !cut.clips.iter().any(|c| c.credit.starts_with("AI 生成 · "));
    r.submit.check_ai(p.local_only)?;
    library.retain(|id, _| cut.clips.iter().any(|c| c.material_id == *id));
    let mut task = VideoTask::new(Stage::Rendering, p.plan.title.clone());
    task.description = p.plan.description.clone();
    task.tags = p.plan.tags.clone();
    task.montage = Some(cut);
    task.production = Some(p);
    task.deliveries = r.submit.validate(s, &task).await?;
    Ok((s.store.save(task).await?, library))
}

async fn produce(State(s): State<AppState>, Json(r): Json<Create>) -> Answer<VideoTask> {
    let cfg = config(&s).await?;
    let (task, library) = start(&s, r, &cfg).await?;
    let t = task.clone();
    tokio::spawn(async move {
        let work = s
            .config
            .data_dir
            .join("renders")
            .join(format!("studio-{}", t.id));
        let out = s
            .config
            .data_dir
            .join("media")
            .join(format!("{}.mp4", t.id));
        let result = finish::render(&s, &t, library, &cfg, &work, &out).await;
        let _ = fs::remove_dir_all(work).await;
        let saved = s
            .store
            .update(&t.id, |current| {
                ensure!(current.stage == Stage::Rendering, "合成任务状态已变化");
                match result {
                    Ok(()) => {
                        current.file_path = Some(out.display().to_string());
                        current.stage = if has_unfinished_deliveries(current) {
                            Stage::Distributing
                        } else {
                            Stage::Ready
                        };
                    }
                    Err(e) => {
                        current.last_error = Some(format!("合成失败，未分发。{e:#}"));
                        current.stage = Stage::Failed;
                        distribution::render_failed(current);
                    }
                }
                Ok(true)
            })
            .await;
        match saved {
            Ok(Some(t)) if t.stage == Stage::Distributing => distribution::send(s, t).await,
            Err(e) => tracing::error!(%e,"save studio task failed"),
            _ => (),
        }
    });
    Ok(Json(task))
}
