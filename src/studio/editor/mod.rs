//! Local, versioned timeline projects, shared by the web, CLI and MCP clients.
mod accents;
mod assistant;
mod broll;
mod captions;
mod cleanup;
mod dialogue;
mod director;
mod episode;
mod excerpts;
mod grouping;
pub(crate) mod handoff;
mod inspection;
mod media;
mod motion;
mod phrase;
pub(crate) mod portable;
mod precision;
mod render;
mod reviews;
mod seed;
mod speech;
#[cfg(test)]
mod tests;
mod timeline;
mod trials;

use crate::{
    AppState,
    models::{Stage, VideoTask},
};
use anyhow::{Context, Result, ensure};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use media::{Asset, Cache, Catalog};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use timeline::*;
pub use timeline::{FPS, LIMIT};
use tokio::{
    fs,
    sync::{Mutex, Semaphore, oneshot},
};
use tower_http::services::ServeFile;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub project_id: Uuid,
    pub revision: u64,
    /// Only set for an alternate canvas rendered from this revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_aspect: Option<String>,
    pub timeline: Timeline,
    pub assets: Vec<Asset>,
}

struct Job {
    done: Arc<AtomicUsize>,
    count: usize,
    cancel: Option<oneshot::Sender<()>>,
}

#[derive(Clone)]
struct Editor {
    cache: Cache,
    writes: Arc<Mutex<()>>,
    jobs: Arc<Mutex<HashMap<Uuid, Job>>>,
    encoders: Arc<Semaphore>,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .merge(episode::routes())
        .merge(excerpts::routes())
        .merge(trials::routes())
        .route("/director", post(director::handle))
        .route("/timelines", get(list).post(create))
        .route("/timeline-source", post(source))
        .route("/timeline-source/scenes", post(scenes))
        .route("/timelines/{id}", get(open).post(commit))
        .route("/timelines/{id}/inspect", post(inspection::proposed))
        .route("/timelines/{id}/reviews", post(reviews::write))
        .route("/timelines/{id}/suggest", post(suggest))
        .route("/timelines/{id}/speech-groups", post(speech_groups))
        .route("/timelines/{id}/transcribe", post(transcribe))
        .route("/timelines/{id}/phrase", post(phrase::inspect))
        .route("/timelines/{id}/cleanup", post(cleanup::inspect))
        .route("/timelines/{id}/preview", post(preview))
        .route("/timelines/{id}/mix", post(mix))
        .route("/timelines/{id}/music/{music}", get(music))
        .route("/timelines/{id}/waveform/{clip}", post(waveform))
        .route("/timelines/{id}/filmstrip/{clip}", post(filmstrip))
        .route("/timelines/{id}/export", post(export))
        .route("/timelines/{id}/pack", post(portable::pack))
        .route("/timelines/{id}/srt", get(srt))
        .route("/timelines/{id}/transcript.srt", get(transcript_srt))
        .route("/edits/{id}", get(progress).post(cancel))
        .route("/edits/{id}/handoff/{name}", get(handoff::download))
        .route("/edits/handoff.zip", post(handoff::bundle))
        .route("/edits/relink", post(portable::restore))
        .layer(Extension(Editor {
            cache: Cache::default(),
            writes: Default::default(),
            jobs: Default::default(),
            encoders: Arc::new(Semaphore::new(2)),
        }))
}
pub(super) fn assets() -> Router<AppState> {
    Router::new()
        .merge(director::assets())
        .route(
            "/assets/editor-reviews.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/editor-reviews.js"),
                )
            }),
        )
        .route(
            "/assets/editor-voice.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/editor-voice.js"),
                )
            }),
        )
        .route(
            "/assets/editor-phrase.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/editor-phrase.js"),
                )
            }),
        )
        .route(
            "/assets/editor-cleanup.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/editor-cleanup.js"),
                )
            }),
        )
        .route(
            "/assets/editor-live.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/editor-live.js"),
                )
            }),
        )
        .route(
            "/assets/editor.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/editor.js"),
                )
            }),
        )
        .route(
            "/assets/editor.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../../../web/editor.css"),
                )
            }),
        )
}

struct Error(anyhow::Error);
type Answer<T = Value> = std::result::Result<Json<T>, Error>;
impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Self(e)
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self.0.downcast_ref::<std::io::Error>().map(|e| e.kind()) {
            Some(std::io::ErrorKind::AlreadyExists) => StatusCode::CONFLICT,
            Some(std::io::ErrorKind::NotFound) => StatusCode::NOT_FOUND,
            _ => StatusCode::BAD_REQUEST,
        };
        (status, Json(json!({"error":format!("{:#}",self.0)}))).into_response()
    }
}

fn path(s: &AppState, id: Uuid) -> PathBuf {
    s.config
        .data_dir
        .join("timelines")
        .join(format!("{id}.json"))
}
async fn load(s: &AppState, id: Uuid, revision: Option<u64>) -> Result<Project> {
    let bytes = fs::read(path(s, id)).await.context("无法读取时间线工程")?;
    let mut p: Project = serde_json::from_slice(&bytes).context("工程记录损坏")?;
    ensure!(p.id == id, "工程编号不一致");
    p.timeline.validate()?;
    reviews::prepare_numbers(&mut p)?;
    if revision.is_some_and(|v| v != p.revision) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "工程已在其他窗口修改，请重新加载后核对",
        )
        .into());
    }
    Ok(p)
}

async fn save(s: &AppState, editor: &Editor, p: &Project, previous: Option<u64>) -> Result<()> {
    let dst = path(s, p.id);
    let tmp = dst.with_extension(format!("{}.tmp", Uuid::new_v4()));
    fs::create_dir_all(s.config.data_dir.join("timelines")).await?;
    let data = serde_json::to_vec(p)?;
    // Do not hold the write lock while probing, generating suggestions or
    // rendering. Check the revision again immediately before atomic replace.
    let _lock = editor.writes.lock().await;
    if let Some(rev) = previous {
        load(s, p.id, Some(rev)).await?;
    } else {
        ensure!(!dst.exists(), "工程编号冲突");
        if let Some(origin) = &p.based_on
            && origin.export.is_none()
        {
            load(s, origin.id, Some(origin.revision)).await?;
        }
    }
    fs::write(&tmp, data).await?;
    if let Err(e) = fs::rename(&tmp, dst).await {
        let _ = fs::remove_file(tmp).await;
        return Err(e.into());
    }
    Ok(())
}

fn view(p: &Project, c: &Catalog) -> Value {
    let versions = inspection::versions(p).collect::<Vec<_>>();
    let transcript = p.timeline.transcript();
    json!({"id":p.id,"revision":p.revision,"updated_at":p.updated_at,"timeline":p.timeline,
        "review_pins":reviews::pins(p),
        "versions":versions,"based_on":p.based_on,
        "frames":p.timeline.total(),"fps":FPS,"assets":media::assets(c),"undo":p.undo.len(),"redo":p.redo.len(),
        "transcript":transcript,"speech_groups":grouping::suggested(&transcript)})
}
async fn list(State(s): State<AppState>) -> Answer {
    let dir = s.config.data_dir.join("timelines");
    if !dir.exists() {
        return Ok(Json(json!([])));
    }
    let mut entries = fs::read_dir(dir).await.context("无法读取工程目录")?;
    let mut items = vec![];
    while let Some(e) = entries.next_entry().await.context("无法读取工程目录")? {
        let file = e.path();
        if file.extension().is_some_and(|e| e == "json")
            && let Some(id) = file
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|v| v.parse().ok())
            && let Ok(p) = load(&s, id, None).await
        {
            items.push((p.updated_at,json!({"id":id,"title":p.timeline.title,"frames":p.timeline.total(),
                "updated_at":p.updated_at,"revision":p.revision,"based_on":p.based_on,"aspect":p.timeline.aspect,"count":p.timeline.clips.len()})));
        }
    }
    items.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    Ok(Json(Value::Array(
        items.into_iter().map(|(_, v)| v).collect(),
    )))
}
#[derive(Serialize)]
struct SourceInfo {
    #[serde(flatten)]
    asset: Asset,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_seconds: Option<f64>,
}

async fn source(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(media): Json<Media>,
) -> Answer<SourceInfo> {
    let src = ed.cache.resolve(&s, media).await?;
    Ok(Json(SourceInfo {
        asset: src.asset,
        duration_seconds: src.duration_seconds,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scan {
    media: Media,
    start: u32,
    end: u32,
    threshold: Option<f64>,
    minimum: Option<f64>,
}

async fn scenes(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(r): Json<Scan>,
) -> Answer {
    let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
    let src = ed.cache.resolve(&s, r.media).await?;
    let cuts = media::scene_points(&s.config, &src, r.start, r.end, r.threshold, r.minimum).await?;
    let mut start = r.start;
    let spans = cuts
        .into_iter()
        .chain([r.end])
        .map(|end| {
            let part = Interval { start, end };
            start = end;
            part
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({"scenes":spans,"fps":FPS})))
}

#[derive(Deserialize)]
struct CreateOptions {
    #[serde(default)]
    summary: bool,
}

async fn create(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    axum::extract::Query(options): axum::extract::Query<CreateOptions>,
    Json(seed): Json<seed::Seed>,
) -> Answer {
    let p = seed.build(&s, &ed.cache).await?;
    let c = ed.cache.catalog(&s, &p.timeline).await?;
    // save checks the source revision again under the write lock after probing.
    save(&s, &ed, &p, None).await?;
    if options.summary {
        let mut result = inspection::summary(&p, None);
        result["based_on"] = json!(p.based_on);
        return Ok(Json(result));
    }
    Ok(Json(view(&p, &c)))
}

async fn open(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<inspection::Options>,
) -> Answer {
    let p = load(&s, id, query.revision).await?;
    if let Some(saved) = query.saved_revision {
        return query.named_cut(&s, &ed, p, saved).await;
    }
    if let Some(result) = query.inspect(&p, None)? {
        return Ok(Json(result));
    }
    let c = ed.cache.catalog(&s, &p.timeline).await?;
    Ok(Json(view(&p, &c)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    revision: u64,
    version: Option<VersionEdit>,
    #[serde(default)]
    ops: Vec<Op>,
    history: Option<String>,
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    summary: bool,
}
async fn commit(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Changes>,
) -> Answer {
    let mut p = load(&s, id, Some(r.revision)).await?;
    if let Some(action) = r.version {
        if !r.ops.is_empty() || r.history.is_some() {
            return Err(Error(anyhow::anyhow!("版本管理不能与其他编辑操作一起提交")));
        }
        p.version(action, r.dry_run)?;
    } else {
        p.edit(&r.ops, r.history.as_deref())?;
    }
    let c = ed.cache.catalog(&s, &p.timeline).await?;
    if r.dry_run {
        if r.summary {
            return Ok(Json(inspection::summary(&p, Some(r.revision))));
        }
        return Ok(Json(inspection::dry_run(&p, &c, r.revision)));
    }
    save(&s, &ed, &p, Some(r.revision)).await?;
    if r.summary {
        return Ok(Json(inspection::summary(&p, None)));
    }
    Ok(Json(view(&p, &c)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    revision: u64,
    script_srt: String,
}

async fn speech_groups(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(r): Json<Script>,
) -> Answer {
    let p = load(&s, id, Some(r.revision)).await?;
    Ok(Json(
        json!({"groups":grouping::script(&p.timeline, &r.script_srt)?}),
    ))
}

async fn suggest(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(mut r): Json<assistant::Request>,
) -> Answer {
    let p = load(&s, id, Some(r.revision)).await?;
    let draft = if let Some(last) = r.prior.last() {
        let next = p.timeline.apply(&r.prior)?;
        r.compact.continue_from(last);
        Some(next)
    } else {
        None
    };
    let working = draft.as_ref().unwrap_or(&p.timeline);
    let mut c = ed.cache.catalog(&s, working).await?;
    if let Some(pool) = &r.broll {
        pool.resolve(&s, &ed.cache, &mut c, &r).await?;
    }
    let phrase = phrase::instruction(&r)?;
    let cleanup = cleanup::instruction(&r)?;
    let _permit =
        if r.detect_silence() || r.detect_scenes() || r.detect_accents() || phrase.is_some() {
            Some(ed.encoders.acquire().await.context("解码器已关闭")?)
        } else {
            None
        };
    let mut batch = None;
    let proposal = if let Some((line, target)) = phrase {
        phrase::suggest(&s, &ed, working, line, target, r.ripple).await?
    } else if let Some(scan) = cleanup {
        let (proposal, details) = cleanup::suggest(&s, &ed, working, scan, r.ripple).await?;
        if r.prior.is_empty() {
            batch = Some(details);
        }
        proposal
    } else if !r.model
        && r.broll.is_none()
        && let Some(prefix) = r
            .prompt
            .trim()
            .trim_end_matches('。')
            .strip_suffix("逐词高亮")
    {
        phrase::highlights(&s, &ed, working, prefix).await?
    } else {
        assistant::propose(&s, working, &c, &r).await?
    };
    if proposal.ops.is_empty() {
        return Err(Error(anyhow::anyhow!(
            "没有可用的操作。{}",
            proposal.summary
        )));
    }
    let mut ops = r.prior;
    ops.extend(proposal.ops);
    let next = p.timeline.apply(&ops)?;
    ed.cache.catalog(&s, &next).await?;
    load(&s, id, Some(r.revision)).await?;
    let mut data = json!({"project_id":p.id,"revision":r.revision,"summary":proposal.summary,"ops":ops,
        "before":p.timeline.total(),"after":next.total(),"count":next.clips.len()});
    if let Some(batch) = batch {
        data["batch"] = batch;
    }
    Ok(Json(data))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transcribe {
    revision: u64,
    language: speech::Language,
}

async fn transcribe(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Transcribe>,
) -> Answer {
    let p = load(&s, id, Some(r.revision)).await?;
    let t = &p.timeline;
    let sources = ed.cache.catalog(&s, t).await?;
    let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
    let srt = speech::recognize(&s.config, t, &sources, r.language).await?;
    let ops = [Op::ImportSrt { srt }];
    let next = t.apply(&ops)?;
    // Long transcriptions may finish after another window has edited the source.
    load(&s, id, Some(r.revision)).await?;
    let lines = next.transcript();
    Ok(Json(
        json!({"project_id":id,"revision":r.revision,"ops":ops,
        "summary":format!("本机识别出 {} 句，应用后替换主轨字幕，请核对文字和时间。",lines.len()),
        "before":t.total(),"after":next.total(),"count":t.clips.len(),"transcript":lines}),
    ))
}

async fn srt(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> std::result::Result<Response, Error> {
    let p = load(&s, id, None).await?;
    Ok(download_srt(p.timeline.srt()))
}

async fn transcript_srt(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
) -> std::result::Result<Response, Error> {
    let p = load(&s, id, None).await?;
    Ok(download_srt(p.timeline.transcript_srt()))
}

fn download_srt(body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/x-subrip; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"subtitles.srt\"",
            ),
        ],
        body,
    )
        .into_response()
}

#[derive(Deserialize)]
struct Revision {
    revision: u64,
}

async fn filmstrip(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path((id, clip)): Path<(Uuid, usize)>,
    Json(r): Json<Revision>,
) -> std::result::Result<Response, Error> {
    let p = load(&s, id, Some(r.revision)).await?;
    let clip = &p.timeline.clips[idx(clip, p.timeline.clips.len())?];
    let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
    let src = ed.cache.resolve(&s, clip.media).await?;
    let bytes = media::filmstrip(&s, &src, clip).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    )
        .into_response())
}

async fn waveform(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path((id, clip)): Path<(Uuid, usize)>,
    Json(r): Json<Revision>,
) -> Answer<Vec<u8>> {
    let p = load(&s, id, Some(r.revision)).await?;
    let clip = clip
        .checked_sub(1)
        .and_then(|i| p.timeline.clips.get(i))
        .context("片段不存在")?;
    let key = clip.audio().0;
    let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
    let catalog = Catalog::from([(key, ed.cache.resolve(&s, key).await?)]);
    Ok(Json(assistant::waveform(&s, clip, &catalog).await?))
}

// A disconnected preview request can be dropped at any await point. Keep
// scratch files out of the project even when the browser cancels mid-encode.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        tokio::task::spawn_blocking(move || {
            // Windows may still hold an open FFmpeg handle after kill_on_drop.
            for delay in [0, 100, 500, 1000] {
                if delay > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                }
                match std::fs::remove_dir_all(&path) {
                    Ok(()) => return,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                    Err(_) => {}
                }
            }
            tracing::warn!(path=%path.display(),"could not clean temporary timeline files");
        });
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    revision: u64,
    saved_revision: Option<u64>,
    ops: Option<Vec<Op>>,
    // Omit to stream the usual video. An empty list samples automatically.
    sample_frames: Option<Vec<u32>>,
    review: Option<reviews::Reference>,
}

async fn preview(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Preview>,
) -> std::result::Result<Response, Error> {
    render_file(s, ed, id, r, render::Output::Preview).await
}
async fn mix(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Preview>,
) -> std::result::Result<Response, Error> {
    render_file(s, ed, id, r, render::Output::Mix).await
}
async fn music(
    State(s): State<AppState>,
    Path((id, music)): Path<(Uuid, Uuid)>,
    request: axum::extract::Request,
) -> std::result::Result<Response, Error> {
    let p = load(&s, id, None).await?;
    let referenced = |t: &Timeline| {
        t.layers
            .iter()
            .any(|l| l.content.media() == Some(Media::Music(music)))
            || t.clips.iter().any(|c| c.audio().0 == Media::Music(music))
    };
    if !std::iter::once(&p.timeline)
        .chain(p.versions.iter().map(|v| &v.timeline))
        .any(referenced)
        && !trials::references(&s, id, referenced).await?
    {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let path = s.config.data_dir.join("music").join(format!("{music}.m4a"));
    Ok(ServeFile::new(path)
        .try_call(request)
        .await
        .context("无法读取本机音频")?
        .into_response())
}
async fn render_file(
    s: AppState,
    ed: Editor,
    id: Uuid,
    r: Preview,
    output: render::Output,
) -> std::result::Result<Response, Error> {
    let p = load(&s, id, Some(r.revision)).await?;
    // Audition a proposed edit without touching the project or its history.
    let timeline = match (r.saved_revision, r.ops) {
        (Some(saved), None) if r.review.is_none() => p.saved_cut(saved)?.timeline.clone(),
        (Some(_), _) => {
            return Err(Error(anyhow::anyhow!(
                "命名版本预览不能与试剪操作或批注混用"
            )));
        }
        (None, Some(ops)) => p.timeline.apply(&ops)?,
        (None, None) => p.timeline,
    };
    let (requested, region) = if let Some(reference) = &r.review {
        if r.sample_frames.is_some() {
            return Err(Error(anyhow::anyhow!(
                "批注自动选帧，请勿同时传 sample_frames"
            )));
        }
        let (frames, region) = reference.inspect(&p.reviews, &timeline)?;
        (Some(frames), region)
    } else {
        (r.sample_frames, None)
    };
    let samples = requested
        .map(|frames| {
            inspection::samples(frames, timeline.total(), output == render::Output::Preview)
        })
        .transpose()?;
    let output = samples
        .as_ref()
        .and_then(|v| v.last())
        .map_or(output, |last| render::Output::Samples(last + 1));
    let c = ed.cache.catalog(&s, &timeline).await?;
    let _permit = ed.encoders.acquire().await.context("渲染已关闭")?;
    let work = s
        .config
        .data_dir
        .join("renders")
        .join(format!("preview-{}", Uuid::new_v4()));
    fs::create_dir(&work).await.context("无法创建预览目录")?;
    let _scratch = Scratch(work.clone());
    let result: Result<Response> = async {
        render::encode(
            &s.config,
            &timeline,
            &c,
            &work,
            output,
            &AtomicUsize::new(0),
        )
        .await?;
        let file = work.join(if output == render::Output::Mix {
            "mix.m4a"
        } else {
            "result.mp4"
        });
        if let Some(samples) = samples {
            use base64::{Engine, engine::general_purpose::STANDARD};
            let columns = samples
                .len()
                .min(if timeline.aspect == "landscape" { 2 } else { 3 });
            let size = render::preview_size(&timeline.aspect)?;
            let outline = region.map(|r| r.outline(size)).unwrap_or_default();
            let jpeg = media::contact_sheet(&s, &file, &samples, columns, &outline).await?;
            load(&s, id, Some(r.revision)).await?;
            let mut sheet = json!({
                "id":id, "revision":r.revision, "frames":timeline.total(), "fps":FPS,
                "aspect":timeline.aspect, "sample_frames":samples, "columns":columns,
                "frame_context":inspection::frame_context(&timeline, &timeline.transcript(), &samples),
                "jpeg_base64":STANDARD.encode(jpeg)
            });
            if let Some(saved) = r.saved_revision {
                sheet["saved_revision"] = json!(saved);
            }
            if let Some(reference) = r.review {
                sheet["review"] = json!(reference);
                sheet["region"] = json!(region);
            }
            return Ok(Json(sheet).into_response());
        }
        let mut res = ServeFile::new(file)
            .try_call(axum::http::Request::new(Body::empty()))
            .await?;
        // A second window can commit while this request is waiting for an
        // encoder or rendering. Check every preview before streaming it.
        load(&s, id, Some(r.revision)).await?;
        if let Some(saved) = r.saved_revision {
            res.headers_mut()
                .insert("x-frameflow-saved-revision", saved.into());
        }
        Ok(res.into_response())
    }
    .await;
    Ok(result?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Export {
    revision: u64,
    rights_confirmed: bool,
    aspect: Option<String>,
    #[serde(default, deserialize_with = "request_id")]
    request_id: Option<Uuid>,
}

// Omitting the key opts into independent exports. An explicit null or typo
// must never silently turn a retry into an independent export.
fn request_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> {
    Uuid::deserialize(d).map(Some)
}

impl Export {
    fn replay(&self, project: Uuid, previous: VideoTask) -> Result<VideoTask> {
        if previous.edit.as_ref().is_some_and(|edit| {
            let canvas = &edit.timeline.aspect;
            let original = edit.source_aspect.as_ref().unwrap_or(canvas);
            edit.project_id == project
                && edit.revision == self.revision
                && self.aspect.as_ref().unwrap_or(original) == canvas
        }) {
            // A later ordinary render can replace this task's default preview.
            // Do not present a different video as the requested export.
            if previous.rendered_path.is_none()
                && !(previous.stage == Stage::Rendering && previous.file_path.is_some())
            {
                return Ok(previous);
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!(
                "request_id 已用于任务 {}，请核对原工程、版本、画幅和后续渲染记录",
                previous.id
            ),
        )
        .into())
    }
}

async fn export(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Export>,
) -> Answer<VideoTask> {
    if !r.rights_confirmed {
        return Err(Error(anyhow::anyhow!(
            "请确认有权使用本次剪辑的素材、声音和文字"
        )));
    }
    // Recover the accepted snapshot even if the editor has advanced since
    // submission. Never apply the old request to a newer revision.
    if let Some(key) = r.request_id
        && let Some(previous) = s.store.export_by_request(key).await
    {
        return Ok(Json(r.replay(id, previous)?));
    }
    let mut timeline = load(&s, id, Some(r.revision)).await?.timeline;
    // Project history and its active canvas must stay unchanged. Validate
    // the derived cut before creating any render job.
    let source_aspect = r
        .aspect
        .clone()
        .filter(|a| *a != timeline.aspect)
        .map(|a| std::mem::replace(&mut timeline.aspect, a));
    let c = ed.cache.catalog(&s, &timeline).await?;
    if timeline.clips.is_empty() {
        return Err(Error(anyhow::anyhow!("主轨为空，请先添加视频或图片")));
    }
    let mut task = VideoTask::new(Stage::Rendering, timeline.title.clone());
    task.request_id = r.request_id;
    task.description = timeline.description.clone();
    task.tags = timeline.tags.clone();
    task.edit = Some(Snapshot {
        project_id: id,
        revision: r.revision,
        source_aspect,
        timeline,
        assets: media::assets(&c),
    });
    // A disconnected HTTP client must not leave a durably registered task
    // without a worker. Finish registration and enqueueing independently.
    let (task, created) = tokio::spawn(start_export(s, ed, c, task))
        .await
        .context("无法启动导出任务")??;
    Ok(Json(if created { task } else { r.replay(id, task)? }))
}

async fn start_export(
    s: AppState,
    ed: Editor,
    c: Catalog,
    task: VideoTask,
) -> Result<(VideoTask, bool)> {
    let job = Uuid::parse_str(&task.id).context("任务编号无效")?;
    let count = task
        .edit
        .as_ref()
        .context("缺少时间线")?
        .timeline
        .clips
        .len();
    let (task, created) = s.store.register_export(task).await?;
    if !created {
        return Ok((task, false));
    }
    let done = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = oneshot::channel();
    ed.jobs.lock().await.insert(
        job,
        Job {
            done: done.clone(),
            count,
            cancel: Some(tx),
        },
    );
    let mut child = task.clone();
    tokio::spawn(async move {
        let work = s
            .config
            .data_dir
            .join("renders")
            .join(format!("timeline-{job}"));
        let dest = s.config.data_dir.join("media").join(format!("{job}.mp4"));
        let encode = async {
            let _permit = ed.encoders.acquire().await.context("渲染已关闭")?;
            fs::create_dir(&work).await?;
            let t = &child.edit.as_ref().context("缺少时间线")?.timeline;
            render::encode(&s.config, t, &c, &work, render::Output::Export, &done).await
        };
        let result = tokio::select! {
            biased;
            _=rx=>Err(anyhow::anyhow!("已取消导出，剪辑工程已保留")),
            result=encode=>result,
        };
        ed.jobs.lock().await.remove(&job);
        let result = async {
            result?;
            fs::rename(work.join("result.mp4"), &dest)
                .await
                .context("无法保存成片")
        }
        .await;
        drop(Scratch(work));
        match result {
            Ok(()) => {
                child.file_path = Some(dest.display().to_string());
                child.stage = Stage::Ready;
            }
            Err(e) => {
                child.stage = Stage::Failed;
                child.last_error = Some(format!("{e:#}"));
            }
        }
        if let Err(e) = s.store.save(child).await {
            tracing::error!(%e,"saving timeline export failed");
        }
    });
    Ok((task, true))
}
async fn progress(Extension(ed): Extension<Editor>, Path(id): Path<Uuid>) -> Answer {
    let jobs = ed.jobs.lock().await;
    Ok(Json(match jobs.get(&id) {
        Some(j) => json!({"active":true,"done":j.done.load(Ordering::Relaxed),"count":j.count}),
        None => json!({"active":false}),
    }))
}
async fn cancel(Extension(ed): Extension<Editor>, Path(id): Path<Uuid>) -> Answer {
    let mut jobs = ed.jobs.lock().await;
    let sent = jobs
        .get_mut(&id)
        .and_then(|j| j.cancel.take())
        .is_some_and(|tx| tx.send(()).is_ok());
    Ok(Json(json!({"cancelled":sent})))
}
