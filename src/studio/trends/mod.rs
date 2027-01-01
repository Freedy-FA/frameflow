//! Opt-in discovery. Loading the workspace or the catalog never contacts an
//! upstream. The UI, CLI and MCP use the same bounded, per-feed snapshots.
mod douyin;
mod sources;
#[cfg(test)]
mod tests;
mod topics;

use super::{Answer, AppState};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::header,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sources::FEEDS;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::Duration,
};
use tokio::{fs, sync::Mutex};
use uuid::Uuid;

const TTL: i64 = 15 * 60;
const MAX_AGE: i64 = 24 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Origin {
    pub title: String,
    pub url: String,
    pub platform: String,
    pub as_of: DateTime<Utc>,
}

impl Origin {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty()
                && self.title.chars().count() <= 240
                && self.url.len() <= 2400
                && sources::platform(&self.url) == Some(self.platform.as_str()),
            "无效的选题来源"
        );
        Ok(())
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/trends", get(catalog).post(discover))
        .route("/trends/douyin", post(search))
        .route("/trends/douyin/videos", post(douyin::search))
        .layer(DefaultBodyLimit::max(8192))
}
pub(super) fn assets() -> Router<AppState> {
    Router::new()
        .route(
            "/assets/trends.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../../../web/trends.css"),
                )
            }),
        )
        .route(
            "/assets/trends.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../../web/trends.js"),
                )
            }),
        )
}

#[derive(Serialize)]
struct Feed {
    id: &'static str,
    platform: &'static str,
    name: &'static str,
    video: bool,
    #[serde(skip)]
    url: &'static str,
    #[serde(skip)]
    lock: Mutex<()>,
}
impl Feed {
    const fn new(
        id: &'static str,
        platform: &'static str,
        name: &'static str,
        video: bool,
        url: &'static str,
    ) -> Self {
        Self {
            id,
            platform,
            name,
            video,
            url,
            lock: Mutex::const_new(()),
        }
    }
}

async fn catalog() -> Json<Value> {
    Json(
        json!({"feeds":FEEDS,"topics":topics::names(),"ttl_seconds":TTL,"douyin_search":sources::search_enabled(),
            "douyin_video_sources":douyin::available_sources()}),
    )
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Item {
    title: String,
    url: String,
    rank: Option<usize>,
    delta: Option<i32>,
    published: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verified_at: Option<DateTime<Utc>>,
    // First observed after an absence on the preceding comparable list.
    #[serde(skip_serializing_if = "Option::is_none")]
    entered_at: Option<DateTime<Utc>>,
    heat: Option<u64>,
    reads: Option<u64>,
    views: Option<u64>,
    likes: Option<u64>,
    seconds: Option<u64>,
    category: String,
    author: String,
    label: String,
    topics: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Snapshot {
    checked: Option<DateTime<Utc>>,
    fetched: Option<DateTime<Utc>>,
    as_of: Option<DateTime<Utc>>,
    compared_with: Option<DateTime<Utc>>,
    archived: bool,
    error: Option<String>,
    items: Vec<Item>,
}

#[derive(Serialize)]
struct Board {
    #[serde(flatten)]
    feed: &'static Feed,
    #[serde(flatten)]
    snapshot: Snapshot,
    cached: bool,
    stale: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Query {
    platforms: Vec<String>,
    feeds: Vec<String>,
    topic: String,
    kind: String,
    keyword: String,
    exclude: String,
    hours: u32,
    entered_hours: u32,
    refresh: bool,
    offline: bool,
    limit: Option<usize>,
}

impl Query {
    fn select(&self) -> Result<Vec<&'static Feed>> {
        ensure!(
            self.platforms
                .iter()
                .all(|n| FEEDS.iter().any(|f| f.platform == n)),
            "未知平台，先读取热点来源列表"
        );
        ensure!(
            self.feeds.iter().all(|id| FEEDS.iter().any(|f| f.id == id)),
            "未知榜单"
        );
        ensure!(
            self.topic.is_empty() || topics::names().contains(&self.topic.as_str()),
            "未知领域"
        );
        ensure!(
            matches!(self.kind.as_str(), "" | "topic" | "video"),
            "请选择话题或视频"
        );
        ensure!(!self.refresh || !self.offline, "离线读取不能同时刷新");
        ensure!(
            self.keyword.chars().count() <= 200 && self.exclude.chars().count() <= 200,
            "关键词不能超过 200 字"
        );
        ensure!(
            self.hours <= 168 && self.limit.is_none_or(|n| (1..=1000).contains(&n)),
            "时间范围最多 168 小时，每榜最多 1000 条"
        );
        ensure!(self.entered_hours <= 24, "新入榜时间范围最多 24 小时");
        Ok(FEEDS
            .iter()
            .filter(|f| {
                (self.platforms.is_empty() || self.platforms.iter().any(|v| v == f.platform))
                    && (self.feeds.is_empty() || self.feeds.iter().any(|v| v == f.id))
                    && (self.kind.is_empty() || f.video == (self.kind == "video"))
            })
            .collect())
    }
    fn filter(&self, snapshot: &mut Snapshot) {
        let split = |s: &str| {
            s.split([',', '，', '、', '|'])
                .map(|w| w.trim().to_lowercase())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
        };
        let include = split(&self.keyword);
        let exclude = split(&self.exclude);
        let now = Utc::now();
        let within = |time: Option<DateTime<Utc>>, hours: u32| {
            hours == 0
                || time.is_some_and(|at| {
                    (now - chrono::Duration::hours(hours.into())..=now).contains(&at)
                })
        };
        snapshot.items.retain(|it| {
            if !self.topic.is_empty() && !it.topics.contains(&self.topic) {
                return false;
            }
            if !within(it.published, self.hours) || !within(it.entered_at, self.entered_hours) {
                return false;
            }
            let words = format!("{} {} {}", it.title, it.author, it.category).to_lowercase();
            (include.is_empty()
                || include.iter().any(|w| {
                    words.contains(w)
                        || (it.verified_at.is_some() && douyin::matches_term(&words, w))
                }))
                && !exclude.iter().any(|w| words.contains(w))
        });
        snapshot.items.truncate(self.limit.unwrap_or(1000));
    }
}

fn normalize(id: &str, items: &mut Vec<Item>) {
    let platform = FEEDS.iter().find(|f| f.id == id).map(|f| f.platform);
    let mut seen = HashSet::new();
    items.retain_mut(|it| {
        if it.title.is_empty()
            || it.url.len() > 2400
            || platform.is_none()
            || sources::platform(&it.url) != platform
            || !seen.insert(it.url.clone())
        {
            return false;
        }
        it.topics = topics::classify(id, it);
        it.entered_at = None;
        it.delta = None;
        true
    });
}

// Compare full, successful lists before applying any user filters. Starting a
// workspace, returning after a long gap, or switching to an archive establishes
// a baseline. None of these events is evidence of a newly trending item.
fn compare_lists(previous: &Snapshot, current: &mut Snapshot) {
    let (Some(then), Some(now), Some(old_time), Some(time)) = (
        previous.fetched,
        current.fetched,
        previous.as_of,
        current.as_of,
    ) else {
        return;
    };
    if previous.items.is_empty()
        || previous.archived != current.archived
        || !(0..=MAX_AGE).contains(&(now - then).num_seconds())
        || time < old_time
    {
        return;
    }
    current.compared_with = if time == old_time {
        previous.compared_with
    } else {
        Some(then)
    };
    let old: HashMap<_, _> = previous.items.iter().map(|it| (&it.url, it)).collect();
    for item in &mut current.items {
        let last = old.get(&item.url);
        // The archive index can point to the same snapshot on several polls.
        if time == old_time {
            item.entered_at = last.and_then(|it| it.entered_at);
            item.delta = last.and_then(|it| it.delta);
            continue;
        }
        item.entered_at = match last {
            Some(it) => it.entered_at.filter(|at| *at <= then),
            None => Some(now),
        };
        item.delta = item.rank.and_then(|rank| {
            i32::try_from(last?.rank?)
                .ok()?
                .checked_sub(i32::try_from(rank).ok()?)
        });
    }
}

async fn save(path: &Path, snapshot: &Snapshot) -> Result<()> {
    fs::create_dir_all(path.parent().context("无缓存目录")?).await?;
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let written = async {
        fs::write(&tmp, serde_json::to_vec(snapshot)?).await?;
        fs::rename(&tmp, path).await?;
        Ok(())
    }
    .await;
    if written.is_err() {
        let _ = fs::remove_file(tmp).await;
    }
    written
}

fn due(s: &Snapshot, q: &Query, now: DateTime<Utc>) -> bool {
    if q.offline {
        return false;
    }
    let Some(checked) = s.checked else {
        return true;
    };
    let interval = if q.refresh || s.error.is_some() {
        60
    } else {
        TTL
    };
    !(0..interval).contains(&(now - checked).num_seconds())
}

async fn load(root: &Path, http: &reqwest::Client, feed: &'static Feed, q: &Query) -> Board {
    if feed.id == douyin::ID {
        return douyin::recent(root, feed, q).await;
    }
    let _guard = feed.lock.lock().await;
    let path = root.join(format!("{}.json", feed.id));
    let mut snapshot: Snapshot = match fs::read(&path).await {
        Ok(data) => serde_json::from_slice(&data).unwrap_or_default(),
        Err(_) => Snapshot::default(),
    };
    let now = Utc::now();
    let cached = !due(&snapshot, q, now);
    if !cached {
        let seconds = if feed.id == "bili_video" { 90 } else { 20 };
        let fetched = tokio::time::timeout(
            Duration::from_secs(seconds),
            sources::fetch(http, feed, &snapshot),
        )
        .await;
        let result = fetched.context("来源响应超时").and_then(|r| r).and_then(
            |(mut rows, as_of, archived)| {
                normalize(feed.id, &mut rows);
                ensure!(!rows.is_empty(), "来源没有返回有效条目");
                Ok((rows, as_of, archived))
            },
        );
        snapshot.checked = Some(Utc::now());
        match result {
            Ok((items, as_of, archived)) => {
                let mut updated = Snapshot {
                    items,
                    archived,
                    as_of: Some(as_of),
                    fetched: snapshot.checked,
                    checked: snapshot.checked,
                    ..Default::default()
                };
                compare_lists(&snapshot, &mut updated);
                snapshot = updated;
            }
            Err(error) => snapshot.error = Some(error.to_string()),
        }
        if save(&path, &snapshot).await.is_err() {
            snapshot.error = Some("写入本机热点缓存失败".into());
        }
    }
    let now = Utc::now();
    let age = snapshot.fetched.map(|t| (now - t).num_seconds());
    let source_age = snapshot.as_of.map(|at| (now - at).num_seconds());
    let source_max = if snapshot.archived {
        36 * 3600
    } else {
        MAX_AGE + 90
    };
    if age.is_none_or(|age| !(-60..=MAX_AGE).contains(&age))
        || source_age.is_none_or(|age| !(-300..=source_max).contains(&age))
    {
        snapshot.items.clear();
        snapshot
            .error
            .get_or_insert_with(|| "没有可用的近期缓存".to_string());
    }
    let stale =
        !snapshot.items.is_empty() && (snapshot.error.is_some() || age.is_some_and(|n| n >= TTL));
    snapshot
        .items
        .retain(|it| sources::platform(&it.url) == Some(feed.platform));
    // A new version may have more precise domain rules than the writer.
    if cached || stale {
        for it in &mut snapshot.items {
            it.topics = topics::classify(feed.id, it);
        }
    }
    q.filter(&mut snapshot);
    Board {
        feed,
        snapshot,
        cached,
        stale,
    }
}

async fn discover(State(s): State<AppState>, Json(q): Json<Query>) -> Answer<Vec<Board>> {
    let feeds = q.select()?;
    let root = s.config.data_dir.join("trends");
    let http = sources::client()?;
    let requests = feeds
        .into_iter()
        .map(|f| load(&root, &http, f, &q))
        .collect::<Vec<_>>();
    let boards = stream::iter(requests).buffered(FEEDS.len()).collect().await;
    Ok(Json(boards))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    keyword: String,
    days: u8,
}

async fn search(Json(input): Json<Search>) -> Answer<Vec<Item>> {
    let mut results = sources::videos(input.keyword.trim(), input.days, false).await?;
    normalize("douyin_video", &mut results);
    Ok(Json(results))
}
