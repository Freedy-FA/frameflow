//! Build an independent, silent rough cut from library items. No reference
//! media path is passed to FFmpeg. Encoding one shot at a time bounds decoder
//! memory and avoids the Windows command-line length limit.
use std::path::Path;

use anyhow::{Context, Result, ensure};
use tokio::{fs, process::Command};
use uuid::Uuid;

use crate::{
    AppState, analysis,
    config::Config,
    materials::Library,
    models::{Clip, Montage, Stage, VideoTask},
    providers::ffmpeg,
};

const FPS: f64 = 30.;

pub fn snapshot(task: &VideoTask, aspect: String, library: &Library) -> Result<Montage> {
    ffmpeg::dimensions(&aspect)?;
    let shots = &task.analysis.as_ref().context("请先分析镜头")?.shots;
    ensure!(
        !shots.is_empty() && task.shot_plan.len() == shots.len(),
        "请先为全部镜头配素材"
    );
    let mut clips = Vec::with_capacity(shots.len());
    for (shot, choice) in shots.iter().zip(&task.shot_plan) {
        let item = choice
            .material_id
            .and_then(|id| library.get(&id))
            .with_context(|| format!("镜头 {} 缺少素材", shot.index))?;
        ensure!(
            shot.index == choice.index && item.fits(choice.in_seconds, shot.duration_seconds),
            "镜头 {} 的入点或时长无效",
            shot.index
        );
        clips.push(Clip {
            index: shot.index,
            start_seconds: shot.start_seconds,
            end_seconds: shot.end_seconds,
            material_id: item.id,
            name: item.name.clone(),
            credit: item.credit.clone(),
            source_url: item.source_url.clone(),
            in_seconds: choice.in_seconds,
        });
    }
    Ok(Montage {
        reference_id: task.id.clone(),
        aspect,
        clips,
    })
}

pub async fn run(state: AppState, mut child: VideoTask, library: Library) {
    let root = &state.config.data_dir;
    let work = root
        .join("renders")
        .join(format!("montage-{}", Uuid::new_v4()));
    let output = root.join("media").join(format!("{}.mp4", child.id));
    let montage = child.montage.as_ref().expect("new montage task");
    let result = encode(
        &state.config,
        montage,
        &library,
        &work,
        &output,
        Quality::Full,
    )
    .await;
    let _ = fs::remove_dir_all(&work).await;
    match result {
        Ok(()) => {
            child.file_path = Some(output.display().to_string());
            child.stage = Stage::Ready;
        }
        Err(error) => {
            let _ = fs::remove_file(&output).await;
            child.stage = Stage::Failed;
            child.last_error = Some(format!(
                "生成粗剪失败，请回到参考任务调整素材后重试。{error:#}"
            ));
        }
    }
    if let Err(error) = state.store.save(child).await {
        tracing::error!(%error, "could not save montage result");
    }
}

pub(crate) async fn execute(command: &mut Command) -> Result<String> {
    let result = command
        .kill_on_drop(true)
        .output()
        .await
        .context("启动 FFmpeg 失败")?;
    ensure!(
        result.status.success(),
        "FFmpeg {}",
        String::from_utf8_lossy(&result.stderr)
            .chars()
            .take(500)
            .collect::<String>()
    );
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

// Quantize boundaries, not individual lengths, to avoid cumulative drift.
fn frame_at(seconds: f64) -> u64 {
    (seconds * FPS).round() as u64
}

pub(crate) enum Quality {
    Full,
    Preview { grade: Option<&'static str> },
}

pub(crate) async fn encode(
    cfg: &Config,
    montage: &Montage,
    library: &Library,
    work: &Path,
    output: &Path,
    quality: Quality,
) -> Result<()> {
    fs::create_dir(work).await?;
    let (w, h) = ffmpeg::dimensions(&montage.aspect)?;
    let (w, h, grade, speed, crf) = match quality {
        Quality::Full => (w, h, None, "veryfast", "20"),
        Quality::Preview { grade } => (w / 3, h / 3, grade, "ultrafast", "25"),
    };
    let grade = grade.map_or_else(String::new, |f| format!(",{f}"));
    // Crop before scaling to avoid expanding panoramic stills to huge frames.
    let filter = format!(
        "fps=30:start_time=0,crop='min(iw,ih*{w}/{h})':'min(ih,iw*{h}/{w})',scale={w}:{h},setsar=1,format=yuv420p{grade},tpad=stop_mode=clone"
    );
    let mut playlist = String::new();
    let mut total = 0;
    for clip in &montage.clips {
        let item = &library[&clip.material_id];
        let frames = frame_at(clip.end_seconds)
            .checked_sub(total)
            .filter(|n| *n > 0)
            .context("无效镜头边界")?;
        total += frames;
        let filename = format!("shot-{}.mp4", clip.index);
        let mut command = Command::new(&cfg.ffmpeg_command);
        command
            .args(["-nostdin", "-v", "error", "-progress", "pipe:1"])
            .args(item.input_options());
        let pad = if item.duration_seconds.is_none() {
            // Decode and scale a still only once. -frames:v limits the output.
            command.args(["-framerate", "30"]);
            -1
        } else {
            command.arg("-ss").arg(format!("{:.6}", clip.in_seconds));
            3
        };
        command
            .arg("-i")
            .arg(item.path(&cfg.data_dir))
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-sn",
                "-dn",
                "-map_metadata",
                "-1",
                "-vf",
                &format!("{filter}:stop={pad}"),
                "-frames:v",
                &frames.to_string(),
                "-c:v",
                "libx264",
                "-preset",
                speed,
                "-crf",
                crf,
                "-video_track_timescale",
                "90000",
            ])
            .arg(work.join(&filename));
        let log = execute(&mut command)
            .await
            .with_context(|| format!("镜头 {}", clip.index))?;
        let actual = log
            .lines()
            .filter_map(|s| s.strip_prefix("frame="))
            .next_back()
            .and_then(|n| n.trim().parse::<u64>().ok());
        ensure!(
            actual == Some(frames),
            "镜头 {} 可解码帧数不足，请更换素材或提前入点",
            clip.index
        );
        playlist.push_str(&format!(
            "file '{filename}'\nduration {:.9}\n",
            frames as f64 / FPS
        ));
    }
    let list = work.join("cut.ffconcat");
    fs::write(&list, playlist).await?;
    execute(
        Command::new(&cfg.ffmpeg_command)
            .args([
                "-nostdin", "-v", "error", "-f", "concat", "-safe", "1", "-i",
            ])
            .arg(&list)
            .args(["-map", "0:v:0", "-c", "copy", "-movflags", "+faststart"])
            .arg(output),
    )
    .await?;
    let result = analysis::probe(&cfg.ffprobe_command, output).await?;
    ensure!(
        (result.width, result.height) == (w, h)
            && (result.duration_seconds - total as f64 / FPS).abs() < 1. / FPS,
        "成片画幅或时长不符合镜头清单"
    );
    Ok(())
}
