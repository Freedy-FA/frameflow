use super::{Production, Settings, ai::Ai};
use crate::{
    AppState,
    materials::Library,
    models::{Clip, Montage, VideoTask},
    montage,
    providers::ffmpeg,
};
use anyhow::{Context, Result, ensure};
use std::path::Path;
use tokio::{fs, io::AsyncWriteExt, process::Command};

pub(super) fn timeline(p: &Production, library: &Library) -> Result<Montage> {
    let mut cut = storyboard(&p.plan, &p.aspect, library)?;
    cut.reference_id = match &p.skill {
        Some(key) => format!("skill:{}@{}", key.id, key.revision),
        None if p.level == "episode" => "episode".into(),
        None => p.references.first().context("缺少参考片")?.clone(),
    };
    Ok(cut)
}

pub(super) fn storyboard(
    plan: &super::ai::Plan,
    aspect: &str,
    library: &Library,
) -> Result<Montage> {
    plan.validate()?;
    ffmpeg::dimensions(aspect)?;
    let mut clips = Vec::new();
    let mut end = 0.;
    for (i, s) in plan.scenes.iter().enumerate() {
        let item = s
            .material_id
            .and_then(|id| library.get(&id))
            .with_context(|| format!("镜头 {} 还缺素材", i + 1))?;
        ensure!(
            item.fits(s.start, s.seconds),
            "镜头 {} 素材时长不足，请更换或提前入点",
            i + 1
        );
        let start = end;
        end += s.seconds;
        clips.push(Clip {
            index: i + 1,
            start_seconds: start,
            end_seconds: end,
            material_id: item.id,
            name: item.name.clone(),
            credit: item.credit.clone(),
            source_url: item.source_url.clone(),
            in_seconds: s.start,
        });
    }
    Ok(Montage {
        reference_id: String::new(),
        aspect: aspect.to_owned(),
        clips,
    })
}

pub(super) fn timestamp(seconds: f64) -> String {
    let t = (seconds * 100.).round() as usize;
    format!(
        "{}:{:02}:{:02}.{:02}",
        t / 360000,
        t / 6000 % 60,
        t / 100 % 60,
        t % 100
    )
}

pub(super) fn subtitle_text(text: &str) -> String {
    text.replace('\\', "＼")
        .replace('{', "｛")
        .replace('}', "｝")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn captions(p: &Production, cut: &Montage) -> Result<String> {
    let (w, h) = ffmpeg::dimensions(&cut.aspect)?;
    let mut ass = ass_header(w, h);
    for (scene, clip) in p.plan.scenes.iter().zip(&cut.clips) {
        append_caption(
            &mut ass,
            &scene.line,
            clip.start_seconds,
            scene.seconds,
            w > h,
        );
    }
    Ok(ass)
}

pub(super) fn ass_header(w: u32, h: u32) -> String {
    let font = if cfg!(windows) {
        "Microsoft YaHei"
    } else {
        "Noto Sans CJK SC"
    };
    let size = if h > w { 62 } else { 52 };
    format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Main,{font},{size},&H00FFFFFF,&H00FFFFFF,&H20101010,&H88000000,-1,0,0,0,100,100,1,0,1,4,1,2,75,75,{},1\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        h * 14 / 100
    )
}

pub(super) fn append_caption(
    ass: &mut String,
    line: &str,
    start: f64,
    seconds: f64,
    landscape: bool,
) {
    let text: Vec<char> = subtitle_text(line).chars().collect();
    let per_page = if landscape { 40 } else { 26 };
    let pages = text.len().div_ceil(per_page);
    for (i, chunk) in text.chunks(per_page).enumerate() {
        let at = |n: usize| timestamp(start + seconds * n as f64 / pages as f64);
        ass.push_str(&format!(
            "Dialogue: 0,{},{},Main,,0,0,0,,{}\n",
            at(i),
            at(i + 1),
            chunk.iter().collect::<String>()
        ));
    }
}

async fn speech(
    state: &AppState,
    ai: Ai,
    p: &Production,
    cut: &Montage,
    work: &Path,
) -> Result<()> {
    let mut track = fs::File::create(work.join("voice.pcm")).await?;
    let mut previous = 0;
    for (i, (s, c)) in p.plan.scenes.iter().zip(&cut.clips).enumerate() {
        let end = (c.end_seconds * 30.).round() as usize * 1600;
        let samples = end - previous;
        previous = end;
        if s.line.trim().is_empty() {
            track.write_all(&vec![0; 2 * samples]).await?;
            continue;
        }
        let audio = ai
            .speak(&s.line)
            .await
            .with_context(|| format!("第 {} 镜配音失败", i + 1))?;
        let path = work.join("voice.mp3");
        fs::write(&path, audio).await?;
        let output = Command::new(&state.config.ffmpeg_command)
            .kill_on_drop(true)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-i",
            ])
            .arg(&path)
            .args([
                "-vn", "-t", "60", "-ar", "48000", "-ac", "1", "-f", "s16le", "pipe:1",
            ])
            .output()
            .await?;
        ensure!(
            output.status.success() && !output.stdout.is_empty(),
            "第 {} 镜配音无法解码",
            i + 1
        );
        let mut pcm = output.stdout;
        let speed = pcm.len() as f64 / (2 * samples) as f64;
        if speed > 1. {
            ensure!(
                speed <= 1.65,
                "镜头 {} 配音太长，请精简台词或将时长增加到 {:.1} 秒",
                i + 1,
                speed * s.seconds
            );
            fs::write(work.join("part.raw"), &pcm).await?;
            let output = Command::new(&state.config.ffmpeg_command)
                .kill_on_drop(true)
                .args([
                    "-nostdin", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "1", "-i",
                ])
                .arg(work.join("part.raw"))
                .args([
                    "-af",
                    &format!("atempo={:.6}", speed * 1.025),
                    "-f",
                    "s16le",
                    "pipe:1",
                ])
                .output()
                .await?;
            ensure!(
                output.status.success() && !output.stdout.is_empty(),
                "配音时长调整失败"
            );
            pcm = output.stdout;
        }
        pcm.resize(2 * samples, 0);
        track.write_all(&pcm).await?;
    }
    track.flush().await?;
    Ok(())
}

pub(super) async fn render(
    state: &AppState,
    task: &VideoTask,
    library: Library,
    cfg: &Settings,
    work: &Path,
    out: &Path,
) -> Result<()> {
    let p = task.production.as_ref().context("分镜丢失")?;
    let cut = task.montage.as_ref().context("素材清单丢失")?;
    let silent = work.join("cut.mp4");
    let captions_on = p.subtitles && p.plan.scenes.iter().any(|s| !s.line.trim().is_empty());
    let voice_on = p.voice && p.plan.scenes.iter().any(|s| !s.line.trim().is_empty());
    let mut filters = Vec::new();
    if let Some(filter) = p.report.rules.as_ref().and_then(|r| r.look.filter()) {
        filters.push(filter);
    }
    fs::create_dir(work).await?;
    if voice_on {
        speech(state, Ai::new(cfg.clone())?, p, cut, work).await?;
    }
    montage::encode(
        &state.config,
        cut,
        &library,
        &work.join("shots"),
        &silent,
        montage::Quality::Full,
    )
    .await?;
    if filters.is_empty() && !captions_on && !voice_on && p.music.is_none() {
        fs::rename(silent, out).await?;
        return Ok(());
    }
    let mut cmd = Command::new(&state.config.ffmpeg_command);
    cmd.kill_on_drop(true)
        .current_dir(work)
        .args(["-nostdin", "-v", "error", "-i", "cut.mp4"]);
    if voice_on {
        cmd.args(["-f", "s16le", "-ar", "48000", "-ac", "1", "-i", "voice.pcm"]);
    }
    if let Some(id) = p.music {
        let music = state
            .config
            .data_dir
            .join("music")
            .join(format!("{id}.m4a"));
        cmd.args(["-stream_loop", "-1", "-i"]).arg(
            fs::canonicalize(music)
                .await
                .context("背景音乐丢失，请重新上传")?,
        );
    }
    if voice_on && p.music.is_some() {
        cmd.args(["-filter_complex","[2:a]volume=0.13[bg];[1:a][bg]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.96[mix]","-map","[mix]"]);
    } else if voice_on || p.music.is_some() {
        cmd.args(["-map", "1:a:0"]);
    }
    cmd.args(["-map", "0:v:0"]);
    if captions_on {
        fs::write(work.join("captions.ass"), captions(p, cut)?).await?;
        filters.push("ass=filename=captions.ass");
    }
    if !filters.is_empty() {
        cmd.args([
            "-vf",
            &filters.join(","),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "19",
        ]);
    } else {
        cmd.args(["-c:v", "copy"]);
    }
    let end = cut.clips.last().unwrap().end_seconds;
    let output = cmd
        .args([
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-t",
            &format!("{:.6}", (end * 30.).round() / 30.),
            "-movflags",
            "+faststart",
            "final.mp4",
        ])
        .output()
        .await?;
    ensure!(
        output.status.success(),
        "合成失败，请检查 FFmpeg 的调色滤镜、字幕 libass 和音频 AAC 支持"
    );
    let tmp = work.join("final.mp4");
    let info = crate::analysis::probe(&state.config.ffprobe_command, &tmp).await?;
    ensure!(
        (info.duration_seconds - end).abs() < 0.12
            && (!(voice_on || p.music.is_some()) || info.has_audio),
        "成片时长或音轨校验未通过"
    );
    fs::rename(tmp, out).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escapes_ass_overrides_and_rounds_time() {
        assert_eq!(timestamp(59.999), "0:01:00.00");
        assert_eq!(subtitle_text("{\\an9}天\n空"), "｛＼an9｝天 空");
    }
}
