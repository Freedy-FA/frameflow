use std::{path::Path, process::Stdio};

use anyhow::{Context, bail};
use serde_json::Value;
use tokio::{io::AsyncReadExt, process::Command};

use crate::models::{Shot, VideoAnalysis};

const DEFAULT_SCENE_THRESHOLD: f64 = 0.24;
const DEFAULT_MIN_SHOT_SECONDS: f64 = 0.45;

pub fn settings(
    scene_threshold: Option<f64>,
    min_shot_seconds: Option<f64>,
) -> anyhow::Result<(f64, f64)> {
    let threshold = scene_threshold.unwrap_or(DEFAULT_SCENE_THRESHOLD);
    let minimum = min_shot_seconds.unwrap_or(DEFAULT_MIN_SHOT_SECONDS);
    if !(0.05..=0.95).contains(&threshold) {
        bail!("镜头阈值范围为 0.05 到 0.95");
    }
    if !(0.25..=10.).contains(&minimum) {
        bail!("最短镜头范围为 0.25 到 10 秒");
    }
    Ok((threshold, minimum))
}

pub async fn analyze(
    ffmpeg: &str,
    ffprobe: &str,
    input: &Path,
    output_dir: &Path,
    threshold: f64,
    minimum: f64,
) -> anyhow::Result<VideoAnalysis> {
    if !input.is_file() {
        bail!("source video does not exist: {}", input.display());
    }
    tokio::fs::create_dir_all(output_dir).await?;

    let media = probe(ffprobe, input).await?;
    let mut starts = vec![0.];
    starts.extend(
        detect_cuts(
            ffmpeg,
            input,
            media.duration_seconds,
            threshold,
            minimum,
            None,
        )
        .await?,
    );

    let source_file = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("video")
        .to_owned();
    let mut shots = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().copied().enumerate() {
        let end = starts
            .get(index + 1)
            .copied()
            .unwrap_or(media.duration_seconds);
        if end - start < 0.05 {
            continue;
        }
        let frame = format!("shot-{:04}.jpg", index + 1);
        extract_frame(
            ffmpeg,
            input,
            start + ((end - start) * 0.5).min(0.45),
            &output_dir.join(&frame),
        )
        .await?;
        shots.push(Shot {
            index: shots.len() + 1,
            start_seconds: round3(start),
            end_seconds: round3(end),
            duration_seconds: round3(end - start),
            keyframe_file: frame,
        });
    }
    if shots.is_empty() {
        bail!("the video did not yield any analyzable shots");
    }

    // Keep usable video analysis even when a damaged or unsupported track fails.
    let audio = if media.has_audio {
        crate::audio::analyze(ffmpeg, input)
            .await
            .map_err(|e| {
                tracing::warn!(%e, "audio profiling failed");
            })
            .ok()
    } else {
        None
    };
    let analysis = VideoAnalysis {
        schema: "frameflow.analysis.v1".to_owned(),
        source_file,
        duration_seconds: round3(media.duration_seconds),
        width: media.width,
        height: media.height,
        frame_rate: media.frame_rate.map(round3),
        video_codec: media.video_codec,
        has_audio: media.has_audio,
        audio,
        scene_threshold: threshold,
        min_shot_seconds: minimum,
        shots,
    };
    write_report(output_dir, &analysis).await?;
    Ok(analysis)
}

#[derive(Debug)]
pub(crate) struct ProbeResult {
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    frame_rate: Option<f64>,
    video_codec: Option<String>,
    pub has_audio: bool,
}

pub(crate) async fn probe(command: &str, input: &Path) -> anyhow::Result<ProbeResult> {
    probe_media(command, input, false).await
}

pub(crate) async fn probe_media(
    command: &str,
    input: &Path,
    material: bool,
) -> anyhow::Result<ProbeResult> {
    let output = Command::new(command)
        .args(if material { crate::materials::VIDEO_OPTIONS } else { &[] })
        .args(["-v", "error", "-show_entries"])
        .arg("format=duration:stream=codec_type,codec_name,width,height,r_frame_rate,duration:stream_side_data=rotation")
        .args(["-of", "json"])
        .arg(input)
        .output()
        .await
        .with_context(|| format!("start FFprobe ({command})"))?;
    if !output.status.success() {
        bail!("FFprobe failed: {}", short_text(&output.stderr, 1600));
    }
    let root: Value = serde_json::from_slice(&output.stdout).context("decode FFprobe JSON")?;
    parse_probe(&root, material)
}

fn parse_probe(root: &Value, material: bool) -> anyhow::Result<ProbeResult> {
    let streams = root
        .get("streams")
        .and_then(Value::as_array)
        .context("FFprobe returned no streams")?;
    let video = streams
        .iter()
        .find(|stream| stream.get("codec_type").and_then(Value::as_str) == Some("video"))
        .context("source has no video stream")?;
    let duration_seconds = video
        .get("duration")
        .and_then(number_from_value)
        .filter(|seconds| material && seconds.is_finite() && *seconds > 0.)
        .or_else(|| root.pointer("/format/duration").and_then(number_from_value))
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .context("FFprobe returned no valid duration")?;
    let mut width = video.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
    let mut height = video.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
    // Match FFmpeg's display orientation for reference shots and materials.
    // Other stream side data can precede the display matrix.
    if video
        .get("side_data_list")
        .and_then(Value::as_array)
        .and_then(|items| items.iter().find_map(|item| item.get("rotation")?.as_i64()))
        .is_some_and(|angle| angle.rem_euclid(180) == 90)
    {
        std::mem::swap(&mut width, &mut height);
    }
    if width == 0 || height == 0 {
        bail!("FFprobe returned invalid video dimensions");
    }
    Ok(ProbeResult {
        duration_seconds,
        width,
        height,
        frame_rate: video
            .get("r_frame_rate")
            .and_then(Value::as_str)
            .and_then(parse_fraction),
        video_codec: video
            .get("codec_name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        has_audio: streams
            .iter()
            .any(|stream| stream.get("codec_type").and_then(Value::as_str) == Some("audio")),
    })
}

fn number_from_value(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn parse_fraction(value: &str) -> Option<f64> {
    let (numerator, denominator) = value.split_once('/')?;
    let numerator: f64 = numerator.parse().ok()?;
    let denominator: f64 = denominator.parse().ok()?;
    (denominator != 0.0).then_some(numerator / denominator)
}

const SAMPLE_RATE: usize = 12;
const FRAME_SIZE: usize = 64 * 36 * 3;

// Compare the spatial color change with the share of pixels that changed visibly.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    let mut total = 0usize;
    let mut changed = 0usize;
    for (x, y) in a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0) {
        let delta = (0..3).map(|i| x[i].abs_diff(y[i]) as usize).sum::<usize>();
        total += delta;
        changed += usize::from(delta >= 3 * 40);
    }
    let mean = total as f64 / (a.len() as f64 * 255.0);
    let coverage = (3 * changed) as f64 / a.len() as f64;
    (0.55 * mean + 0.45 * coverage) * (coverage / 0.35).min(1.0)
}

fn is_transition(before: &[u8], current: &[u8], after: &[u8], threshold: f64) -> bool {
    // A single flash returns to its previous scene in the following sample.
    difference(before, current) >= threshold && difference(before, after) >= threshold * 0.7
}

fn mean_delta(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(left, right)| left.abs_diff(*right) as usize)
        .sum::<usize>() as f64
        / (a.len() as f64 * 255.)
}

// Samples c|d straddle the proposed cut. Compare the settled frames either side
// of a short dissolve, while rejecting a flash, steady motion or a tiny overlay.
fn transition_score(frames: &[Vec<u8>; 6], threshold: f64) -> Option<f64> {
    let [a, b, c, d, e, f] = frames;
    let step = mean_delta(c, d);
    if step < threshold * 0.19 {
        return None;
    }
    let hard = is_transition(c, d, e, threshold);
    if !hard && step < threshold * 0.25 {
        return None;
    }
    if step < mean_delta(b, c) || step <= mean_delta(d, e) {
        return None;
    }
    let outer = mean_delta(a, f);
    let inner = mean_delta(b, e);
    let motion = (mean_delta(a, b) + mean_delta(e, f)) * 0.5;
    if outer.min(inner) < threshold * 0.31 || outer < step * 0.48 {
        return None;
    }
    if !hard {
        if step < motion * 1.55 {
            return None;
        }
        let visible = c
            .as_chunks::<3>()
            .0
            .iter()
            .zip(d.as_chunks::<3>().0)
            .filter(|(l, r)| (0..3).map(|i| l[i].abs_diff(r[i]) as usize).sum::<usize>() >= 3 * 16)
            .count();
        if visible * 3 < c.len() / 3 {
            return None;
        }
    }
    Some(step / (0.035 + motion))
}

fn record_peak(peaks: &mut Vec<(f64, f64)>, time: f64, score: f64, minimum: f64) {
    if let Some(last) = peaks.last_mut()
        && time - last.0 < minimum - 1e-6
    {
        if score > last.1 {
            *last = (time, score);
        }
    } else {
        peaks.push((time, score));
    }
}

/// Full-task analysis samples at 12 Hz. For an editor selection decode only
/// the requested source range and locate cuts on the editor's 30 fps grid.
pub(crate) async fn detect_cuts(
    command: &str,
    input: &Path,
    duration: f64,
    threshold: f64,
    minimum: f64,
    selection_start: Option<f64>,
) -> anyhow::Result<Vec<f64>> {
    let mut cmd = Command::new(command);
    cmd.args(["-nostdin", "-v", "error"]);
    let rate = if let Some(start) = selection_start {
        cmd.args(crate::materials::VIDEO_OPTIONS).args([
            "-ss",
            &start.to_string(),
            "-t",
            &duration.to_string(),
        ]);
        30
    } else {
        SAMPLE_RATE
    };
    let mut child = cmd
        .arg("-i")
        .arg(input)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &format!("fps={rate},scale=64:36:flags=area"),
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("start video decoder ({command})"))?;
    let mut frames = child.stdout.take().context("missing decoder stream")?;
    let mut window: [Vec<u8>; 6] = std::array::from_fn(|_| vec![0; FRAME_SIZE]);
    let mut peaks = vec![];
    let mut count = 0;
    loop {
        window.rotate_left(1);
        if frames.read(&mut window[5][..1]).await? == 0 {
            break;
        }
        frames
            .read_exact(&mut window[5][1..])
            .await
            .context("incomplete video frame")?;
        count += 1;
        if count < 6 {
            continue;
        }
        let time = (count - 3) as f64 / rate as f64;
        if time >= minimum
            && duration - time >= minimum
            && let Some(score) = transition_score(&window, threshold)
        {
            record_peak(&mut peaks, time, score, minimum);
        }
    }
    if !child.wait().await?.success() {
        bail!("视频解码失败，无法分析镜头");
    }
    Ok(peaks.into_iter().map(|(time, _)| time).collect())
}

async fn extract_frame(
    command: &str,
    input: &Path,
    timestamp: f64,
    output: &Path,
) -> anyhow::Result<()> {
    let result = Command::new(command)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss"])
        .arg(format!("{timestamp:.3}"))
        .arg("-i")
        .arg(input)
        .args(["-frames:v", "1", "-vf", "scale=640:-2"])
        .arg(output)
        .output()
        .await
        .with_context(|| format!("start FFmpeg keyframe extraction ({command})"))?;
    if !result.status.success() || !output.is_file() {
        bail!(
            "FFmpeg keyframe extraction failed: {}",
            short_text(&result.stderr, 1200)
        );
    }
    Ok(())
}

async fn write_report(output_dir: &Path, analysis: &VideoAnalysis) -> anyhow::Result<()> {
    let json = serde_json::to_vec_pretty(analysis)?;
    tokio::fs::write(output_dir.join("analysis.json"), json).await?;
    let mut markdown = format!(
        "# 视频镜头分析\n\n- 文件：{}\n- 时长：{} 秒\n- 画面：{} × {}\n- 镜头数：{}\n- 场景阈值：{:.2}\n- 最短镜头：{:.2} 秒\n\n| 镜头 | 开始 | 结束 | 时长 | 关键帧 |\n|---:|---:|---:|---:|---|\n",
        analysis.source_file,
        analysis.duration_seconds,
        analysis.width,
        analysis.height,
        analysis.shots.len(),
        analysis.scene_threshold,
        analysis.min_shot_seconds,
    );
    for shot in &analysis.shots {
        markdown.push_str(&format!(
            "| {} | {:.3}s | {:.3}s | {:.3}s | {} |\n",
            shot.index,
            shot.start_seconds,
            shot.end_seconds,
            shot.duration_seconds,
            shot.keyframe_file,
        ));
    }
    let audio = match &analysis.audio {
        Some(p) => format!(
            "混合音轨前 {:.2} 秒，平均电平 {:.1} dBFS，峰值 {:.1} dBFS，低于 −50 dBFS 的时间占 {}%。{}",
            p.seconds,
            p.rms_dbfs,
            p.peak_dbfs,
            p.quiet_percent,
            p.pulse_bpm.map_or_else(
                || "未检出稳定脉冲。".into(),
                |bpm| format!("估计脉冲约 {bpm} BPM，可能包含人声或音效。")
            )
        ),
        None if analysis.has_audio => "音轨暂时无法测量。".to_owned(),
        None => "无音轨。".to_owned(),
    };
    markdown.push_str(&format!("\n## 声音\n\n{audio}\n"));
    markdown
        .push_str("\n镜头边界来自本地画面变化检测，只用于辅助剪辑，不代表语义理解或版权判断。\n");
    tokio::fs::write(output_dir.join("ANALYSIS.md"), markdown).await?;

    let mut cards = String::new();
    for shot in &analysis.shots {
        cards.push_str(&format!(
            "<article><img src=\"/api/tasks/{}/shots/{}/frame\" alt=\"镜头 {} 关键帧\"><p>镜头 {:02} · {:.2}s–{:.2}s</p></article>",
            html_escape(output_dir.file_name().and_then(|name| name.to_str()).unwrap_or_default()),
            shot.index,
            shot.index,
            shot.index,
            shot.start_seconds,
            shot.end_seconds,
        ));
    }
    let report = format!(
        "<!doctype html><html lang=\"zh-CN\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>视频镜头分析</title><style>body{{font:15px Segoe UI,Microsoft YaHei,sans-serif;max-width:1080px;margin:40px auto;padding:0 20px;color:#24251f}}.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:16px}}article{{border:1px solid #ddd;border-radius:12px;overflow:hidden}}img{{display:block;width:100%;aspect-ratio:16/9;object-fit:cover}}p{{padding:0 12px;font-size:13px}}</style><h1>{}</h1><p>{:.2}s · {}×{} · {} 个镜头 · 场景阈值 {:.2} · 最短镜头 {:.2} 秒</p><div class=\"grid\">{}</div><p>依据画面变化估算硬切和短叠化，快速运动也可能触发分段。</p></html>",
        html_escape(&analysis.source_file),
        analysis.duration_seconds,
        analysis.width,
        analysis.height,
        analysis.shots.len(),
        analysis.scene_threshold,
        analysis.min_shot_seconds,
        cards,
    );
    tokio::fs::write(
        output_dir.join("report.html"),
        format!("{report}<p>{audio}</p>"),
    )
    .await?;
    Ok(())
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn short_text(bytes: &[u8], max_chars: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars();
    let clipped: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{clipped}…")
    } else {
        clipped
    }
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_and_materials_share_display_dimensions() {
        for (rotation, dimensions) in [
            (90, (180, 320)),
            (-90, (180, 320)),
            (270, (180, 320)),
            (180, (320, 180)),
            (0, (320, 180)),
        ] {
            let probe = serde_json::json!({
                "format": {"duration": "2.5"},
                "streams": [{"codec_type":"video", "width":320, "height":180, "duration":"2",
                    "side_data_list":[{}, {"rotation":rotation}]}]
            });
            for material in [false, true] {
                let media = parse_probe(&probe, material).unwrap();
                assert_eq!((media.width, media.height), dimensions);
                assert_eq!(media.duration_seconds, if material { 2. } else { 2.5 });
            }
        }
    }

    #[test]
    fn detects_dissolves_without_splitting_flashes_or_continuous_motion() {
        let score = |samples: [u8; 6]| transition_score(&samples.map(|v| vec![v; 12]), 0.24);
        assert!(score([20, 20, 29, 49, 60, 60]).is_some());
        assert!(score([10, 10, 10, 240, 10, 10]).is_none());
        assert!(score([10, 10, 10, 200, 200, 10]).is_none());
        assert!(score([0, 20, 40, 60, 80, 100]).is_none());
        assert!(score([40, 40, 40, 130, 130, 130]).is_some());
    }
    #[test]
    fn keeps_stronger_peak_and_fast_cuts() {
        let mut peaks = Vec::new();
        for (t, score) in [(2., 1.), (2.1, 2.), (2.6, 1.)] {
            record_peak(&mut peaks, t, score, 0.45);
        }
        assert_eq!(peaks, vec![(2.1, 2.), (2.6, 1.)]);
        assert!(settings(None, Some(0.)).is_err());
    }
    #[test]
    fn separates_hard_cuts_from_flashes_and_small_changes() {
        let dark = [10; 12];
        let light = [200; 12];
        let mut spot = dark;
        spot[..3].fill(255);
        assert!(is_transition(
            &dark,
            &light,
            &light,
            DEFAULT_SCENE_THRESHOLD
        ));
        assert!(!is_transition(
            &dark,
            &light,
            &dark,
            DEFAULT_SCENE_THRESHOLD
        ));
        assert!(!is_transition(&dark, &spot, &spot, DEFAULT_SCENE_THRESHOLD));
        assert!(!is_transition(&dark, &dark, &dark, DEFAULT_SCENE_THRESHOLD));
    }
}
