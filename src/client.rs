use std::{fmt, path::Path, time::Duration};

use anyhow::{Context, Result, bail};
use frameflow::{Stage, TaskPage, TaskSummary};
use reqwest::{Client, multipart};
use serde_json::{Value, json};
use tokio::fs;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

#[path = "client/audio.rs"]
mod audio;
#[path = "client/download.rs"]
mod download;
#[path = "client/trials.rs"]
mod trials;
pub use audio::AudioOptions;
pub use trials::{ComparisonQuery, trial_summary};

/// The same standalone operating guide is available to both clients offline.
pub const AGENT_SKILL: &str = include_str!("../.agents/skills/frameflow/SKILL.md");

/// The stickman director guide is also available without a running server.
pub const STICKMAN_SKILL: &str =
    include_str!("../.agents/skills/directing-stickman-videos/SKILL.md");

#[derive(Debug, Default, clap::Args, serde::Serialize, serde::Deserialize)]
pub struct TimelineQuery {
    /// Return a summary, transcript, clips, layers, private reviews or named versions.
    #[arg(long, requires = "id", value_parser = ["full", "summary", "transcript", "clips", "layers", "reviews", "versions"])]
    view: Option<String>,
    /// Inspect a named cut from --view versions without restoring it. Defaults to summary.
    #[arg(long, requires = "revision", conflicts_with_all = ["proposal", "review_id", "review_number"], value_parser = clap::value_parser!(u64).range(1..))]
    saved_revision: Option<u64>,
    /// Read just one private review by UUID. Implies --view reviews.
    #[arg(long, requires = "id")]
    review_id: Option<Uuid>,
    /// Read one private review by its project-local number (e.g. 3 for #03).
    #[arg(long, requires = "id", conflicts_with = "review_id", value_parser = clap::value_parser!(u32).range(1..))]
    review_number: Option<u32>,
    /// Find a literal substring in the transcript, or in notes with --view reviews.
    #[arg(long, requires = "id")]
    query: Option<String>,
    /// Zero-based offset in the filtered result. Pagination alone selects transcript.
    #[arg(long, requires = "id")]
    offset: Option<u64>,
    /// Page size, 1–100 (default 20).
    #[arg(long, requires = "id", value_parser = clap::value_parser!(u64).range(1..=100))]
    limit: Option<u64>,
    /// Reject a page if the project changed since the previous read.
    #[arg(long, requires = "id", value_parser = clap::value_parser!(u64).range(1..))]
    pub revision: Option<u64>,
}

fn compact_timeline(data: &Value, dry_run: bool) -> bool {
    data["dry_run"] == dry_run
        && ["frames", "clip_count", "layer_count", "line_count"]
            .iter()
            .all(|k| data[*k].is_u64())
        && [
            "timeline",
            "transcript",
            "assets",
            "versions",
            "review_pins",
            "reviews",
            "speech_groups",
        ]
        .iter()
        .all(|k| data.get(*k).is_none())
}

impl TimelineQuery {
    // Mirror the server's implicit views. Pre-pagination servers ignore GET
    // selectors and return a full timeline, including every spoken line.
    fn matches_view(&self, data: &Value, proposed: bool) -> bool {
        let single = self.review_id.is_some() || self.review_number.is_some();
        let paged = self.query.is_some() || self.limit.is_some() || self.offset.is_some();
        let view = self.view.as_deref().unwrap_or(if single {
            "reviews"
        } else if paged {
            "transcript"
        } else if proposed {
            "summary"
        } else {
            "full"
        });
        if view == "full" {
            return !single
                && !paged
                && data["timeline"].is_object()
                && data["transcript"].is_array();
        }
        if !compact_timeline(data, proposed) {
            return false;
        }
        if view == "summary" {
            return !single && !paged && data.get("items").is_none();
        }
        let (Some(items), Some(total)) = (data["items"].as_array(), data["total"].as_u64()) else {
            return false;
        };
        let offset = self.offset.unwrap_or(0);
        let count = self.limit.unwrap_or(20).min(total.saturating_sub(offset));
        if data["offset"] != offset
            || items.len() as u64 != count
            || data["next_offset"] != json!((offset + count < total).then_some(offset + count))
            || (single && (view != "reviews" || total > 1))
        {
            return false;
        }
        let query = self.query.as_deref().unwrap_or("").trim().to_lowercase();
        items.iter().all(|row| {
            if !query.is_empty()
                && !row["text"]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(&query))
            {
                return false;
            }
            match view {
                "reviews" => {
                    row["request_version"].is_u64()
                        && row["id"].is_string()
                        && self.review_id.is_none_or(|id| row["id"] == json!(id))
                        && self
                            .review_number
                            .is_none_or(|number| row["number"] == number)
                }
                "transcript" => row["line"].is_u64() && row["text"].is_string(),
                "clips" => row["clip"].is_u64(),
                "layers" => row["index"].is_u64() && row["item"].is_object(),
                "versions" => row["revision"].is_u64() && row["name"].is_string(),
                _ => false,
            }
        })
    }
}

#[derive(Debug)]
enum ClientError {
    Http(u16, String),
    InvalidResponse(&'static str),
    InvalidWriteSummary(Uuid),
    WaitTimeout(Uuid),
    TaskFailed(Uuid, String),
    OutputUnavailable(Uuid, String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(status, message) => write!(f, "HTTP {status}: {message}"),
            Self::InvalidResponse(expected) => write!(
                f,
                "Unexpected frameflow response. Expected {expected}. Check FRAMEFLOW_URL and the service port"
            ),
            Self::InvalidWriteSummary(id) => write!(
                f,
                "Unexpected timeline summary. Check project {id} before repeating the write"
            ),
            Self::WaitTimeout(id) => write!(
                f,
                "Wait timed out for task {id}. Resume waiting with this ID. No cancellation was sent."
            ),
            Self::TaskFailed(id, message) => write!(f, "Task {id} failed: {message}"),
            Self::OutputUnavailable(id, message) => write!(f, "Task {id}: {message}"),
        }
    }
}

impl std::error::Error for ClientError {}

#[derive(Debug)]
struct SubmittingExport(Uuid);

impl fmt::Display for SubmittingExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Could not confirm export request {}", self.0)
    }
}

// Preserve an already accepted job's ID even if the service drops out during
// a status read. Retrying a submission can create a second export.
#[derive(Debug)]
struct CheckingTask(Uuid);

#[derive(Debug)]
struct WaitingForRender;

impl fmt::Display for WaitingForRender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Waiting for the latest render (--latest-render)")
    }
}

impl fmt::Display for CheckingTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Could not check task {}. Resume waiting with this ID",
            self.0
        )
    }
}

/// Stable error fields shared by MCP and CLI. Keep the original message for people.
pub fn error_details(error: &anyhow::Error) -> Value {
    let mut details = json!({"message":format!("{error:#}")});
    let (code, hint) = match error.downcast_ref::<ClientError>() {
        Some(ClientError::Http(status, _)) => {
            details["http_status"] = json!(status);
            match status {
                409 => (
                    "conflict",
                    "Read the latest task or timeline and review it before retrying. Do not replay writes blindly.",
                ),
                404 => ("not_found", "Check the ID, server and data directory."),
                400 | 422 => (
                    "invalid_request",
                    "Check the arguments and the current resource state.",
                ),
                _ => ("http_error", "Check the server response before retrying."),
            }
        }
        Some(ClientError::InvalidResponse(_)) => (
            "invalid_response",
            "Check FRAMEFLOW_URL and the service port before retrying.",
        ),
        Some(ClientError::InvalidWriteSummary(id)) => {
            details["project_id"] = json!(id);
            (
                "invalid_response",
                "The write may have succeeded. Do not resubmit it. Check the library and project_id with list_timelines or frameflow timeline show.",
            )
        }
        Some(ClientError::WaitTimeout(id)) => {
            details["task_id"] = json!(id);
            (
                "wait_timeout",
                "Use wait_task or frameflow wait with this task_id. Do not submit another job.",
            )
        }
        Some(ClientError::TaskFailed(id, _)) => {
            details["task_id"] = json!(id);
            (
                "task_failed",
                "Inspect get_task or frameflow get and resolve last_error before retrying.",
            )
        }
        Some(ClientError::OutputUnavailable(id, _)) => {
            details["task_id"] = json!(id);
            (
                "output_unavailable",
                "Inspect the full task. Check whether the requested output was created and verify its recorded path in the server data directory.",
            )
        }
        None if error
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|e| e.is_connect()) =>
        {
            (
                "unreachable",
                "Check FRAMEFLOW_URL and the service port. Start frameflow serve if needed.",
            )
        }
        None if error.is::<std::io::Error>() => {
            ("io_error", "Check the local file path and permissions.")
        }
        None if error.is::<reqwest::Error>() => (
            "transport_error",
            "Check the task state before repeating any write.",
        ),
        None => (
            "invalid_arguments",
            "Check the command help or tools/list inputSchema.",
        ),
    };
    details["code"] = json!(code);
    if let Some(CheckingTask(id)) = error.downcast_ref::<CheckingTask>() {
        details["task_id"] = json!(id);
        details["hint"] = json!(format!(
            "{hint} Resume with wait_task or frameflow wait using task_id. Do not resubmit."
        ));
    } else if let Some(audio::CheckingAudio(id)) = error.downcast_ref::<audio::CheckingAudio>() {
        details["audio_id"] = json!(id);
        details["hint"] = json!(
            "Audio already imported. Check the service and FFprobe before retrying the source lookup. Do not upload the file again."
        );
    } else if let Some(SubmittingExport(key)) = error.downcast_ref::<SubmittingExport>() {
        details["request_id"] = json!(key);
        details["hint"] = json!(
            "Check the server and data directory. Use list_tasks with request_id or frameflow list --request-id to find the task. Keep the same request_id for any retry."
        );
    } else {
        details["hint"] = json!(hint);
    }
    if error.is::<WaitingForRender>() {
        details["latest_render"] = json!(true);
        let hint = details["hint"].as_str().unwrap_or_default();
        details["hint"] = json!(format!(
            "{hint} To resume this render use wait_task with latest_render:true or frameflow wait --latest-render."
        ));
    }
    details
}

/// Only continue a proposal against its own project and revision. The server
/// receives operations alone when suggesting, so validate their history here.
pub fn check_trial(proposal: &Value, id: Uuid, revision: u64) -> Result<()> {
    if proposal["project_id"] != json!(id) || proposal["revision"] != revision {
        bail!("trial project or revision mismatch");
    }
    let ops = proposal["ops"]
        .as_array()
        .context("expected a compatible proposal with operations and rounds")?;
    let rounds = proposal["rounds"]
        .as_array()
        .context("missing proposal rounds")?;
    let mut last = 0;
    for round in rounds {
        let end = round["end"].as_u64().context("expected a round end")?;
        let prompt = round["prompt"]
            .as_str()
            .context("expected a round prompt")?;
        if end <= last || prompt.trim().is_empty() || prompt.chars().count() > 1000 {
            bail!("invalid prompt or operation boundary in proposal rounds");
        }
        last = end;
    }
    if ops.is_empty() || last != ops.len() as u64 {
        bail!("proposal rounds must cover all operations");
    }
    Ok(())
}

// Some older handlers ignore summary=true after already creating a project.
// Keep the ID for recovery, without forwarding the transcript or retrying.
fn checked_write_summary(data: Value, id: Uuid, revision: u64, dry_run: bool) -> Result<Value> {
    if data["id"] == json!(id)
        && data["revision"] == revision
        && compact_timeline(&data, dry_run)
        && data.get("items").is_none()
    {
        return Ok(data);
    }
    if dry_run {
        return Err(ClientError::InvalidResponse("a timeline preflight summary").into());
    }
    Err(ClientError::InvalidWriteSummary(id).into())
}

// Deserialize only the summary fields. Never forward extra server data
// (e.g. the full edit, transcript or publish manifest) to an agent.
fn check_task_summary(task: &TaskSummary, latest_render: bool) -> Result<()> {
    let kind = task.output_kind.as_deref();
    if Uuid::parse_str(&task.id).is_err()
        || task.busy != task.stage.busy()
        || (task.render_id.is_some() && kind != Some("render"))
    {
        return Err(ClientError::InvalidResponse("a consistent task summary").into());
    }
    if let Some(path) = &task.output_path {
        if path.as_os_str().is_empty()
            || !matches!(task.stage, Stage::Ready | Stage::Packaged)
            || task.last_error.is_some()
            || task.output_error.is_some()
        {
            return Err(ClientError::InvalidResponse("a completed task output").into());
        }
        if latest_render && kind != Some("render") {
            return Err(ClientError::InvalidResponse("the latest render").into());
        }
        // Older servers can attach request_id to a later transcode.
        if !latest_render && task.request_id.is_some() && kind != Some("timeline_export") {
            return Err(ClientError::InvalidResponse("the original keyed timeline export").into());
        }
    }
    Ok(())
}

#[derive(Clone)]
pub struct FrameflowClient {
    http: Client,
    base_url: String,
}

impl FrameflowClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        let http = Client::builder().build().context("build HTTP client")?;
        Ok(Self { http, base_url })
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        let response = self.http.get(self.url(path)).send().await?;
        self.read_json(response).await
    }

    pub async fn health(&self) -> Result<Value> {
        let health = self.get("/api/health").await.map_err(|err| {
            if err
                .downcast_ref::<reqwest::Error>()
                .is_some_and(|e| e.is_connect())
            {
                err.context(
                    "Cannot reach frameflow. Start 'frameflow serve' or check FRAMEFLOW_URL",
                )
            } else {
                err
            }
        })?;
        if health["status"] != "ok" || !health["data_dir"].is_string() {
            return Err(ClientError::InvalidResponse("health status ok and data_dir").into());
        }
        Ok(health)
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        let response = self.http.post(self.url(path)).json(&body).send().await?;
        self.read_json(response).await
    }

    pub async fn task_page(
        &self,
        stage: Option<&str>,
        request_id: Option<Uuid>,
        limit: u64,
        offset: u64,
    ) -> Result<Value> {
        let response = self
            .http
            .get(self.url("/api/tasks/summary"))
            .query(&[("limit", limit), ("offset", offset)])
            .query(&[("stage", stage)])
            .query(&[("request_id", request_id)])
            .send()
            .await?;
        let page: TaskPage = serde_json::from_value(self.read_json(response).await?)
            .map_err(|_| ClientError::InvalidResponse("a page of task summaries"))?;
        let total = page.total as u64;
        let count = limit.min(total.saturating_sub(offset));
        let end = offset + count;
        if page.offset as u64 != offset
            || page.items.len() as u64 != count
            || page.next_offset.map(|n| n as u64) != (end < total).then_some(end)
        {
            return Err(ClientError::InvalidResponse("a page of task summaries").into());
        }
        if let Some(key) = request_id
            && (total > 1 || page.items.iter().any(|t| t.request_id != Some(key)))
        {
            return Err(ClientError::InvalidResponse("a task page filtered by request_id").into());
        }
        if let Some(stage) = stage {
            let expected: Stage = serde_json::from_value(json!(stage))
                .map_err(|_| ClientError::InvalidResponse("a known task stage"))?;
            if page.items.iter().any(|item| item.stage != expected) {
                return Err(ClientError::InvalidResponse("a task page filtered by stage").into());
            }
        }
        for item in &page.items {
            check_task_summary(item, false)?;
        }
        Ok(serde_json::to_value(page)?)
    }

    pub async fn task_status(
        &self,
        id: Uuid,
        wait_seconds: u64,
        latest_render: bool,
    ) -> Result<Value> {
        let selection = if latest_render {
            "&latest_render=true"
        } else {
            ""
        };
        let data = self
            .get(&format!(
                "/api/tasks/{id}/status?wait_seconds={wait_seconds}{selection}"
            ))
            .await?;
        let task: TaskSummary = serde_json::from_value(data)
            .map_err(|_| ClientError::InvalidResponse("a task summary"))?;
        if task.id != id.to_string() {
            return Err(ClientError::InvalidResponse("the requested task ID").into());
        }
        check_task_summary(&task, latest_render)?;
        let mut summary = serde_json::to_value(&task)?;
        if task.output_path.is_some() {
            let mut url = reqwest::Url::parse(&self.url(&format!("/api/tasks/{id}/preview")))?;
            if matches!(
                task.output_kind.as_deref(),
                Some("timeline_export" | "media")
            ) {
                url.set_query(Some("original=true"));
            } else if let Some(render_id) = task.render_id {
                url.query_pairs_mut()
                    .append_pair("render_id", &render_id.to_string());
            }
            let _ = url.set_username("");
            let _ = url.set_password(None);
            summary["preview_url"] = json!(url.as_str());
        }
        Ok(summary)
    }

    pub async fn wait_task(&self, id: Uuid, seconds: u64, latest_render: bool) -> Result<Value> {
        let result = self.wait_for_output(id, seconds, latest_render).await;
        if latest_render {
            result.context(WaitingForRender)
        } else {
            result
        }
    }

    async fn wait_for_output(&self, id: Uuid, seconds: u64, latest_render: bool) -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ClientError::WaitTimeout(id).into());
            }
            let hold = remaining.as_millis().div_ceil(1000).clamp(1, 30) as u64;
            let task = timeout_at(deadline, self.task_status(id, hold, latest_render))
                .await
                .map_err(|_| ClientError::WaitTimeout(id))?
                .context(CheckingTask(id))?;
            if task["busy"] == true {
                continue;
            }
            // Recovery may leave an idle task with an interruption error.
            if task["stage"] == "failed" || task["last_error"].is_string() {
                let message = task["last_error"].as_str().unwrap_or("unknown failure");
                return Err(ClientError::TaskFailed(id, message.to_owned()).into());
            }
            if let Some(message) = task["output_error"].as_str() {
                return Err(ClientError::OutputUnavailable(id, message.to_owned()).into());
            }
            // Older services can return an idle import or analysis without
            // output_error even when the caller explicitly requested a render.
            if latest_render && !task["output_path"].is_string() {
                return Err(ClientError::OutputUnavailable(
                    id,
                    "No completed transcode is available for this task".into(),
                )
                .into());
            }
            return Ok(task);
        }
    }

    pub async fn maybe_wait(
        &self,
        task: Value,
        seconds: Option<u64>,
        render: bool,
    ) -> Result<Value> {
        let Some(seconds) = seconds else {
            return Ok(task);
        };
        let id = task["id"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or(ClientError::InvalidResponse("a task UUID after submission"))?;
        // Older services do not accept latest_render. Ordinary tasks already
        // default to the latest render, so only keyed exports need the override.
        let latest_render = render && task["request_id"].is_string();
        drop(task);
        self.wait_task(id, seconds, latest_render).await
    }

    pub async fn video_skills(&self) -> Result<Value> {
        self.studio_get("/api/studio/skills").await
    }

    pub async fn stickman_director(&self, request: Value) -> Result<Value> {
        let action = request["action"]
            .as_str()
            .context("missing director action")?
            .to_owned();
        let response = self.studio_post("/api/studio/director", request).await?;
        if response["action"] != action || response["version"] != 1 {
            return Err(ClientError::InvalidResponse("stickman director v1").into());
        }
        Ok(response)
    }

    pub async fn install_skill_materials(&self, pack: &str) -> Result<Value> {
        let mut result = self
            .studio_post("/api/studio/skills/materials", json!({"pack": pack}))
            .await?;
        let items = result["items"]
            .as_array_mut()
            .context("expected a list of installed Skill materials")?;
        for item in items {
            item.as_object_mut()
                .context("expected a material")?
                .remove("signature");
        }
        Ok(result)
    }

    pub async fn trend_sources(&self) -> Result<Value> {
        self.studio_get("/api/studio/trends").await
    }

    pub async fn search_douyin_videos(&self, query: Value) -> Result<Value> {
        self.studio_post("/api/studio/trends/douyin/videos", query)
            .await
    }

    pub async fn trends(&self, query: Value) -> Result<Value> {
        self.studio_post("/api/studio/trends", query).await
    }

    pub async fn accounts(&self) -> Result<Value> {
        self.studio_get("/api/studio/accounts").await
    }

    pub async fn deliveries(&self, account: Option<uuid::Uuid>) -> Result<Value> {
        let query = account
            .map(|id| format!("?account_id={id}"))
            .unwrap_or_default();
        self.studio_get(&format!("/api/studio/deliveries{query}"))
            .await
    }

    pub async fn cancel_delivery(&self, id: uuid::Uuid, job: uuid::Uuid) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/{id}/deliveries/{job}/cancel"),
            json!({}),
        )
        .await
    }

    pub async fn receipts(&self, id: uuid::Uuid) -> Result<Value> {
        self.studio_post(&format!("/api/studio/{id}/receipts"), json!({}))
            .await
    }

    pub async fn dispatch(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        if request["rights_confirmed"] != true || request["confirm_publish"] != true {
            bail!("rights_confirmed and confirm_publish must both be true to upload this video");
        }
        let ids = request["accounts"]
            .as_array()
            .context("expected account IDs")?;
        if !(1..=16).contains(&ids.len()) {
            bail!("select 1 to 16 distribution accounts");
        }
        if !matches!(
            request["mode"].as_str(),
            Some("assist" | "draft" | "publish")
        ) || !matches!(
            request["creative_statement"].as_str(),
            Some("ai_generated" | "none")
        ) {
            bail!("choose an explicit mode and creative_statement");
        }
        let mut copies = match request.get("copies") {
            None | Some(Value::Null) => Default::default(),
            Some(v) => v
                .as_object()
                .context("expected copies keyed by selected account ID")?
                .clone(),
        };
        let registry = self.accounts().await?;
        let rows = registry["accounts"]
            .as_array()
            .context("invalid account registry")?;
        let mut targets = Vec::new();
        for key in ids {
            let row = rows
                .iter()
                .find(|row| row["id"] == *key && row["enabled"] == true)
                .context("unknown or disabled account, refresh the account list")?;
            let mut target =
                json!({"account_id":key,"platform":row["platform"],"label":row["label"]});
            if let Some(copy) = copies.remove(key.as_str().context("expected account UUID")?) {
                for (field, value) in copy.as_object().context("expected a copy object")? {
                    if !matches!(field.as_str(), "title" | "description" | "tags")
                        || value.is_null()
                    {
                        bail!("only title, description and tags can be customized");
                    }
                    target[field] = value.clone();
                }
            }
            targets.push(target);
        }
        if !copies.is_empty() {
            bail!("copies must only reference selected accounts");
        }
        self.studio_post(
            &format!("/api/studio/{id}/dispatch"),
            json!({
                "expected_updated_at":request["expected_updated_at"], "targets":targets,
                "mode":request["mode"], "creative_statement":request["creative_statement"],
                "rights_confirmed":true, "confirm_publish":true
            }),
        )
        .await
    }

    async fn studio_get(&self, path: &str) -> Result<Value> {
        let response = self
            .http
            .get(self.url(path))
            .header("X-Frameflow", "studio")
            .send()
            .await?;
        self.read_json(response).await
    }

    async fn studio_post(&self, path: &str, body: Value) -> Result<Value> {
        let response = self
            .http
            .post(self.url(path))
            .header("X-Frameflow", "studio")
            .json(&body)
            .send()
            .await?;
        self.read_json(response).await
    }

    pub async fn list_timelines(&self) -> Result<Value> {
        self.studio_get("/api/studio/timelines").await
    }

    pub async fn timeline(
        &self,
        id: Uuid,
        query: TimelineQuery,
        ops: Option<Value>,
    ) -> Result<Value> {
        let path = format!("/api/studio/timelines/{id}");
        let proposed = ops.is_some() || query.saved_revision.is_some();
        let request = if let Some(ops) = ops {
            query
                .revision
                .context("a proposed timeline requires revision")?;
            self.http
                .post(self.url(&format!("{path}/inspect")))
                .json(&json!({"ops":ops}))
        } else {
            self.http.get(self.url(&path))
        };
        let response = request
            .header("X-Frameflow", "studio")
            .query(&query)
            .send()
            .await?;
        let data = self.read_json(response).await?;
        if data["id"] != json!(id)
            || !data["revision"].is_u64()
            || query.revision.is_some_and(|r| data["revision"] != r)
            || data["saved_revision"] != json!(query.saved_revision)
            || (data["dry_run"] == true) != proposed
            || !query.matches_view(&data, proposed)
        {
            return Err(ClientError::InvalidResponse(
                "the requested timeline view, revision and dry_run state",
            )
            .into());
        }
        Ok(data)
    }

    pub async fn new_timeline(&self, task: uuid::Uuid, original: bool) -> Result<Value> {
        self.studio_post(
            "/api/studio/timelines",
            json!({"kind":"task","id":task,"original":original}),
        )
        .await
    }

    pub async fn branch_timeline(
        &self,
        id: Uuid,
        revision: u64,
        saved_revision: u64,
        title: Option<&str>,
    ) -> Result<Value> {
        let result = self
            .studio_post(
                "/api/studio/timelines?summary=true",
                json!({"kind":"branch", "id":id, "revision":revision,
                "saved_revision":saved_revision, "title":title}),
            )
            .await?;
        let copy = result["id"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .filter(|copy| *copy != id)
            .ok_or(ClientError::InvalidResponse("a new project ID"))?;
        if result["based_on"] != json!({"id":id,"revision":revision,"version":saved_revision}) {
            return Err(ClientError::InvalidWriteSummary(copy).into());
        }
        checked_write_summary(result, copy, 1, false)
    }

    pub async fn edit_timeline(&self, id: uuid::Uuid, changes: Value) -> Result<Value> {
        let summary = changes["summary"] == true;
        let dry_run = changes["dry_run"] == true;
        let revision = changes["revision"]
            .as_u64()
            .context("expected a revision")?;
        let result = self
            .studio_post(&format!("/api/studio/timelines/{id}"), changes)
            .await?;
        if summary {
            let expected = if dry_run {
                revision
            } else {
                revision.saturating_add(1)
            };
            return checked_write_summary(result, id, expected, dry_run);
        }
        Ok(result)
    }

    pub async fn review_timeline(
        &self,
        id: Uuid,
        revision: u64,
        review: Value,
        dry_run: bool,
    ) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/timelines/{id}/reviews"),
            json!({"revision":revision,"review":review,"dry_run":dry_run}),
        )
        .await
    }

    /// MCP and CLI share the same sampled JPEG contract. Full CLI previews
    /// stream into a new file without buffering an entire video in memory.
    pub async fn preview_timeline(
        &self,
        id: Uuid,
        body: Value,
        output: Option<&Path>,
    ) -> Result<Value> {
        let path = format!("/api/studio/timelines/{id}/preview");
        if output.is_none() || body.get("review").is_some() || body.get("sample_frames").is_some() {
            use base64::{Engine, engine::general_purpose::STANDARD};
            if let Some(dst) = output {
                if !dst.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
                }) {
                    bail!("choose a new .jpg or .jpeg contact sheet");
                }
                if dst.try_exists()? {
                    bail!("preview output already exists: {}", dst.display());
                }
            }
            let revision = body["revision"].as_u64().context("expected a revision")?;
            let review = body["review"].clone();
            let saved = body["saved_revision"].clone();
            let requested = body["sample_frames"].clone();
            let mut sheet = self.studio_post(&path, body).await?;
            if !sheet["jpeg_base64"].is_string()
                || sheet["id"] != json!(id)
                || sheet["revision"] != revision
                || sheet["saved_revision"] != saved
                || sheet["review"] != review
                || (requested.as_array().is_some_and(|v| !v.is_empty())
                    && sheet["sample_frames"] != requested)
            {
                return Err(ClientError::InvalidResponse("a timeline preview image").into());
            }
            if let Some(dst) = output {
                use std::io::Write;
                let dst = std::path::absolute(dst)?;
                let fields = sheet.as_object_mut().context("expected a preview object")?;
                let encoded = fields.remove("jpeg_base64").context("missing JPEG")?;
                let data = STANDARD.decode(encoded.as_str().context("expected a JPEG string")?)?;
                if !data.starts_with(&[0xff, 0xd8]) || !data.ends_with(&[0xff, 0xd9]) {
                    return Err(ClientError::InvalidResponse("a JPEG preview image").into());
                }
                let mut file =
                    tempfile::NamedTempFile::new_in(dst.parent().context("choose a file name")?)?;
                file.write_all(&data)?;
                file.persist_noclobber(&dst).map_err(|e| e.error)?;
                sheet["output_path"] = json!(dst);
                sheet["bytes"] = json!(data.len());
            }
            return Ok(sheet);
        }
        let output = std::path::absolute(output.context("missing preview destination")?)?;
        if !output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
        {
            bail!("choose an .mp4 preview output");
        }
        if output.try_exists()? {
            bail!("preview output already exists: {}", output.display());
        }
        let response = self
            .http
            .post(self.url(&path))
            .header("X-Frameflow", "studio")
            .json(&body)
            .send()
            .await?;
        if let Some(saved) = body["saved_revision"].as_u64()
            && response.status().is_success()
            && response
                .headers()
                .get("x-frameflow-saved-revision")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                != Some(saved)
        {
            return Err(ClientError::InvalidResponse("the requested named preview").into());
        }
        let bytes = self
            .download(response, &output, download::Kind::Preview)
            .await?;
        let mut result =
            json!({"id":id,"revision":body["revision"],"output_path":output,"bytes":bytes});
        if let Some(saved) = body.get("saved_revision") {
            result["saved_revision"] = saved.clone();
        }
        Ok(result)
    }

    pub async fn suggest_edit(&self, id: Uuid, mut request: Value) -> Result<Value> {
        let revision = request["revision"]
            .as_u64()
            .context("expected a revision")?;
        let prompt = request["prompt"].clone();
        let rounds = if request["prior"].is_object() {
            let mut prior = request["prior"].take();
            check_trial(&prior, id, revision)?;
            request["prior"] = prior["ops"].take();
            Some(prior["rounds"].take())
        } else if request["prior"].as_array().is_some_and(Vec::is_empty) {
            Some(json!([]))
        } else {
            // A legacy MCP caller supplied only operations, with no previous
            // prompts. Don't attribute those operations to the new prompt.
            None
        };
        let mut result = self
            .studio_post(&format!("/api/studio/timelines/{id}/suggest"), request)
            .await?;
        if let Some(Value::Array(mut rounds)) = rounds {
            let end = result["ops"]
                .as_array()
                .context("expected suggested operations")?
                .len();
            rounds.push(json!({"prompt":prompt,"end":end}));
            result["rounds"] = Value::Array(rounds);
        }
        Ok(result)
    }

    pub async fn trials(&self, id: uuid::Uuid, trial: Option<uuid::Uuid>) -> Result<Value> {
        let mut path = format!("/api/studio/timelines/{id}/trials");
        if let Some(trial) = trial {
            path.push_str(&format!("/{trial}"));
        }
        let data = self.studio_get(&path).await?;
        if let Some(key) = trial
            && (data["project_id"] != json!(id)
                || data["trial"]["id"] != json!(key)
                || !data["revision"].is_u64()
                || data["trial"]["compatible"] != data["ops"].is_array())
        {
            return Err(ClientError::InvalidResponse("the requested saved trial").into());
        }
        Ok(data)
    }

    pub async fn compare_trials(
        &self,
        id: uuid::Uuid,
        a: uuid::Uuid,
        b: uuid::Uuid,
        query: ComparisonQuery,
    ) -> Result<Value> {
        let data = self
            .studio_get(&format!(
                "/api/studio/timelines/{id}/trials/{a}/compare/{b}"
            ))
            .await?;
        if data["project_id"] != json!(id)
            || data["a"]["trial"]["id"] != json!(a)
            || data["b"]["trial"]["id"] != json!(b)
        {
            return Err(ClientError::InvalidResponse("the requested pair of trials").into());
        }
        query.select(data)
    }

    pub async fn save_trial(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        self.studio_post(&format!("/api/studio/timelines/{id}/trials"), request)
            .await
    }

    pub async fn inspect_cleanup(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        self.studio_post(&format!("/api/studio/timelines/{id}/cleanup"), request)
            .await
    }

    pub async fn phrase_timing(
        &self,
        id: uuid::Uuid,
        revision: u64,
        line: u64,
        language: &str,
    ) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/timelines/{id}/phrase"),
            json!({"revision":revision, "line":line, "language":language, "align":true}),
        )
        .await
    }

    pub async fn transcribe_timeline(
        &self,
        id: uuid::Uuid,
        revision: u64,
        language: &str,
    ) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/timelines/{id}/transcribe"),
            json!({"revision":revision,"language":language}),
        )
        .await
    }

    pub async fn export_timeline(
        &self,
        id: uuid::Uuid,
        revision: u64,
        aspect: Option<&str>,
        request_id: Option<Uuid>,
    ) -> Result<Value> {
        let mut body = json!({"revision":revision,"rights_confirmed":true,"aspect":aspect});
        if let Some(key) = request_id {
            body["request_id"] = json!(key);
        }
        let result = self
            .studio_post(&format!("/api/studio/timelines/{id}/export"), body)
            .await;
        let Some(key) = request_id else { return result };
        let task = result.map_err(|error| match error.downcast_ref::<ClientError>() {
            Some(ClientError::Http(400..=499, _)) => error,
            _ => error.context(SubmittingExport(key)),
        })?;
        if task["request_id"] != json!(key)
            || !task["id"]
                .as_str()
                .is_some_and(|s| Uuid::parse_str(s).is_ok())
        {
            return Err(ClientError::InvalidResponse(
                "an export task with the same request_id",
            ))
            .context(SubmittingExport(key));
        }
        Ok(task)
    }

    pub async fn measure_videos(&self, references: &[String], source: &str) -> Result<Value> {
        self.studio_post(
            "/api/studio/skills/measure",
            json!({"references":references,"source":source}),
        )
        .await
    }

    pub async fn study_videos(
        &self,
        references: &[String],
        consent: bool,
        transcribe: bool,
        listen: bool,
    ) -> Result<Value> {
        if !consent {
            bail!("model_consent must be true to send reference samples to the configured model");
        }
        self.studio_post(
            "/api/studio/style",
            json!({ "references": references,
            "consent": true, "transcribe": transcribe, "listen": listen }),
        )
        .await
    }

    pub async fn save_video_skill(
        &self,
        references: &[String],
        draft: &Value,
        level: &str,
        aspect: &str,
    ) -> Result<Value> {
        self.studio_post(
            "/api/studio/skills",
            json!({ "references": references,
            "rules": draft["rules"], "timing":draft.get("timing"), "markers":draft.get("markers"),
            "level": level, "aspect": aspect }),
        )
        .await
    }

    pub async fn plan_with_skill(
        &self,
        id: &str,
        topic: &str,
        notes: &str,
        consent: bool,
    ) -> Result<Value> {
        if !consent {
            bail!("model_consent must be true to send the skill and topic to the configured model");
        }
        let entries = self.video_skills().await?;
        let entry = entries
            .as_array()
            .and_then(|a| a.iter().find(|e| e["id"] == id))
            .context("unknown video skill")?;
        self.studio_post(
            "/api/studio/plan",
            json!({ "skill":{"id":id,"revision":entry["revision"]},
            "topic":topic, "notes":notes, "level":entry["level"], "aspect":entry["aspect"] }),
        )
        .await
    }

    pub async fn materials(&self, query: Option<&str>, limit: u64, offset: u64) -> Result<Value> {
        let response = self
            .http
            .get(self.url("/api/materials/summary"))
            .query(&[("query", query)])
            .query(&[("limit", limit), ("offset", offset)])
            .send()
            .await?;
        self.read_json(response).await
    }

    async fn upload_form(file: &Path) -> Result<multipart::Form> {
        // Stream large originals from disk. The editor accepts multi-GiB files.
        let part = multipart::Part::file(file)
            .await
            .with_context(|| format!("open media file {}", file.display()))?;
        Ok(multipart::Form::new()
            .text("rights_confirmed", "true")
            .part("file", part))
    }

    pub async fn import_material(&self, file: &Path, credit: Option<&str>) -> Result<Value> {
        let mut form = Self::upload_form(file).await?;
        if let Some(credit) = credit {
            form = form.text("credit", credit.to_owned());
        }
        let response = self
            .http
            .post(self.url("/api/materials"))
            .multipart(form)
            .send()
            .await?;
        let mut result = self.read_json(response).await?;
        let Some(material) = result
            .as_object_mut()
            .filter(|m| m.get("id").is_some_and(Value::is_string))
        else {
            return Err(ClientError::InvalidResponse("a material ID").into());
        };
        material.remove("signature");
        Ok(result)
    }

    pub async fn import_video(
        &self,
        file: &Path,
        title: Option<&str>,
        description: &str,
        tags: &[String],
    ) -> Result<Value> {
        let mut form = Self::upload_form(file).await?;
        if let Some(title) = title {
            form = form.text("title", title.to_owned());
        }
        if !description.is_empty() {
            form = form.text("description", description.to_owned());
        }
        if !tags.is_empty() {
            form = form.text("tags", tags.join(","));
        }
        let response = self
            .http
            .post(self.url("/api/import"))
            .multipart(form)
            .send()
            .await?;
        self.read_json(response).await
    }

    pub async fn set_covers(
        &self,
        id: &str,
        portrait: Option<&Path>,
        landscape: Option<&Path>,
    ) -> Result<Value> {
        uuid::Uuid::parse_str(id).context("expected a task UUID")?;
        if portrait.is_none() && landscape.is_none() {
            bail!("choose at least one cover");
        }
        let mut form = multipart::Form::new();
        for (key, file) in [("3x4", portrait), ("4x3", landscape)] {
            if let Some(file) = file {
                if fs::metadata(file).await?.len() > 10 * 1024 * 1024 {
                    bail!("cover is larger than 10 MiB");
                }
                let data = fs::read(file)
                    .await
                    .with_context(|| format!("read cover {}", file.display()))?;
                form = form.part(key, multipart::Part::bytes(data).file_name("cover"));
            }
        }
        let response = self
            .http
            .post(self.url(&format!("/api/tasks/{id}/covers")))
            .multipart(form)
            .send()
            .await?;
        self.read_json(response).await
    }

    async fn checked(response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.bytes().await.context("read frameflow response")?;
        let parsed = serde_json::from_slice::<Value>(&body);
        let message = match &parsed {
            Ok(value) => value["error"]
                .as_str()
                .unwrap_or("frameflow request failed"),
            Err(_) => std::str::from_utf8(&body).unwrap_or_default().trim(),
        };
        Err(ClientError::Http(status.as_u16(), message.to_owned()).into())
    }

    async fn read_json(&self, response: reqwest::Response) -> Result<Value> {
        let body = Self::checked(response)
            .await?
            .bytes()
            .await
            .context("read frameflow response")?;
        // A different service (or a proxy login page) may return HTTP 200.
        // Never pass its HTML through to the agent as a successful tool result.
        match serde_json::from_slice::<Value>(&body) {
            Ok(value @ (Value::Object(_) | Value::Array(_))) if value["error"].is_null() => {
                Ok(value)
            }
            _ => Err(ClientError::InvalidResponse("a JSON object or array from the API").into()),
        }
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_owned()
        } else {
            format!("{}{}", self.base_url, path)
        }
    }
}
