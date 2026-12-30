use super::{AppState, Delivery, Mode, VideoTask, browser::Tab, sites::Site};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio::time::{Duration, Instant, sleep};

pub(super) struct Media {
    video: PathBuf,
    covers: Vec<(String, PathBuf)>,
    title: String,
    description: String,
    tags: Vec<String>,
}

fn file_in(path: &Path, dir: &Path) -> Result<PathBuf> {
    // Reject symlinks that happen to have a plausible name under the media root.
    let resolved = path
        .canonicalize()
        .context("作品文件丢失，请重新导入或生成")?;
    ensure!(
        path.parent() == Some(dir)
            && !path.symlink_metadata()?.is_symlink()
            && resolved.parent() == Some(dir.canonicalize()?.as_path())
            && resolved.is_file()
            && resolved.metadata()?.len() > 0,
        "作品文件无效"
    );
    Ok(resolved)
}

impl Media {
    pub(super) async fn load(s: &AppState, task: &VideoTask) -> Result<Self> {
        let root = &s.config.data_dir;
        let (video, dir) = match &task.rendered_path {
            Some(path) => (path, "renders"),
            None => (task.file_path.as_ref().context("缺少视频文件")?, "media"),
        };
        let video = file_in(Path::new(video), &root.join(dir))?;
        ensure!(
            matches!(
                video.extension().and_then(|v| v.to_str()),
                Some("mp4" | "mov" | "m4v" | "webm" | "avi" | "mkv")
            ),
            "请先渲染为 MP4"
        );
        let mut covers = vec![];
        for cover in &task.covers {
            let path = crate::covers::path(root, &task.id, cover)?;
            ensure!(
                crate::covers::SLOTS.contains(&cover.ratio.as_str()),
                "封面比例无效"
            );
            covers.push((
                cover.ratio.clone(),
                file_in(&path, &root.join("covers").join(&task.id))?,
            ));
        }
        Ok(Self {
            video,
            covers,
            title: task.title.clone(),
            description: task.description.clone(),
            tags: task.tags.clone(),
        })
    }
}

fn parameters(site: &Site, d: &Delivery) -> Value {
    json!({"url":site.upload,"platform":d.platform,"mode":d.mode,"statement":d.creative_statement,
        "job":d.job_id,"title":d.title})
}

fn receipt(d: &mut Delivery, site: &Site, data: &Value) -> bool {
    let result = data["state"].as_str();
    let (status, msg) = match result {
        Some("published") if d.mode != Mode::Draft => ("success", "平台显示发布成功"),
        Some("submitted") if d.mode != Mode::Draft => ("submitted", "平台已接收，等待审核"),
        Some("draft") if d.mode != Mode::Publish => ("draft", "平台已确认保存草稿"),
        _ => return false,
    };
    let link = data["link"].as_str().and_then(|v| site.work_link(v));
    if d.status == status && (link.is_none() || link == d.work_url) {
        return false;
    }
    if link.is_some() {
        d.work_url = link;
    }
    d.update(status, msg);
    true
}

pub(super) async fn check_result(tab: &mut Tab, site: &Site, d: &mut Delivery) -> Result<bool> {
    let reply = tab.form("receipt", &parameters(site, d)).await?;
    Ok(receipt(d, site, &reply))
}

pub(super) async fn check_upload_page(tab: &mut Tab, site: &Site, platform: &str) -> Result<()> {
    wait_upload_input(tab, &json!({"url":site.upload,"platform":platform})).await
}

async fn wait_upload_input(tab: &mut Tab, args: &Value) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(35);
    let mut activated = false;
    loop {
        let reply = tab
            .form(if activated { "probe" } else { "prepare" }, args)
            .await?;
        match reply["state"].as_str() {
            Some("file") => return Ok(()),
            Some("activated") => activated = true,
            Some("login") => bail!("请在该账号的独立窗口登录，完成后重新分发"),
            Some("verification") => bail!("请先在浏览器完成平台验证"),
            Some("foreign") => bail!("发布页已跳转，请在分发账号中检查登录状态"),
            _ => {}
        }
        ensure!(
            Instant::now() < deadline,
            "未找到视频上传入口，请检查登录状态或平台页面"
        );
        sleep(Duration::from_millis(400)).await;
    }
}

pub(super) async fn deliver(
    tab: &mut Tab,
    site: &Site,
    media: &Media,
    d: &mut Delivery,
    touched: &mut bool,
) -> Result<()> {
    let mut args = parameters(site, d);
    wait_upload_input(tab, &args).await?;
    *touched = true;
    if !tab.file("video", &args, &media.video).await? {
        *touched = false;
        bail!("视频上传入口已变化，请人工核对");
    }
    args["description"] = json!(d.description.as_ref().unwrap_or(&media.description));
    args["tags"] = json!(d.tags.as_ref().unwrap_or(&media.tags));
    args["title"] = json!(d.title.as_ref().unwrap_or(&media.title));
    args["covers"] = json!(
        media
            .covers
            .iter()
            .map(|(ratio, _)| ratio)
            .collect::<Vec<_>>()
    );
    let deadline = Instant::now() + Duration::from_secs(900);
    let mut idle = Instant::now();
    loop {
        let state = tab.form("progress", &args).await?;
        match state["state"].as_str() {
            Some("login" | "verification") => {
                d.update("review", "平台要求登录或验证，请在独立窗口处理。未点击提交");
                return Ok(());
            }
            Some("rejected") => {
                d.update("failed", "平台提示视频上传失败，未点击提交");
                return Ok(());
            }
            Some("uploading") => idle = Instant::now(),
            Some("editor") => break,
            Some("different") => bail!("待发布视频或页面已变化，未提交"),
            Some("foreign") => bail!("上传后页面已跳转"),
            _ => {}
        }
        if Instant::now() > deadline || idle.elapsed() > Duration::from_secs(40) {
            d.update(
                "review",
                "尚未确认视频处理或编辑器状态，请在发布页核对。未点击提交",
            );
            return Ok(());
        }
        sleep(Duration::from_millis(600)).await;
    }
    if tab.form("fill", &args).await?["state"] != "filled" {
        d.update("review", "编辑页已变化，请核对视频和文案。未点击提交");
        return Ok(());
    }
    for (ratio, path) in &media.covers {
        if !tab.file(ratio, &args, path).await? {
            d.update(
                "review",
                format!("请在平台手动设置 {ratio} 封面并核对文案。未点击提交"),
            );
            return Ok(());
        }
        sleep(Duration::from_millis(400)).await;
    }
    for _ in 0..4 {
        let result = tab.form("declare", &args).await?;
        if result["state"] != "changed" {
            break;
        }
        sleep(Duration::from_millis(400)).await;
    }
    // Allow controlled form components to re-render, then read the fields back
    // in the same browser operation that can click the final button.
    sleep(Duration::from_millis(450)).await;
    let wait = Instant::now();
    let state = loop {
        let result = tab.form("confirm", &args).await?;
        if result["state"] != "busy" || wait.elapsed() > Duration::from_secs(90) {
            break result;
        }
        sleep(Duration::from_millis(550)).await;
    };
    let reason = match state["state"].as_str() {
        Some("clicked") => None,
        Some("assist") => Some("已填写，请在独立窗口核对后手动提交"),
        Some("fields") => Some("标题、简介或话题未能完整回读，请在平台核对"),
        Some("statement") => Some("创作声明未能核实，请在平台选择声明"),
        Some("different") => Some("视频选择已变化，请在平台重新核实文件"),
        Some("rejected") => Some("平台提示上传或转码失败，请在平台核对"),
        Some("cover") => Some("请核对平台封面与裁切结果"),
        Some("verification") => Some("平台要求验证，请在独立窗口完成"),
        Some("busy") => Some("视频仍在处理，请检查上传进度"),
        Some("button") if d.mode == Mode::Draft => {
            Some("未找到可用的存草稿按钮，请在平台检查草稿功能")
        }
        _ => Some("发布页状态或提交按钮不明确，请人工核对"),
    };
    if let Some(reason) = reason {
        d.update("review", format!("{reason}。未点击提交"));
        return Ok(());
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if check_result(tab, site, d).await? {
            return Ok(());
        }
        if Instant::now() > deadline {
            d.update(
                "unknown",
                "已点击提交，未收到明确回执。请在平台核对，勿重复提交",
            );
            return Ok(());
        }
        sleep(Duration::from_millis(450)).await;
    }
}
