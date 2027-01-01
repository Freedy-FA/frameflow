//! Explicit video lookup. Search indexes may suggest IDs but never supply
//! statistics. A board refresh only reads previously checked works from disk.
use super::{
    Answer, AppState, Board, Feed, Item, MAX_AGE, Query, Snapshot, TTL, normalize, save, sources,
};
use crate::providers::douyin as provider;
use anyhow::{Context, Result, bail, ensure};
use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cmp::Reverse, collections::HashSet, path::Path, time::Duration};
use tokio::{fs, sync::Semaphore, time::timeout};

pub(super) const ID: &str = "douyin_video";
const INDEX: &str = "https://mcp.exa.ai/mcp?tools=web_search_advanced_exa";
const MAX_LINKS: usize = 12;
static SEARCH: Semaphore = Semaphore::const_new(1);

pub(super) fn available_sources() -> Vec<&'static str> {
    let mut sources = vec!["public", "links"];
    if sources::search_enabled() {
        sources.push("official");
    }
    sources
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lookup {
    #[serde(default)]
    keyword: String,
    source: Option<String>,
    #[serde(default)]
    urls: Vec<String>,
    days: Option<u8>,
    sort: Option<String>,
    limit: Option<usize>,
}

fn folded(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn matches_term(text: &str, term: &str) -> bool {
    let needle = folded(term);
    !needle.is_empty() && folded(text).contains(&needle)
}

// Extract just the ID. Do not follow search results or user-supplied URLs.
fn video_id(link: &str) -> Option<String> {
    let url = Url::parse(link).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let id = if url.host_str() == Some("jingxuan.douyin.com") {
        url.path().trim_end_matches('/').strip_prefix("/m/video/")?
    } else {
        provider::post_id(&url).ok()?
    };
    ((10..=22).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

fn index_ids(data: &[u8], term: &str) -> Result<Vec<String>> {
    let body = std::str::from_utf8(data).context("作品索引格式异常")?;
    let reply = if body.trim_start().starts_with('{') {
        serde_json::from_str::<Value>(body).ok()
    } else {
        body.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|v| v["id"] == 1)
    }
    .context("未能读取作品索引")?;
    let result = &reply["result"];
    if result["_meta"]["ai.exa/rateLimited"] == true {
        bail!("Exa 公共检索额度暂时用完，请稍后再试，或用作品链接核验");
    }
    ensure!(
        result["isError"] != true && reply["error"].is_null(),
        "Exa 暂时无法检索作品，请稍后再试或用作品链接核验"
    );
    let text = result["content"][0]["text"]
        .as_str()
        .context("作品索引缺少结果")?;
    let value: Value = serde_json::from_str(text).context("作品索引未返回结构化数据")?;
    let rows = value["results"].as_array().context("作品索引格式已变化")?;
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for row in rows.iter().take(50) {
        let Some(id) = row["url"].as_str().and_then(video_id) else {
            continue;
        };
        if seen.insert(id.clone()) {
            let relevant = ["text", "title", "author"]
                .iter()
                .any(|k| row[k].as_str().is_some_and(|v| matches_term(v, term)));
            ids.push((!relevant, id));
        }
    }
    ids.sort_by_key(|(miss, _)| *miss);
    // Some indexed pages lack snippets. Check a few even in that case.
    let n = ids
        .iter()
        .filter(|(miss, _)| !miss)
        .count()
        .clamp(3, MAX_LINKS);
    Ok(ids.into_iter().take(n).map(|(_, id)| id).collect())
}

async fn discover(term: &str, days: u8) -> Result<Vec<String>> {
    let mut args = json!({
        "query":format!("\"{term}\""),
        "includeDomains":["www.douyin.com/video/","jingxuan.douyin.com/m/video/"],
        "numResults":40, "textMaxCharacters":650
    });
    if days > 0 {
        args["startPublishedDate"] =
            json!((Utc::now() - chrono::Duration::days(days.into())).date_naive());
    }
    let req = sources::client()?
        .post(INDEX)
        .timeout(Duration::from_secs(18))
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"web_search_advanced_exa","arguments":args}}));
    let data = sources::read(req)
        .await
        .context("Exa 公开检索失败，可改用作品链接核验")?;
    index_ids(&data, term)
}

async fn verify(client: &provider::MetadataClient, id: String) -> Result<Item> {
    let v = timeout(Duration::from_secs(10), client.get(&id)).await??;
    let title = sources::clean(&v.description, 240);
    let published = v
        .created
        .and_then(|n| DateTime::from_timestamp(n, 0))
        .filter(|t| t.timestamp() > 900_000_000 && *t <= Utc::now())
        .context("作品缺少有效发布时间")?;
    Ok(Item {
        title: if title.is_empty() {
            format!("抖音作品 {id}")
        } else {
            title
        },
        url: format!("https://www.douyin.com/video/{id}"),
        published: Some(published),
        likes: v.likes,
        author: sources::clean(&v.nickname, 64),
        seconds: Some(
            v.duration_ms
                .saturating_add(500)
                .saturating_div(1000)
                .max(1),
        ),
        ..Default::default()
    })
}

fn order(items: &mut [Item], latest: bool) {
    if latest {
        items.sort_by_key(|v| Reverse((v.published, v.likes)));
    } else {
        items.sort_by_key(|v| Reverse((v.likes, v.published)));
    }
}

async fn cached(root: &Path, now: DateTime<Utc>) -> Result<Snapshot> {
    let mut cache: Snapshot = match fs::read(root.join("douyin_video.json")).await {
        Ok(bytes) => serde_json::from_slice(&bytes).context("本机抖音作品记录损坏")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Snapshot::default(),
        Err(_) => bail!("无法打开本机抖音作品记录"),
    };
    cache.items.retain(|it| {
        it.verified_at
            .is_some_and(|at| at <= now && now - at < chrono::Duration::seconds(MAX_AGE))
            && video_id(&it.url)
                .is_some_and(|id| it.url == format!("https://www.douyin.com/video/{id}"))
    });
    normalize(ID, &mut cache.items);
    cache.checked = Some(now);
    cache.fetched = cache.items.iter().filter_map(|it| it.verified_at).max();
    cache.as_of = cache.fetched;
    Ok(cache)
}

async fn remember(root: &Path, items: &[Item]) -> Result<()> {
    let now = Utc::now();
    let mut cache = cached(root, now).await?;
    cache.items.splice(0..0, items.iter().cloned());
    normalize(ID, &mut cache.items);
    cache.items.truncate(120);
    cache.fetched = Some(now);
    cache.as_of = Some(now);
    save(&root.join("douyin_video.json"), &cache).await
}

pub(super) async fn recent(root: &Path, feed: &'static Feed, q: &Query) -> Board {
    let now = Utc::now();
    let mut snapshot = cached(root, now).await.unwrap_or_else(|e| Snapshot {
        checked: Some(now),
        error: Some(e.to_string()),
        ..Default::default()
    });
    order(&mut snapshot.items, false);
    q.filter(&mut snapshot);
    let stale = snapshot
        .items
        .iter()
        .filter_map(|it| it.verified_at)
        .any(|at| (now - at).num_seconds() >= TTL);
    Board {
        feed,
        snapshot,
        cached: true,
        stale,
    }
}
fn within(item: &Item, days: u8, now: DateTime<Utc>) -> bool {
    item.published
        .is_some_and(|t| t <= now && (days == 0 || t >= now - chrono::Duration::days(days.into())))
}

impl Lookup {
    fn validate(&self) -> Result<(&str, u8, bool, usize)> {
        let source = self.source.as_deref().unwrap_or(if self.urls.is_empty() {
            "public"
        } else {
            "links"
        });
        let days = self.days.unwrap_or(7);
        let sort = self.sort.as_deref().unwrap_or("likes");
        let limit = self.limit.unwrap_or(MAX_LINKS);
        ensure!(
            matches!(source, "public" | "links" | "official"),
            "请选择公开检索、抖音开放平台或作品链接"
        );
        ensure!(
            matches!(days, 0 | 1 | 7 | 30) && (source != "official" || matches!(days, 1 | 7)),
            "时间可选 1、7、30 天或 0（不限），开放平台仅支持 1 或 7 天"
        );
        ensure!(
            (1..=MAX_LINKS).contains(&limit) && matches!(sort, "likes" | "latest"),
            "排序选 likes 或 latest，条数为 1–12"
        );
        ensure!(
            self.keyword.chars().count() <= 100
                && (source == "links" && self.keyword.is_empty()
                    || !folded(&self.keyword).is_empty()),
            "请输入 1–100 字的作品搜索词"
        );
        ensure!(
            (source == "links") != self.urls.is_empty() && self.urls.len() <= MAX_LINKS,
            "链接模式需提供 1–12 条抖音作品链接，其他模式不能带链接"
        );
        Ok((source, days, sort == "latest", limit))
    }
}

pub(super) async fn search(
    State(state): State<AppState>,
    Json(mut input): Json<Lookup>,
) -> Answer<Value> {
    input.keyword = input.keyword.trim().to_owned();
    let (source, days, latest, limit) = input.validate()?;
    let _permit = SEARCH
        .try_acquire()
        .context("已有抖音作品查询进行中，请稍后再试")?;
    let root = state.config.data_dir.join("trends");
    let mut warning = None;
    let mut failed = 0;
    let mut items = if source == "official" {
        sources::videos(&input.keyword, days, latest).await?
    } else {
        let ids = if source == "links" {
            let mut ids = Vec::new();
            for url in &input.urls {
                let id = video_id(url.trim())
                    .context("请提供抖音单条作品 HTTPS 长链接，暂不支持短链、话题或搜索页")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            ids
        } else {
            match discover(&input.keyword, days).await {
                Ok(ids) => ids,
                Err(e) => {
                    warning = Some(format!("{e:#}"));
                    Vec::new()
                }
            }
        };
        let client = provider::MetadataClient::new()?;
        let rows = stream::iter(ids)
            .map(|id| verify(&client, id))
            .buffered(3)
            .collect::<Vec<_>>()
            .await;
        failed = rows.iter().filter(|r| r.is_err()).count();
        if failed > 0 && failed == rows.len() {
            warning = Some("抖音分享页核验失败，可能是链接失效、访问受限或网络超时".to_string());
        }
        rows.into_iter().flatten().collect()
    };
    normalize(ID, &mut items);
    let now = Utc::now();
    let checked = items.len();
    items.retain(|v| {
        within(v, days, now)
            && (source == "official"
                || input.keyword.is_empty()
                || matches_term(&v.title, &input.keyword)
                || matches_term(&v.author, &input.keyword))
    });
    for v in &mut items {
        v.verified_at = Some(now);
    }
    order(&mut items, latest);
    if !items.is_empty() && remember(&root, &items).await.is_err() {
        warning = Some("作品已核验，但本机记录写入失败。请检查资料库。".into());
    }
    if source == "public" {
        // A search index can miss recent uploads. Keep the original verification
        // time when supplementing it with known matches. Never refresh their TTL.
        if let Ok(previous) = cached(&root, now).await {
            items.extend(previous.items.into_iter().filter(|v| {
                within(v, days, now)
                    && (matches_term(&v.title, &input.keyword)
                        || matches_term(&v.author, &input.keyword))
            }));
            normalize(ID, &mut items);
            order(&mut items, latest);
        }
    }
    if items.is_empty()
        && let Some(reason) = warning
    {
        return Err(anyhow::anyhow!(reason).into());
    }
    let matches = items.len();
    items.truncate(limit);
    let cached_count = items
        .iter()
        .filter(|it| it.verified_at != Some(now))
        .count();
    Ok(Json(
        json!({"source":source,"as_of":now,"days":days,"sort":if latest {"latest"} else {"likes"},
        "checked":checked,"cached_count":cached_count,"failed":failed,"matched":matches,"warning":warning,"items":items}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_is_data_only_and_urls_are_never_followed() {
        let result = json!({"results":[
            {"url":"https://www.douyin.com/video/7410000000000000001","text":"other"},
            {"url":"https://jingxuan.douyin.com/m/video/7410000000000000002?x=b","title":"#Vibe-Motion"},
            {"url":"https://www.douyin.com/video/7410000000000000002","title":"another"},
            {"url":"https://evil.example.com/video/7410000000000000003","text":"vibemotion"}
        ]});
        let reply =
            json!({"id":1,"result":{"content":[{"type":"text","text":result.to_string()}]}});
        let sse = format!("event: message\r\ndata: {reply}\r\n\r\n");
        for raw in [reply.to_string(), sse] {
            assert_eq!(
                index_ids(raw.as_bytes(), "vibe motion").unwrap(),
                ["7410000000000000002", "7410000000000000001"]
            );
        }
        assert!(
            index_ids(
                br#"{"id":1,"result":{"_meta":{"ai.exa/rateLimited":true}}}"#,
                "test"
            )
            .unwrap_err()
            .to_string()
            .contains("额度")
        );
        assert!(index_ids(b"not json", "test").is_err());
        for bad in [
            "https://www.douyin.com/search/vibemotion",
            "https://www.douyin.com.example.org/video/7410000000000000000",
            "https://user@www.douyin.com/video/7410000000000000000",
            "https://www.douyin.com:5001/video/7410000000000000000",
            "http://www.douyin.com/video/7410000000000000000",
            "https://jingxuan.douyin.com/m/video/7410000000000000000/evil",
            "https://127.0.0.1/?modal_id=7410000000000000000",
        ] {
            assert!(video_id(bad).is_none());
        }
    }

    #[test]
    fn latest_and_likes_use_distinct_metrics_and_real_dates() {
        let now = Utc::now();
        let item = |days: i64, likes: Option<u64>| Item {
            published: Some(now - chrono::Duration::days(days)),
            likes,
            ..Default::default()
        };
        let mut items = [
            item(3, None),
            item(7, Some(10)),
            item(1, Some(0)),
            item(4, Some(10)),
        ];
        order(&mut items, false);
        assert_eq!(
            items.each_ref().map(|it| it.likes),
            [Some(10), Some(10), Some(0), None]
        );
        assert_eq!(items[0].published, item(4, None).published);
        order(&mut items, true);
        assert_eq!(items[0].likes, Some(0));
        assert!(within(&items[3], 7, now));
        assert!(!within(&items[3], 1, now));
        assert!(!within(&item(-1, None), 0, now));
        assert!(!within(&Item::default(), 7, now));
    }

    #[tokio::test]
    async fn verified_cache_replaces_by_id_without_refreshing_other_rows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let now = Utc::now();
        let item = |n: u64, h: i64, likes: u64| Item {
            title: "作品".into(),
            url: format!("https://www.douyin.com/video/74100000000000000{n:02}"),
            verified_at: Some(now - chrono::Duration::hours(h)),
            likes: Some(likes),
            ..Default::default()
        };
        remember(root, &[item(1, 2, 6), item(2, 3, 1)])
            .await
            .unwrap();
        remember(root, &[item(1, 0, 7)]).await.unwrap();
        let cache = cached(root, now).await.unwrap();
        assert_eq!(cache.items.len(), 2);
        assert_eq!(cache.items[0].likes, Some(7));
        assert_eq!(cache.items[1].verified_at, item(2, 3, 1).verified_at);
        let expiry = now + chrono::Duration::hours(21);
        let before = cached(root, expiry - chrono::Duration::milliseconds(1))
            .await
            .unwrap();
        assert_eq!(before.items.len(), 2);
        let boundary = cached(root, expiry).await.unwrap();
        assert_eq!(boundary.items.len(), 1, "expire at exactly 24 hours");
        assert_eq!(
            cached(root, now + chrono::Duration::hours(22))
                .await
                .unwrap()
                .items
                .len(),
            1
        );
        fs::write(root.join("douyin_video.json"), b"broken")
            .await
            .unwrap();
        assert!(remember(root, &[item(2, 0, 1)]).await.is_err());
        assert_eq!(
            fs::read(root.join("douyin_video.json")).await.unwrap(),
            b"broken"
        );
    }
}
