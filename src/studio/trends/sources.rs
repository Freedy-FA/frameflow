//! Fixed upstreams only. No account cookies, arbitrary URL forwarding or
//! fetching of video/media bytes. Parse only fields needed by the workbench.
use super::{Feed, Item};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone, Utc};
use reqwest::{Client, Url};
use serde_json::Value;
use std::time::Duration;

pub(super) static FEEDS: [Feed; 15] = [
    Feed::new(
        "douyin",
        "抖音",
        "热搜榜",
        false,
        "https://www.iesdouyin.com/web/api/v2/hotsearch/billboard/word/",
    ),
    Feed::new(super::douyin::ID, "抖音", "本机查过的作品", true, ""),
    Feed::new(
        "bili",
        "B站",
        "热搜榜",
        false,
        "https://s.search.bilibili.com/main/hotword?limit=30",
    ),
    Feed::new(
        "bili_video",
        "B站",
        "热门视频",
        true,
        "https://api.bilibili.com/x/web-interface/popular?ps=50&pn=1",
    ),
    Feed::new(
        "weibo",
        "微博",
        "当日热搜归档",
        false,
        "https://api.github.com/repos/justjavac/weibo-trending-hot-search/contents/raw/",
    ),
    Feed::new(
        "zhihu",
        "知乎",
        "热榜",
        false,
        "https://api.zhihu.com/topstory/hot-list?limit=50",
    ),
    Feed::new(
        "baidu",
        "百度",
        "热搜榜",
        false,
        "https://top.baidu.com/api/board?platform=pc&tab=realtime",
    ),
    Feed::new(
        "toutiao",
        "今日头条",
        "热榜",
        false,
        "https://www.toutiao.com/hot-event/hot-board/?origin=toutiao_pc",
    ),
    Feed::new(
        "qq",
        "腾讯新闻",
        "热点榜",
        false,
        "https://r.inews.qq.com/gw/event/hot_ranking_list?page_size=50",
    ),
    Feed::new(
        "ithome",
        "IT之家",
        "科技快讯",
        false,
        "https://api.ithome.com/json/newslist/news",
    ),
    Feed::new(
        "wallstreet",
        "华尔街见闻",
        "日热门",
        false,
        "https://api-one-wscn.awtmt.com/apiv1/content/articles/hot?period=all",
    ),
    Feed::new(
        "yicai",
        "第一财经",
        "最新视频",
        true,
        "https://www.yicai.com/api/ajax/getjuhelist?action=video&page=1&pagesize=50",
    ),
    Feed::new(
        "ac",
        "AcFun",
        "综合日榜",
        true,
        "https://www.acfun.cn/rest/pc-direct/rank/channel?channelId=0&rankLimit=30&rankPeriod=DAY",
    ),
    Feed::new(
        "ac_tech",
        "AcFun",
        "科技日榜",
        true,
        "https://www.acfun.cn/rest/pc-direct/rank/channel?channelId=70&rankLimit=30&rankPeriod=DAY",
    ),
    Feed::new(
        "pear",
        "梨视频",
        "排行榜",
        true,
        "https://www.pearvideo.com/popular",
    ),
];

const BILI_ARCHIVE: &str =
    "https://api.github.com/repos/BlackishGreen33/BiliBili-Analyzer/contents/result/";
const DOUYIN_SEARCH: &str = "https://open.douyin.com/dy_open_api/v1/search/video/";
const LIMIT: usize = 4 * 1024 * 1024;

pub(super) fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(crate::USER_AGENT)
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(9))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

pub(super) async fn read(request: reqwest::RequestBuilder) -> Result<Vec<u8>> {
    let mut response = request.send().await.map_err(|error| {
        let timed_out = error.is_timeout();
        tracing::debug!(cause=?error.without_url(),"trend source request failed");
        if timed_out {
            anyhow::anyhow!("来源响应超时")
        } else {
            anyhow::anyhow!("无法连接来源")
        }
    })?;
    ensure!(
        response.status().is_success(),
        "来源返回 HTTP {}",
        response.status().as_u16()
    );
    let mut data = Vec::new();
    while let Some(bytes) = response.chunk().await.map_err(|e| {
        if e.is_timeout() {
            anyhow::anyhow!("下载超时")
        } else {
            anyhow::anyhow!("读取响应失败")
        }
    })? {
        ensure!(data.len() + bytes.len() <= LIMIT, "来源数据过大");
        data.extend_from_slice(&bytes);
    }
    Ok(data)
}

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| string(v).parse().ok())
}
fn timestamp(v: &Value) -> Option<DateTime<Utc>> {
    let n = i64::try_from(number(v)?).ok()?;
    if n > 1_000_000_000_000 {
        DateTime::from_timestamp_millis(n)
    } else if n > 900_000_000 {
        DateTime::from_timestamp(n, 0)
    } else {
        None
    }
}
fn china() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).unwrap()
}
fn local_date(v: &Value) -> Option<DateTime<Utc>> {
    let t = NaiveDateTime::parse_from_str(string(v), "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    Some(china().from_local_datetime(&t).single()?.to_utc())
}
pub(super) fn clean(s: &str, max: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}
fn length(value: &Value) -> Option<u64> {
    let mut total = 0_u64;
    for part in string(value).split(':') {
        total = total.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    Some(total)
}
fn query(base: &str, key: &str, term: &str) -> String {
    let mut u = Url::parse(base).expect("fixed search URL");
    u.query_pairs_mut().append_pair(key, term);
    u.into()
}
pub(super) fn platform(url: &str) -> Option<&'static str> {
    let u = Url::parse(url).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
    {
        return None;
    }
    Some(match u.host_str()? {
        "www.douyin.com" => "抖音",
        "www.bilibili.com" | "search.bilibili.com" => "B站",
        "s.weibo.com" => "微博",
        "www.zhihu.com" => "知乎",
        "www.baidu.com" => "百度",
        "www.toutiao.com" => "今日头条",
        "view.inews.qq.com" => "腾讯新闻",
        "www.ithome.com" => "IT之家",
        "wallstreetcn.com" => "华尔街见闻",
        "www.yicai.com" => "第一财经",
        "www.acfun.cn" => "AcFun",
        "www.pearvideo.com" => "梨视频",
        _ => return None,
    })
}

pub(super) fn parse(feed: &str, root: &Value) -> Vec<Item> {
    let path = match feed {
        "douyin" => "/word_list",
        "bili" => "/list",
        "bili_video" => "/data/list",
        "archive" => "/video",
        "weibo" | "yicai" => "",
        "zhihu" | "toutiao" => "/data",
        "baidu" => "/data/cards/0/content",
        "qq" => "/idlist/0/newslist",
        "ithome" => "/newslist",
        "wallstreet" => "/data/day_items",
        "ac" | "ac_tech" => "/rankList",
        "douyin_video" => "/data/data/video_list",
        _ => return vec![],
    };
    let Some(rows) = root.pointer(path).and_then(Value::as_array) else {
        return vec![];
    };
    rows.iter()
        .take(1000)
        .enumerate()
        .filter_map(|(pos, v)| {
            let mut it = Item::default();
            if !matches!(
                feed,
                "yicai" | "ithome" | "weibo" | "archive" | "bili_video" | "douyin_video"
            ) {
                it.rank = Some(pos + 1);
            }
            let mut title = string(&v["title"]);
            let url = match feed {
                "douyin" => {
                    title = string(&v["word"]);
                    it.heat = number(&v["hot_value"]);
                    let mut link = Url::parse("https://www.douyin.com/search/").ok()?;
                    link.path_segments_mut().ok()?.pop_if_empty().push(title);
                    link.into()
                }
                "douyin_video" => {
                    let id = number(&v["item_id"])?;
                    if !(10..=20).contains(&id.to_string().len()) {
                        return None;
                    }
                    it.likes = number(&v["statistics"]["digg_count"]);
                    it.author = clean(string(&v["nickname"]), 64);
                    it.published = timestamp(&v["create_time"]);
                    format!("https://www.douyin.com/video/{id}")
                }
                "bili" => {
                    title = string(&v["keyword"]);
                    it.heat = number(&v["heat_score"]);
                    query("https://search.bilibili.com/all", "keyword", title)
                }
                "bili_video" | "archive" => {
                    let id = string(&v["bvid"]);
                    if !id.starts_with("BV")
                        || id.len() != 12
                        || !id.bytes().all(|b| b.is_ascii_alphanumeric())
                    {
                        return None;
                    }
                    it.published = timestamp(&v["pubdate"]);
                    it.seconds = number(&v["duration"]);
                    let (author, category) = if feed == "archive" {
                        it.views = number(&v["views"]);
                        it.likes = number(&v["statLike"]);
                        (&v["UP"], &v["tags"]["secondChannel"])
                    } else {
                        it.views = number(&v["stat"]["view"]);
                        it.likes = number(&v["stat"]["like"]);
                        (&v["owner"]["name"], &v["tname"])
                    };
                    it.author = clean(string(author), 64);
                    it.category = clean(string(category), 24);
                    format!("https://www.bilibili.com/video/{id}")
                }
                "weibo" => query("https://s.weibo.com/weibo", "q", &format!("#{title}#")),
                "zhihu" => {
                    let t = &v["target"];
                    title = string(&t["title"]);
                    it.label = clean(string(&v["detail_text"]), 24);
                    format!("https://www.zhihu.com/question/{}", number(&t["id"])?)
                }
                "baidu" => {
                    title = string(&v["word"]);
                    it.heat = number(&v["hotScore"]);
                    query("https://www.baidu.com/s", "wd", title)
                }
                "toutiao" => {
                    title = string(&v["Title"]);
                    it.heat = number(&v["HotValue"]);
                    let id = number(&v["ClusterIdStr"]).or_else(|| number(&v["ClusterId"]))?;
                    format!("https://www.toutiao.com/trending/{id}/")
                }
                "qq" => {
                    let id = string(&v["id"]);
                    if !string(&v["url"]).starts_with("https://view.inews.qq.com/a/")
                        || !id.bytes().all(|b| b.is_ascii_alphanumeric())
                    {
                        return None;
                    }
                    it.rank = Some(number(&v["hotEvent"]["ranking"])? as usize);
                    it.heat = number(&v["hotEvent"]["hotScore"]);
                    it.published = timestamp(&v["timestamp"]);
                    format!("https://view.inews.qq.com/a/{id}")
                }
                "ithome" => {
                    let path = string(&v["url"]);
                    if !path.starts_with('/')
                        || !path.ends_with(".htm")
                        || number(&v["aid"]).unwrap_or_default() > 0
                    {
                        return None;
                    }
                    it.published = local_date(&v["postdate"]);
                    it.reads = number(&v["hitcount"]);
                    format!("https://www.ithome.com{path}")
                }
                "wallstreet" => {
                    it.published = timestamp(&v["display_time"]);
                    it.reads = number(&v["pageviews"]);
                    format!("https://wallstreetcn.com/articles/{}", number(&v["id"])?)
                }
                "yicai" => {
                    let id = number(&v["NewsID"])?;
                    if string(&v["url"]) != format!("/video/{id}.html") {
                        return None;
                    }
                    title = string(&v["NewsTitle"]);
                    it.author = clean(string(&v["NewsAuthor"]), 64);
                    it.published = local_date(&v["CreateDate"]);
                    it.seconds = length(&v["NewsLength"]);
                    format!("https://www.yicai.com/video/{id}.html")
                }
                "ac" | "ac_tech" => {
                    if string(&v["channelName"]) == "广告" {
                        return None;
                    }
                    it.category = clean(string(&v["channelName"]), 24);
                    it.author = clean(string(&v["userName"]), 64);
                    it.published = timestamp(&v["contributeTime"]);
                    it.seconds = number(&v["duration"]).map(|v| v / 1000);
                    it.views = number(&v["viewCount"]);
                    it.likes = number(&v["likeCount"]);
                    format!("https://www.acfun.cn/v/ac{}", number(&v["dougaId"])?)
                }
                _ => return None,
            };
            it.url = url;
            it.title = clean(title, 240);
            Some(it)
        })
        .collect()
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    Some(s.split_once(start)?.1.split_once(end)?.0)
}
pub(super) fn pear(html: &str) -> Vec<Item> {
    html.split("class=\"popularem clearfix\"")
        .skip(1)
        .take(50)
        .enumerate()
        .filter_map(|(n, block)| {
            let id = between(block, "href=\"video_", "\"")?.parse::<u64>().ok()?;
            let title = between(block, "class=\"popularem-title\">", "</h2>")?
                .replace("&amp;", "&")
                .replace("&quot;", "\"");
            Some(Item {
                title: clean(&title, 240),
                url: format!("https://www.pearvideo.com/video_{id}"),
                rank: Some(n + 1),
                author: clean(
                    between(block, "class=\"column\">", "</a>").unwrap_or_default(),
                    64,
                ),
                seconds: length(&Value::from(between(
                    block,
                    "class=\"cm-duration\">",
                    "</div>",
                ))),
                ..Default::default()
            })
        })
        .collect()
}

async fn github(http: &Client, url: String) -> Result<Value> {
    let data = read(
        http.get(url)
            .header("Accept", "application/vnd.github.raw+json")
            .timeout(Duration::from_secs(75)),
    )
    .await?;
    serde_json::from_slice(&data).context("公开归档格式已变化")
}

async fn archive(http: &Client, old: &super::Snapshot) -> Result<(Vec<Item>, DateTime<Utc>)> {
    let index = github(http, format!("{BILI_ARCHIVE}agg-latest.json?ref=result")).await?;
    let file = string(&index["file"]);
    let at = timestamp(&index["time"]).context("归档缺少时间")?;
    ensure!(
        file == at
            .with_timezone(&china())
            .format("%Y-%m-%dT%H-%M-%S%z")
            .to_string(),
        "归档日期不一致"
    );
    ensure!(
        (-300..=36 * 3600).contains(&(Utc::now() - at).num_seconds()),
        "热门视频归档超过 36 小时"
    );
    if old.archived && old.as_of == Some(at) && !old.items.is_empty() {
        return Ok((old.items.clone(), at));
    }
    let data = github(http, format!("{BILI_ARCHIVE}{file}.json?ref=result")).await?;
    ensure!(data["time"] == index["time"], "归档版本不一致");
    Ok((parse("archive", &data), at))
}

pub(super) async fn fetch(
    http: &Client,
    feed: &Feed,
    old: &super::Snapshot,
) -> Result<(Vec<Item>, DateTime<Utc>, bool)> {
    let now = Utc::now();
    if feed.id == "weibo" {
        let today = now.with_timezone(&china()).format("%Y-%m-%d");
        let list = github(http, format!("{}{today}.json", feed.url)).await?;
        return Ok((parse(feed.id, &list), now, true));
    }
    let data = read(http.get(feed.url)).await;
    if feed.id == "douyin" {
        let first = data
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .map(|list| parse("douyin", &list))
            .unwrap_or_default();
        if !first.is_empty() {
            return Ok((first, now, false));
        }
        let bytes = read(http.get(
            "https://aweme-lq.snssdk.com/aweme/v1/hot/search/list/?aid=1128&version_code=880",
        ))
        .await?;
        let data: Value = serde_json::from_slice(&bytes).context("热搜数据暂不可用")?;
        return Ok((parse("douyin", &data["data"]), now, false));
    }
    if feed.id == "bili_video" {
        let list = data
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .map(|json| parse(feed.id, &json))
            .unwrap_or_default();
        if !list.is_empty() {
            return Ok((list, now, false));
        }
        let (items, at) = archive(http, old)
            .await
            .map_err(|e| anyhow::anyhow!("热门接口暂无数据，备用归档{e}"))?;
        return Ok((items, at, true));
    }
    let data = data?;
    let items = if feed.id == "pear" {
        pear(std::str::from_utf8(&data)?)
    } else {
        let json: Value = serde_json::from_slice(&data).context("来源未返回有效榜单")?;
        parse(feed.id, &json)
    };
    Ok((items, now, false))
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.trim().is_empty())
}
pub(super) fn search_enabled() -> bool {
    setting("FRAMEFLOW_DOUYIN_CLIENT_TOKEN").is_some()
        && setting("FRAMEFLOW_DOUYIN_DEVICE_ID")
            .and_then(|v| v.parse::<i64>().ok())
            .is_some_and(|v| v > 0)
}
pub(super) async fn videos(term: &str, days: u8, latest: bool) -> Result<Vec<Item>> {
    ensure!(search_enabled(), "未配置抖音开放平台视频搜索权限");
    ensure!(
        (1..=100).contains(&term.chars().count()) && matches!(days, 1 | 7),
        "请输入 1–100 字的搜索词，时间可选 1 天或 7 天"
    );
    let mut token = reqwest::header::HeaderValue::from_str(
        &setting("FRAMEFLOW_DOUYIN_CLIENT_TOKEN").unwrap_or_default(),
    )
    .context("抖音应用令牌格式错误")?;
    token.set_sensitive(true);
    let request = client()?
        .get(DOUYIN_SEARCH)
        .header("access-token", token)
        .header("Content-Type", "application/json")
        .query(&[
            ("keyword", term),
            ("count", "10"),
            ("cursor", "0"),
            ("sort_type", if latest { "2" } else { "1" }),
            ("publish_time", &days.to_string()),
            (
                "device_id",
                &setting("FRAMEFLOW_DOUYIN_DEVICE_ID").unwrap_or_default(),
            ),
        ]);
    let data = read(request).await?;
    let root: Value = serde_json::from_slice(&data).context("无法读取抖音搜索结果")?;
    if number(&root["err_no"]) != Some(0) {
        bail!(
            "抖音视频搜索不可用，请核对应用权限、令牌和配额（错误码 {}）",
            number(&root["err_no"]).unwrap_or_default()
        );
    }
    Ok(parse("douyin_video", &root))
}
