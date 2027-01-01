use super::{AppState, timeline::*};
use crate::{
    analysis,
    materials::{Material, VIDEO_OPTIONS},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::SystemTime};
use tokio::{fs, process::Command, sync::Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub media: Media,
    pub name: String,
    pub credit: String,
    pub source_url: Option<String>,
    pub frames: Option<u32>,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub ai_generated: bool,
}
#[derive(Clone)]
pub struct Source {
    pub asset: Asset,
    /// Original probe precision for timeline-source, outside saved snapshots.
    pub duration_seconds: Option<f64>,
    pub path: PathBuf,
    pub options: &'static [&'static str],
}
pub type Catalog = HashMap<Media, Source>;

/// Sample the *composited* preview, including transitions, titles and overlays.
/// Frame numbers refer to the resulting cut, not to the original media.
pub(super) async fn contact_sheet(
    s: &AppState,
    file: &std::path::Path,
    frames: &[u32],
    columns: usize,
    outline: &str,
) -> Result<Vec<u8>> {
    let select = frames
        .iter()
        .map(|f| format!("eq(n\\,{f})"))
        .collect::<Vec<_>>()
        .join("+");
    let rows = frames.len().div_ceil(columns);
    let filter = format!(
        "select={select},tile={columns}x{rows}:nb_frames={}{outline}",
        frames.len()
    );
    let output = Command::new(&s.config.ffmpeg_command)
        .kill_on_drop(true)
        .args(["-nostdin", "-v", "error", "-threads", "2", "-i"])
        .arg(file)
        .args([
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-an",
            "-threads",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .output()
        .await?;
    ensure!(
        output.status.success() && output.stdout.starts_with(&[0xff, 0xd8]),
        "无法从渲染预览提取指定帧"
    );
    Ok(output.stdout)
}

/// Eight evenly spaced source samples for the visible edit. Seek directly on
/// long takes so zooming the timeline never decodes an entire half-hour clip.
pub(super) async fn filmstrip(s: &AppState, src: &Source, c: &Clip) -> Result<Vec<u8>> {
    let n = src.asset.frames.context("静态图片请使用素材缩略图")?;
    let span = c
        .source_span(c.frames)
        .max(1)
        .min(n.saturating_sub(c.in_frame));
    ensure!(span > 0, "片段入点超出素材范围");
    let mut cmd = Command::new(&s.config.ffmpeg_command);
    cmd.kill_on_drop(true)
        .args(["-nostdin", "-v", "error", "-filter_complex_threads", "1"]);
    let scale = "scale=112:64:force_original_aspect_ratio=increase:flags=fast_bilinear,crop=112:64,setsar=1";
    let mut graph = String::new();
    if span <= 30 * FPS {
        cmd.args(src.options)
            .args([
                "-threads",
                "2",
                "-ss",
                &seconds(c.in_frame).to_string(),
                "-t",
                &seconds(span).to_string(),
                "-i",
            ])
            .arg(&src.path);
        graph = format!(
            "[0:v:0]setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration=4,fps=240/{span}:round=near,trim=end_frame=8,{scale},tile=8x1[out]"
        );
    } else {
        for i in 0..8 {
            let at = c.in_frame + ((2 * i + 1) * span / 16);
            cmd.args(src.options)
                .args(["-threads", "1", "-ss", &seconds(at).to_string(), "-i"])
                .arg(&src.path);
            graph.push_str(&format!(
                "[{i}:v:0]trim=end_frame=1,setpts=PTS-STARTPTS,{scale}[v{i}];"
            ));
        }
        graph.push_str("[v0][v1][v2][v3][v4][v5][v6][v7]hstack=inputs=8[out]");
    }
    let output = cmd
        .args([
            "-filter_complex",
            &graph,
            "-map",
            "[out]",
            "-frames:v",
            "1",
            "-an",
            "-threads",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "5",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .output()
        .await?;
    ensure!(
        output.status.success() && output.stdout.starts_with(&[0xff, 0xd8]),
        "无法提取片段缩略图"
    );
    Ok(output.stdout)
}

pub(super) async fn scene_points(
    cfg: &crate::config::Config,
    src: &Source,
    start: u32,
    end: u32,
    threshold: Option<f64>,
    minimum: Option<f64>,
) -> Result<Vec<u32>> {
    ensure!(
        src.asset.width > 0 && src.asset.frames.is_some(),
        "请选择视频素材识别镜头"
    );
    ensure!(
        start < end && end - start <= LIMIT && end <= src.asset.frames.unwrap(),
        "请在原视频中选择不超过 30 分钟的区间"
    );
    let (threshold, minimum) = analysis::settings(threshold, minimum)?;
    let cuts = analysis::detect_cuts(
        &cfg.ffmpeg_command,
        &src.path,
        seconds(end - start),
        threshold,
        minimum,
        Some(seconds(start)),
    )
    .await?;
    Ok(cuts
        .into_iter()
        .map(|at| start + frame(at))
        .filter(|&at| at > start && at < end)
        .collect())
}

#[derive(Default, Clone)]
pub struct Cache(Arc<Mutex<HashMap<PathBuf, Cached>>>);
#[derive(Clone)]
struct Cached {
    stamp: (SystemTime, u64),
    duration_seconds: f64,
    width: u32,
    height: u32,
    audio: bool,
}

impl Cache {
    async fn probe(&self, s: &AppState, path: &PathBuf, audio_only: bool) -> Result<Cached> {
        let meta = fs::metadata(path).await.context("素材已丢失，请重新导入")?;
        let stamp = (meta.modified()?, meta.len());
        if let Some(old) = self.0.lock().await.get(path).filter(|e| e.stamp == stamp) {
            return Ok(old.clone());
        }
        let info = if audio_only {
            let out = Command::new(&s.config.ffprobe_command)
                .kill_on_drop(true)
                .args(VIDEO_OPTIONS)
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "a:0",
                    "-show_entries",
                    "stream=duration",
                    "-of",
                    "csv=p=0",
                ])
                .arg(path)
                .output()
                .await?;
            let duration = String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<f64>()
                .context("无法读取音频时长")?;
            ensure!(
                out.status.success() && duration.is_finite() && duration > 0.,
                "无法解码音频"
            );

            Cached {
                stamp,
                duration_seconds: duration,
                width: 0,
                height: 0,
                audio: true,
            }
        } else {
            let v = analysis::probe_media(&s.config.ffprobe_command, path, true).await?;
            Cached {
                stamp,
                duration_seconds: v.duration_seconds,
                width: v.width,
                height: v.height,
                audio: v.has_audio,
            }
        };
        let mut cache = self.0.lock().await;
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(path.clone(), info.clone());
        Ok(info)
    }

    pub async fn resolve(&self, s: &AppState, media: Media) -> Result<Source> {
        let root = &s.config.data_dir;
        let mut asset = Asset {
            media,
            name: String::new(),
            credit: String::new(),
            source_url: None,
            frames: None,
            has_audio: false,
            width: 0,
            height: 0,
            ai_generated: false,
        };
        let (path, options) = match media {
            Media::Task(id) => {
                let t = s
                    .store
                    .get(&id.to_string())
                    .await
                    .context("来源任务不存在")?;
                let path = PathBuf::from(t.file_path.context("来源任务尚未生成视频")?);
                ensure!(
                    path.parent() == Some(root.join("media").as_path()),
                    "视频不在本机工作台内"
                );
                asset.name = t.title;
                asset.source_url = t.source_url;
                asset.ai_generated = t.production.is_some_and(|p| !p.local_only)
                    || t.edit
                        .is_some_and(|e| e.assets.iter().any(|a| a.ai_generated));
                (path, VIDEO_OPTIONS)
            }
            Media::Material(id) => {
                let item = Material::load(root, id)
                    .await
                    .context("找不到这份本机素材")?;
                let path = item.path(root);
                let options = item.input_options();
                asset.name = item.name;
                asset.credit = item.credit;
                asset.ai_generated = asset.credit.starts_with("AI 生成 · ");
                asset.source_url = item.source_url;
                if item.duration_seconds.is_none() {
                    asset.width = item.width;
                    asset.height = item.height;
                    return Ok(Source {
                        asset,
                        duration_seconds: None,
                        path,
                        options,
                    });
                }
                (path, options)
            }
            Media::Music(id) => {
                let path = root.join("music").join(format!("{id}.m4a"));
                ensure!(path.is_file(), "找不到导入的音频");
                asset.name = "本机音频".to_owned();
                (path, VIDEO_OPTIONS)
            }
        };
        let info = self
            .probe(s, &path, matches!(media, Media::Music(_)))
            .await?;
        asset.has_audio = info.audio;
        asset.frames = Some(frame(info.duration_seconds).max(1));
        asset.width = info.width;
        asset.height = info.height;
        Ok(Source {
            asset,
            duration_seconds: Some(info.duration_seconds),
            path,
            options,
        })
    }

    pub async fn catalog(&self, s: &AppState, t: &Timeline) -> Result<Catalog> {
        t.validate()?;
        let mut result = Catalog::new();
        let clips = t.clips.iter().flat_map(|c| [c.media, c.audio().0]);
        let layers = t.layers.iter().filter_map(|l| l.content.media());
        for m in clips.chain(layers) {
            if let std::collections::hash_map::Entry::Vacant(v) = result.entry(m) {
                v.insert(self.resolve(s, m).await?);
            }
        }
        for (i, c) in t.clips.iter().enumerate() {
            let span = c.source_span(c.frames);
            let source = &result[&c.media].asset;
            check_span(source, c.in_frame, span).with_context(|| format!("第 {} 段", i + 1))?;
            if let Some(m) = &c.mix {
                let (media, start) = m.audio();
                let mix = &result[&media].asset;
                ensure!(mix.has_audio, "第 {} 段的混音轨已丢失", i + 1);
                check_span(mix, start, span)
                    .with_context(|| format!("第 {} 段原成片混音", i + 1))?;
            }
        }
        for (i, l) in t.layers.iter().enumerate() {
            match &l.content {
                Content::Overlay {
                    media, in_frame, ..
                } => check_span(&result[media].asset, *in_frame, l.frames)
                    .with_context(|| format!("画中画 {}", i + 1))?,
                Content::Sound {
                    media,
                    in_frame,
                    repeat,
                    ..
                } => {
                    let a = &result[media].asset;
                    ensure!(a.has_audio, "第 {} 个附加片段没有音轨", i + 1);
                    if !*repeat {
                        check_span(a, *in_frame, l.frames)
                            .with_context(|| format!("音频 {}", i + 1))?;
                    }
                }
                Content::Text { .. } => {}
            }
        }
        Ok(result)
    }
}

fn check_span(asset: &Asset, start: u32, len: u32) -> Result<()> {
    if let Some(n) = asset.frames {
        // Quantizing a boundary after retiming can shift the end by one frame.
        ensure!(
            start < n && u64::from(start) + u64::from(len) <= u64::from(n) + 1,
            "「{}」仅有 {:.2} 秒，请提前入点或缩短时长",
            asset.name,
            seconds(n)
        );
    }
    Ok(())
}

pub fn assets(c: &Catalog) -> Vec<Asset> {
    let mut v: Vec<_> = c.values().map(|m| m.asset.clone()).collect();
    v.sort_by(|a, b| a.name.cmp(&b.name).then(a.media.cmp(&b.media)));
    v
}
