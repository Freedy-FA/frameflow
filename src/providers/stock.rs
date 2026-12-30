//! Only explicit searches contact a provider. Import takes a short-lived result
//! ID, never a client-supplied URL or a path.
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Url, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{fs::File, io::AsyncWriteExt, sync::Mutex};
use uuid::Uuid;

use crate::{
    config::Config,
    materials::{Material, Pending},
};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    CommonsVideo,
    CommonsPhoto,
    Pexels,
}

#[derive(Clone, Serialize)]
pub struct Candidate {
    pub id: Uuid,
    name: String,
    credit: String,
    source_url: String,
    thumbnail: String,
    width: u64,
    height: u64,
    duration_seconds: Option<f64>,
    bytes: Option<u64>,
    #[serde(skip)]
    media: String,
}

#[derive(Clone, Default)]
pub struct Results(Arc<Mutex<VecDeque<(Instant, Candidate)>>>);
impl Results {
    pub async fn remember(&self, hits: &[Candidate]) {
        let mut queue = self.0.lock().await;
        for item in hits {
            queue.push_front((Instant::now(), item.clone()));
        }
        queue.truncate(240);
    }
    pub async fn lookup(&self, id: Uuid) -> Option<Candidate> {
        self.0
            .lock()
            .await
            .iter()
            .find(|(time, item)| item.id == id && time.elapsed() < Duration::from_secs(1800))
            .map(|(_, item)| item.clone())
    }
}

pub fn pexels_key() -> Option<String> {
    std::env::var("PEXELS_API_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("Frameflow/0.1 (https://github.com/Freedy-FA/video-workbench)")
        .https_only(true)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .build()?)
}

fn trusted(value: &Value, hosts: &[&str]) -> Option<String> {
    let url = Url::parse(value.as_str()?).ok()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && hosts.contains(&url.host_str()?))
    .then(|| url.to_string())
}

async fn request(req: reqwest::RequestBuilder) -> Result<Value> {
    let mut response = req
        .send()
        .await
        .context("无法连接素材站，请检查网络后重试")?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => bail!("素材站拒绝访问，请核对 API 配置或访问权限"),
        429 => bail!("素材站请求过于频繁，请稍后重试"),
        code => bail!("素材站暂时不可用 (HTTP {code})"),
    }
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await? {
        ensure!(
            body.len() + bytes.len() <= 4 * 1024 * 1024,
            "素材搜索结果过大"
        );
        body.extend_from_slice(&bytes);
    }
    serde_json::from_slice(&body).context("素材站响应异常")
}

pub async fn search(source: Source, query: &str) -> Result<Vec<Candidate>> {
    let http = client()?;
    if matches!(source, Source::Pexels) {
        let key = pexels_key()
            .context("请在 .env 配置 PEXELS_API_KEY 后重启服务，或使用 Wikimedia Commons")?;
        let locale = if query.is_ascii() { "en-US" } else { "zh-CN" };
        let response = request(
            http.get("https://api.pexels.com/v1/videos/search")
                .header("Authorization", key.trim())
                .query(&[("query", query), ("per_page", "12"), ("locale", locale)]),
        )
        .await?;
        return Ok(response["videos"]
            .as_array()
            .context("无法读取 Pexels 视频列表")?
            .iter()
            .filter_map(|v| pexels(v, query))
            .collect());
    }
    let video = matches!(source, Source::CommonsVideo);
    let base = || {
        http.get("https://commons.wikimedia.org/w/api.php").query(&[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("prop", "imageinfo"),
            ("iiprop", "url|size|mime|extmetadata"),
            ("iiurlwidth", "320"),
            ("iiextmetadatafilter", "LicenseShortName|LicenseUrl|Artist"),
        ])
    };
    let term = format!(
        "{query} filetype:{}",
        if video { "video" } else { "bitmap" }
    );
    let mut response = request(base().query(&[
        ("generator", "search"),
        ("gsrnamespace", "6"),
        ("gsrlimit", "12"),
        ("gsrsearch", &term),
    ]))
    .await?;
    if response["error"]["code"] == "cirrussearch-too-busy-error" {
        let category = if video {
            format!("Category:Videos of {query}")
        } else {
            format!("Category:{query}")
        };
        response = request(base().query(&[
            ("generator", "categorymembers"),
            ("gcmtitle", &category),
            ("gcmtype", "file"),
            ("gcmlimit", "12"),
        ]))
        .await?;
        ensure!(
            response.pointer("/query/pages").is_some(),
            "Commons 搜索繁忙，分类中也未找到结果，请稍后再试"
        );
    }
    ensure!(
        response.get("error").is_none(),
        "Commons 未能完成搜索，请更换关键词或稍后再试"
    );
    let Some(pages) = response["query"]["pages"].as_array_mut() else {
        return Ok(vec![]);
    };
    pages.sort_by_key(|p| p["index"].as_u64());
    Ok(pages.iter().filter_map(|p| commons(p, video)).collect())
}

// Commons returns HTML for author credits. Keep plain text only and escape
// again at the point of display, including for filenames and license labels.
fn plain(value: &Value) -> String {
    let mut tag = false;
    let mut text = String::new();
    for ch in value.as_str().unwrap_or("").chars() {
        match ch {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => text.push(ch),
            _ => (),
        }
    }
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("&amp;", "&")
        .chars()
        .take(300)
        .collect()
}

fn commons(page: &Value, video: bool) -> Option<Candidate> {
    let info = &page["imageinfo"][0];
    let name = page["title"].as_str()?.strip_prefix("File:")?;
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    let duration_seconds = if video && matches!(extension.as_str(), "webm" | "ogv" | "ogg" | "mp4")
    {
        Some(info["duration"].as_f64().filter(|d| *d > 0.)?)
    } else if !video && matches!(extension.as_str(), "jpg" | "jpeg" | "png") {
        None
    } else {
        return None;
    };
    let meta = &info["extmetadata"];
    let artist = plain(&meta["Artist"]["value"]);
    let license = plain(&meta["LicenseShortName"]["value"]);
    if license.is_empty() {
        return None;
    }
    let license_url = trusted(
        &meta["LicenseUrl"]["value"],
        &["creativecommons.org", "www.creativecommons.org"],
    )
    .unwrap_or_default();
    let artist = if artist.is_empty() {
        "作者见来源页"
    } else {
        &artist
    };
    Some(Candidate {
        id: Uuid::new_v4(),
        name: name.to_string(),
        credit: format!("{artist} · Wikimedia Commons · {license} {license_url}")
            .trim()
            .to_owned(),
        source_url: trusted(&info["descriptionurl"], &["commons.wikimedia.org"])?,
        thumbnail: trusted(
            &info["thumburl"],
            &["thumb.wikimedia.org", "upload.wikimedia.org"],
        )?,
        width: info["width"].as_u64()?,
        height: info["height"].as_u64()?,
        duration_seconds,
        bytes: info["size"].as_u64(),
        media: trusted(&info["url"], &["upload.wikimedia.org"])?,
    })
}

fn pexels(video: &Value, query: &str) -> Option<Candidate> {
    let (width, height, media) = video["video_files"]
        .as_array()?
        .iter()
        .filter(|v| v["file_type"] == "video/mp4")
        .filter_map(|v| {
            Some((
                v["width"].as_u64()?,
                v["height"].as_u64()?,
                trusted(
                    &v["link"],
                    &["videos.pexels.com", "player.pexels.com", "player.vimeo.com"],
                )?,
            ))
        })
        .min_by_key(|(w, h, _)| w.max(h).abs_diff(1920))?;
    Some(Candidate {
        id: Uuid::new_v4(),
        name: format!(
            "{}-pexels-{}.mp4",
            query.replace(['/', '\\'], " "),
            video["id"].as_u64()?
        ),
        credit: format!(
            "{} · Pexels · Pexels License https://www.pexels.com/license/",
            video["user"]["name"].as_str()?
        ),
        source_url: trusted(&video["url"], &["www.pexels.com", "pexels.com"])?,
        thumbnail: trusted(&video["image"], &["images.pexels.com"])?,
        width,
        height,
        media,
        duration_seconds: Some(video["duration"].as_f64()?),
        bytes: None,
    })
}

pub async fn download(cfg: &Config, item: Candidate) -> Result<Material> {
    let limit = cfg.upload_max_bytes as u64;
    ensure!(
        item.bytes.is_none_or(|n| n <= limit),
        "素材超过本机导入上限"
    );
    // Only media requests may follow redirects. API credentials stay on
    // the API connection and never travel to the CDN.
    let media_client = Client::builder()
        .https_only(true)
        .user_agent("Frameflow/0.1 (https://github.com/Freedy-FA/video-workbench)")
        .connect_timeout(Duration::from_secs(8))
        .redirect(Policy::custom(|attempt| {
            let url = attempt.url();
            let host = url.host_str().unwrap_or("");
            if attempt.previous().len() < 4
                && url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && (matches!(
                    host,
                    "videos.pexels.com"
                        | "player.pexels.com"
                        | "player.vimeo.com"
                        | "upload.wikimedia.org"
                ) || host.ends_with(".vimeocdn.com"))
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()?;
    let mut response = media_client
        .get(&item.media)
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .context("连接素材站失败")?;
    ensure!(
        response.status().as_u16() == 200,
        "素材站下载失败 (HTTP {})，请重新搜索或手动导入",
        response.status()
    );
    ensure!(
        response.content_length().is_none_or(|n| n <= limit),
        "素材超过本机导入上限"
    );
    let pending = Pending::create(&cfg.data_dir, &item.name).await?;
    let mut output = File::create(pending.path()).await?;
    let mut size = 0;
    while let Some(chunk) = response.chunk().await.context("素材下载中断")? {
        size += chunk.len() as u64;
        ensure!(size <= limit, "素材超过本机导入上限");
        output.write_all(&chunk).await?;
    }
    output.flush().await?;
    drop(output);
    ensure!(
        size > 0 && item.bytes.is_none_or(|len| len == size),
        "下载不完整或素材已更新，请重新搜索"
    );
    pending
        .finish(cfg, item.name, item.credit, Some(item.source_url))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commons_keeps_plain_credits_but_not_the_download_link() {
        let mut p = json!({"title":"File:Coast.webm","imageinfo":[{
            "duration":2.25, "width":1920, "height":1080, "size":5024,
            "url":"https://upload.wikimedia.org/asset.webm",
            "thumburl":"https://thumb.wikimedia.org/preview.jpg",
            "descriptionurl":"https://commons.wikimedia.org/wiki/File:Coast.webm",
            "extmetadata":{"Artist":{"value":"<a href=\"/wiki/author\">A &amp; B</a>"},
                "LicenseShortName":{"value":"CC BY 4.0"},
                "LicenseUrl":{"value":"https://creativecommons.org/licenses/by/4.0/"}}
        }]});
        let item = commons(&p, true).unwrap();
        assert!(
            item.credit
                .starts_with("A & B · Wikimedia Commons · CC BY 4.0")
        );
        assert!(!serde_json::to_string(&item).unwrap().contains("asset.webm"));
        assert!(commons(&p, false).is_none());
        p["imageinfo"][0]["url"] = json!("https://upload.wikimedia.org.invalid/file");
        assert!(commons(&p, true).is_none());
        p["imageinfo"][0]["url"] = json!("https://upload.wikimedia.org/file");
        p["imageinfo"][0]["extmetadata"]["LicenseShortName"] = Value::Null;
        assert!(commons(&p, true).is_none());
    }

    #[tokio::test]
    async fn pexels_prefers_hd_mp4_and_limits_selection_to_known_results() {
        let p = json!({"id":5,"url":"https://www.pexels.com/video/5/","image":"https://images.pexels.com/poster.jpg",
        "user":{"name":"Example"},"duration":4,"video_files":[
            {"width":2160,"height":3840,"file_type":"video/mp4","link":"https://videos.pexels.com/4k.mp4"},
            {"width":1080,"height":1920,"file_type":"video/mp4","link":"https://videos.pexels.com/hd.mp4"},
            {"width":1080,"height":1920,"file_type":"video/mp4","link":"https://invalid.example/video.mp4"}
        ]});
        let item = pexels(&p, "coast").unwrap();
        let cache = Results::default();
        assert!(cache.lookup(item.id).await.is_none());
        cache.remember(std::slice::from_ref(&item)).await;
        assert_eq!(
            cache.lookup(item.id).await.unwrap().media,
            "https://videos.pexels.com/hd.mp4"
        );
    }
}
