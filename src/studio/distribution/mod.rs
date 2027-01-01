//! First-party publication queue. Each attempt lives on the video task and is
//! saved before touching a creator page. A restart never replays an attempt.
mod accounts;
mod browser;
pub(super) use browser::DrawingStage;
mod driver;
mod sites;
#[cfg(test)]
mod tests;

use super::{Answer, AppState, Stage, VideoTask};
pub(crate) use accounts::Publisher;
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sites::site;
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/accounts", get(accounts::list).post(accounts::add))
        .route(
            "/accounts/{id}",
            put(accounts::edit).delete(accounts::remove),
        )
        .route("/accounts/{id}/{page}", post(accounts::open))
        .route("/deliveries", get(history))
        .route("/{id}/dispatch", post(dispatch))
        .route("/{id}/deliveries/{job}/cancel", post(cancel))
        .route("/{id}/receipts", post(refresh))
        .route("/{id}/receipts/{job}", post(resolve))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Assist,
    Draft,
    Publish,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Statement {
    #[default]
    AiGenerated,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Delivery {
    platform: String,
    // Old tasks used "phone" for an external account label. They are read-only
    // history, never matched to new profiles or sent to another application.
    #[serde(default, alias = "phone")]
    label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account_id: Option<Uuid>,
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    creative_statement: Statement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<DateTime<Utc>>,
    status: String,
    message: String,
    job_id: Option<String>,
    work_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<bool>,
}

impl Delivery {
    fn update(&mut self, status: &str, msg: impl Into<String>) {
        self.status = status.to_owned();
        self.message = msg.into();
        self.updated_at = Some(Utc::now());
    }
    fn pending(&self) -> bool {
        self.account_id.is_some()
            && matches!(self.status.as_str(), "review" | "unknown" | "submitted")
    }
    fn job(&self) -> Result<Uuid> {
        self.job_id
            .as_ref()
            .context("缺少分发编号")?
            .parse()
            .context("分发编号无效")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    account_id: Uuid,
    platform: String,
    label: String,
    title: Option<String>,
    description: Option<String>,
    tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(super) struct Submit {
    targets: Vec<Target>,
    confirm_publish: bool,
    pub(super) rights_confirmed: bool,
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    creative_statement: Statement,
}

impl Submit {
    pub(super) fn check_ai(&self, local_only: bool) -> Result<()> {
        ensure!(
            local_only
                || self.targets.is_empty()
                || self.creative_statement == Statement::AiGenerated,
            "AI 创作成片须保留 AI 生成声明"
        );
        Ok(())
    }
    pub(super) async fn validate(&self, s: &AppState, task: &VideoTask) -> Result<Vec<Delivery>> {
        if self.targets.is_empty() {
            return Ok(Vec::new());
        }
        ensure!(
            self.confirm_publish && self.rights_confirmed,
            "请确认本次分发的账号和作品授权"
        );
        ensure!(self.targets.len() <= 16, "每次最多选择 16 个账号");
        let prior = &task.deliveries;
        let mut rows = Vec::new();
        for (i, target) in self.targets.iter().enumerate() {
            let id = target.account_id;
            site(&target.platform)?;
            let a = accounts::active(s, id).await?;
            let title = target.title.as_deref().unwrap_or(&task.title).trim();
            let description = target
                .description
                .as_deref()
                .unwrap_or(&task.description)
                .trim();
            let tags = target.tags.as_ref().unwrap_or(&task.tags);
            ensure!(
                !title.is_empty()
                    && title.chars().count() <= 120
                    && !title.contains(char::is_control),
                "「{}」的标题需为 1–120 字的单行文字",
                a.label
            );
            ensure!(
                description.chars().count() <= 3000
                    && tags.len() <= 30
                    && tags.iter().all(|tag| !tag.trim().is_empty()
                        && tag.chars().count() <= 60
                        && !tag.contains(char::is_control)),
                "「{}」的简介最多 3000 字，话题最多 30 个且每个为 1–60 字",
                a.label
            );
            ensure!(
                a.platform == target.platform && a.label == target.label,
                "账号已变化，请刷新后重新确认"
            );
            ensure!(
                a.platform != "douyin" || title.chars().count() <= 30,
                "抖音「{}」的标题限 30 字，请在该账号下精简标题",
                a.label
            );
            ensure!(
                !self.targets[..i].iter().any(|t| t.account_id == id),
                "请勿重复选择同一个账号"
            );
            ensure!(
                !prior.iter().any(|d| d.account_id == Some(id)
                    && !matches!(d.status.as_str(), "failed" | "not_sent" | "cancelled")),
                "该账号已分发或结果待核对，请先查看分发记录，已避免重复提交"
            );
            let now = Utc::now();
            rows.push(Delivery {
                account_id: Some(id),
                platform: a.platform,
                label: a.label,
                mode: self.mode,
                creative_statement: self.creative_statement,
                title: Some(title.to_owned()),
                description: Some(description.to_owned()),
                tags: Some(tags.clone()),
                created_at: Some(now),
                updated_at: Some(now),
                status: "waiting".into(),
                message: "排队等待分发".into(),
                job_id: Some(Uuid::new_v4().to_string()),
                work_url: None,
                draft: None,
            });
        }
        Ok(rows)
    }
}

pub fn has_unfinished_deliveries(task: &VideoTask) -> bool {
    task.deliveries
        .iter()
        .any(|d| matches!(d.status.as_str(), "waiting" | "sending"))
}

pub(super) fn render_failed(task: &mut VideoTask) {
    for d in task.deliveries.iter_mut().filter(|d| d.status == "waiting") {
        d.update("failed", "合成失败，未开始上传");
    }
}

#[derive(Default, Deserialize)]
struct History {
    account_id: Option<Uuid>,
}

// Avoid sending video analysis, transcripts and editing projects on each poll.
async fn history(
    State(s): State<AppState>,
    Query(filter): Query<History>,
) -> Json<Vec<serde_json::Value>> {
    let mut result = Vec::new();
    for mut task in s.store.list().await {
        if let Some(id) = filter.account_id {
            task.deliveries.retain(|d| d.account_id == Some(id));
        }
        if !task.deliveries.is_empty() {
            result.push(serde_json::json!({
                "id":task.id, "stage":task.stage, "title":task.title,
                "updated_at":task.updated_at, "deliveries":task.deliveries
            }));
        }
    }
    Json(result)
}

// Job IDs are single-use. Claiming and cancelling the same row are serialized
// by the store, so a successful cancellation always means no file was sent.
async fn cancel(
    State(s): State<AppState>,
    Path((id, job)): Path<(String, Uuid)>,
) -> Answer<VideoTask> {
    let task = s
        .store
        .update(&id, |t| {
            let d = t
                .deliveries
                .iter_mut()
                .find(|d| d.account_id.is_some() && d.job().ok() == Some(job))
                .context("找不到该分发记录")?;
            ensure!(
                d.status == "waiting",
                "只能取消还在排队的分发，请刷新查看回执"
            );
            d.update("cancelled", "已取消，未开始上传");
            Ok(true)
        })
        .await?
        .context("未取消分发")?;
    s.publisher.cancelled.notify_waiters();
    Ok(Json(task))
}

pub fn interrupt(task: &mut VideoTask) {
    for d in &mut task.deliveries {
        match d.status.as_str() {
            "sending" => d.update("unknown", "分发时服务中断，请核对平台记录，勿重复提交"),
            "waiting" => d.update("failed", "服务中断，尚未开始上传"),
            _ => (),
        }
    }
    if task.file_path.is_none() && (task.production.is_some() || task.stage == Stage::Rendering) {
        task.stage = Stage::Failed;
        task.last_error = Some("合成中断，未上传。请重新合成。".into());
    } else {
        task.stage = task.resting_stage();
        task.last_error = Some("分发中断，请核对各账号回执。不会自动重发。".into());
    }
}

async fn existing(s: &AppState, id: &str) -> Result<VideoTask> {
    let t = s.store.get(id).await.context("找不到视频任务")?;
    ensure!(
        t.file_path.is_some()
            && !matches!(
                t.stage,
                Stage::Distributing
                    | Stage::Rendering
                    | Stage::Analyzing
                    | Stage::Packaging
                    | Stage::Failed
            ),
        "视频正在处理或不可用"
    );
    Ok(t)
}

#[derive(Deserialize)]
struct Dispatch {
    expected_updated_at: DateTime<Utc>,
    #[serde(flatten)]
    submit: Submit,
}

async fn dispatch(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<Dispatch>,
) -> Answer<VideoTask> {
    let mut task = existing(&s, &id).await?;
    let checked = async {
        ensure!(
            r.expected_updated_at == task.updated_at && !r.submit.targets.is_empty(),
            "请刷新任务并确认分发账号"
        );
        r.submit.check_ai(
            task.production.as_ref().is_none_or(|p| p.local_only)
                && !task
                    .edit
                    .as_ref()
                    .is_some_and(|edit| edit.assets.iter().any(|asset| asset.ai_generated)),
        )?;
        let rows = r.submit.validate(&s, &task).await?;
        driver::Media::load(&s, &task).await?;
        task.deliveries.extend(rows);
        task.stage = Stage::Distributing;
        task.last_error = None;
        s.store.save(task).await
    }
    .await?;
    tokio::spawn(send(s, checked.clone()));
    Ok(Json(checked))
}

pub(super) async fn send(s: AppState, task: VideoTask) {
    let id = task.id.clone();
    if let Err(e) = run(&s, task).await {
        tracing::error!(%e,"distribution interrupted");
        if let Err(error) = s
            .store
            .update(&id, |t| {
                if t.stage != Stage::Distributing {
                    return Ok(false);
                }
                interrupt(t);
                Ok(true)
            })
            .await
        {
            tracing::error!(%error, "could not persist interrupted deliveries");
        }
    }
}

async fn run(s: &AppState, task: VideoTask) -> Result<()> {
    let media = driver::Media::load(s, &task).await?;
    'jobs: for row in task.deliveries.iter().filter(|d| d.status == "waiting") {
        let id = row.account_id.context("找不到账号")?;
        let job = row.job()?;
        let handle = s.publisher.handle(id).await;
        let mut lock = std::pin::pin!(handle.lock());
        let mut browser = loop {
            let cancelled = s.publisher.cancelled.notified();
            let current = s.store.get(&task.id).await.context("任务已移除")?;
            if !current
                .deliveries
                .iter()
                .any(|d| d.job_id == row.job_id && d.status == "waiting")
            {
                continue 'jobs;
            }
            tokio::select! {
                guard = &mut lock => break guard,
                _ = cancelled => continue,
            }
        };
        let Some(mut latest) = s
            .store
            .update(&task.id, |t| {
                let Some(d) = t
                    .deliveries
                    .iter_mut()
                    .find(|d| d.job().ok() == Some(job) && d.status == "waiting")
                else {
                    return Ok(false);
                };
                d.update("sending", "正在打开发布页并填写作品");
                Ok(true)
            })
            .await?
        else {
            continue;
        };
        let d = latest
            .deliveries
            .iter_mut()
            .find(|d| d.job_id == row.job_id)
            .context("分发记录已移除")?;
        let mut touched = false;
        let attempt = async {
            let account = accounts::active(s, id).await?;
            ensure!(
                account.platform == d.platform && account.label == d.label,
                "账号已变化，请重新确认"
            );
            let site = s.publisher.creator(&d.platform)?;
            let profile = accounts::profile(s, id);
            let mut tab = browser.new_page(&profile, site.upload, Some(job)).await?;
            driver::deliver(&mut tab, &site, &media, d, &mut touched).await
        }
        .await;
        if let Err(e) = attempt {
            if touched {
                d.update("unknown", format!("{e}。请先核对创作者平台，未自动重发"));
            } else {
                d.update("failed", format!("未上传。{e}"));
            }
        }
        s.store
            .update(&task.id, |t| {
                let current = t
                    .deliveries
                    .iter_mut()
                    .find(|r| r.job_id == d.job_id && r.status == "sending")
                    .context("分发记录已变化")?;
                *current = d.clone();
                Ok(true)
            })
            .await?;
    }
    s.store
        .update(&task.id, |t| {
            ensure!(!has_unfinished_deliveries(t), "仍有未完成的分发");
            t.stage = t.resting_stage();
            t.last_error = None;
            Ok(true)
        })
        .await?;
    Ok(())
}

async fn refresh(State(s): State<AppState>, Path(id): Path<String>) -> Answer<VideoTask> {
    let mut task = existing(&s, &id).await?;
    let mut changed = false;
    for d in task.deliveries.iter_mut().filter(|d| d.pending()) {
        let Some(account) = d.account_id else {
            continue;
        };
        let handle = s.publisher.handle(account).await;
        let Ok(mut browser) = handle.try_lock() else {
            continue;
        };
        if let Ok(mut tab) = browser.resume(d.job()?).await {
            changed |= driver::check_result(&mut tab, &s.publisher.creator(&d.platform)?, d)
                .await
                .unwrap_or(false);
        }
    }
    if changed {
        task = s.store.save(task).await?;
    }
    Ok(Json(task))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    expected_updated_at: DateTime<Utc>,
    verified: bool,
    result: String,
    work_url: Option<String>,
}

async fn resolve(
    State(s): State<AppState>,
    Path((id, job)): Path<(String, Uuid)>,
    Json(r): Json<Resolution>,
) -> Answer<VideoTask> {
    let mut task = existing(&s, &id).await?;
    let check = async {
        ensure!(
            r.expected_updated_at == task.updated_at && r.verified,
            "请刷新后确认已在平台核实结果"
        );
        let d = task
            .deliveries
            .iter_mut()
            .find(|d| d.pending() && d.job().ok() == Some(job))
            .context("没有可核对的记录")?;
        let note = match r.result.as_str() {
            "success" => "已人工核实发布成功",
            "draft" => "已人工核实存入平台草稿",
            "not_sent" => "已人工核实未提交，可重新分发",
            _ => anyhow::bail!("无效的核对结果"),
        };
        if let Some(url) = r.work_url.filter(|v| !v.trim().is_empty()) {
            ensure!(r.result == "success", "只有发布成功可以填写作品链接");
            d.work_url = Some(
                site(&d.platform)?
                    .work_link(url.trim())
                    .context("请使用该平台的 HTTPS 作品链接")?,
            );
        }
        d.update(&r.result, note);
        s.store.save(task).await
    }
    .await?;
    Ok(Json(check))
}
