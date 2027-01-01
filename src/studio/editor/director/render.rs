use super::{Board, Take, assemble, sound};
use crate::{
    AppState,
    materials::{Material, Pending},
    studio::distribution::DrawingStage,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{SHA256, digest};
use serde_json::json;
use std::{path::Path, process::Stdio};
use tokio::{fs, io::AsyncWriteExt, process::Command};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Studio {
    stage: Option<DrawingStage>,
}
pub(super) enum Output {
    Sample(String, u32),
    Takes(Vec<Take>),
}

fn key(b: &Board, i: usize, take: &Take) -> Result<String> {
    let mut x = b.shots[i].clone();
    x.take = None;
    let data = serde_json::to_vec(&(
        // Do not silently reuse a take made by a different drawing or sound engine.
        digest(&SHA256, include_bytes!("../../../../web/director/paint.js")).as_ref(),
        digest(&SHA256, include_bytes!("sound.rs")).as_ref(),
        &b.style,
        &b.actor,
        &b.character,
        &b.language,
        &b.aspect,
        &b.voice,
        b.effects,
        i,
        x,
        take.frames,
        take.spoken,
    ))?;
    Ok(digest(&SHA256, &data)
        .as_ref()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect())
}

fn size(board: &Board, preview: bool) -> (u32, u32) {
    let n = if preview { 60 } else { 120 };
    if board.aspect == "vertical" {
        (9 * n, 16 * n)
    } else {
        (16 * n, 9 * n)
    }
}

pub(super) async fn reusable(s: &AppState, b: &Board, i: usize) -> Result<bool> {
    let Some(t) = &b.shots[i].take else {
        return Ok(false);
    };
    if t.key != key(b, i, t)? || !(30..=900).contains(&t.frames) {
        return Ok(false);
    }
    let Ok(m) = Material::load(&s.config.data_dir, t.id).await else {
        return Ok(false);
    };
    Ok(
        m.credit == format!("Frameflow Director · {} · {}", b.style, t.key)
            && (m.width, m.height) == size(b, false)
            && m.fits(0., t.frames as f64 / 30.)
            && m.path(&s.config.data_dir).is_file(),
    )
}

impl Studio {
    /// Stitch the actual encoded opening, including the final partial shot.
    /// Trim codec padding per input before joining the audio on integer frames.
    pub async fn sample(
        &mut self,
        s: &AppState,
        b: &Board,
        indices: &[usize],
        consent: bool,
    ) -> Result<Output> {
        let work = tempfile::tempdir()?;
        let mut cmd = Command::new(&s.config.ffmpeg_command);
        cmd.current_dir(work.path())
            .args(["-v", "error", "-nostdin"]);
        let mut total = 0;
        let mut parts = Vec::new();
        let mut concat = String::new();
        for (k, &i) in indices.iter().enumerate() {
            if total >= 600 {
                break;
            }
            let Output::Sample(data, frames) = self.create(s, b, &[i], true, consent).await? else {
                unreachable!()
            };
            let name = format!("scene-{k}.mp4");
            fs::write(work.path().join(&name), STANDARD.decode(data)?).await?;
            cmd.args(["-threads", "2", "-i", &name]);
            let n = frames.min(600 - total);
            total += n;
            parts.push(format!("[{k}:v]trim=end_frame={n},setpts=PTS-STARTPTS[v{k}];[{k}:a]atrim=end_sample={},asetpts=PTS-STARTPTS[a{k}]",n*1600));
            concat.push_str(&format!("[v{k}][a{k}]"));
        }
        let inputs = parts.len();
        parts.push(format!("{concat}concat=n={inputs}:v=1:a=1[v][speech]"));
        let audio = if let Some(id) = b.music {
            cmd.args(["-stream_loop", "-1", "-i"]).arg(
                s.config
                    .data_dir
                    .join("music")
                    .join(format!("{id}.m4a"))
                    .canonicalize()?,
            );
            parts.push(format!("[{inputs}:a]volume=0.16[bed];[speech][bed]amix=inputs=2:duration=first:normalize=0[mixed]"));
            "[mixed]"
        } else {
            "[speech]"
        };
        let output = cmd
            .arg("-filter_complex")
            .arg(parts.join(";"))
            .args([
                "-map",
                "[v]",
                "-map",
                audio,
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-threads",
                "4",
                "-crf",
                "20",
                "-r",
                "30",
                "-c:a",
                "aac",
                "-ar",
                "48000",
                "-movflags",
                "+faststart",
                "opening.mp4",
            ])
            .kill_on_drop(true)
            .output()
            .await?;
        ensure!(
            output.status.success(),
            "片头样片拼接失败，请检查配乐和单镜"
        );
        let path = work.path().join("opening.mp4");
        check(s, &path, total, size(b, true)).await?;
        ensure!(
            fs::metadata(&path).await?.len() <= 24 * 1024 * 1024,
            "片头样片过大"
        );
        Ok(Output::Sample(
            STANDARD.encode(fs::read(path).await?),
            total,
        ))
    }
    pub async fn close(&mut self) {
        if let Some(stage) = &mut self.stage {
            stage.close().await
        }
    }
    pub async fn create(
        &mut self,
        s: &AppState,
        b: &Board,
        indices: &[usize],
        preview: bool,
        consent: bool,
    ) -> Result<Output> {
        let mut takes = Vec::new();
        for &i in indices {
            if !preview
                && let Some(t) = &b.shots[i].take
                && reusable(s, b, i).await?
            {
                takes.push(t.clone());
                continue;
            }
            let work = tempfile::tempdir()?;
            let x = &b.shots[i];
            let track = sound::mix(s, b, x, work.path(), consent)
                .await
                .with_context(|| format!("第 {} 镜配音失败", i + 1))?;
            let mut t = Take {
                id: Uuid::nil(),
                key: String::new(),
                frames: track.frames,
                spoken: track.spoken,
            };
            t.key = key(b, i, &t)?;
            let video = work.path().join("scene.mp4");
            let (w, h) = size(b, preview);
            let mut filters = vec![
                format!("scale={w}:{h}:force_original_aspect_ratio=increase"),
                format!("crop={w}:{h}"),
                "setsar=1".into(),
                "fps=30".into(),
            ];
            if preview {
                let mut one = b.clone();
                one.shots = vec![x.clone()];
                one.music = None;
                if let Some(text) =
                    super::super::render::subtitles(&assemble(&one, std::slice::from_ref(&t))?)?
                {
                    fs::write(work.path().join("captions.ass"), text).await?;
                    filters.push("ass=filename=captions.ass".into());
                }
            }
            let mut cmd = Command::new(&s.config.ffmpeg_command);
            cmd.current_dir(work.path())
                .args(["-v", "error", "-nostdin", "-threads", "3"]);
            if let Some(id) = x.material_id {
                let m = Material::load(&s.config.data_dir, id).await?;
                cmd.args(m.input_options())
                    .arg("-ss")
                    .arg(format!("{:.7}", x.start as f64 / 30.))
                    .arg("-i")
                    .arg(m.path(&s.config.data_dir).canonicalize()?);
                filters.push("tpad=stop_mode=clone:stop_duration=0.1".into());
            } else {
                if self.stage.is_none() {
                    self.stage = Some(DrawingStage::open().await?)
                }
                cmd.args([
                    "-f",
                    "image2pipe",
                    "-framerate",
                    "30",
                    "-c:v",
                    "mjpeg",
                    "-i",
                    "pipe:0",
                ])
                .stdin(Stdio::piped());
            }
            cmd.args([
                "-f", "s16le", "-ar", "48000", "-ac", "1", "-i", "mix.pcm", "-map", "0:v:0",
                "-map", "1:a:0", "-vf",
            ])
            .arg(filters.join(","))
            .arg("-t")
            .arg(format!("{:.7}", t.frames as f64 / 30.))
            .args([
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-pix_fmt",
                "yuv420p",
                "-crf",
                if preview { "22" } else { "16" },
                "-c:a",
                "aac",
                "-b:a",
                "144k",
                "-movflags",
                "+faststart",
                "scene.mp4",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
            let mut child = cmd.spawn().context("启动 FFmpeg 失败")?;
            if let Some(mut pipe) = child.stdin.take() {
                let stage = self.stage.as_mut().context("画布不可用")?;
                let mut begin = 0;
                while begin < t.frames {
                    let count = (t.frames - begin).min(6);
                    let mut args = json!({"from":begin,"count":count});
                    if begin == 0 {
                        args["setup"] = json!({"w":w,"h":h,"style":b.style,"actor":b.actor,"character":b.character,"language":b.language,
                            "index":i,"shot":x,"frames":t.frames,"mouth":track.mouth});
                    }
                    let pictures = stage
                        .frames(args)
                        .await
                        .with_context(|| format!("第 {} 镜第 {} 帧", i + 1, begin))?;
                    ensure!(pictures.len() == count as usize, "动画画布漏帧");
                    for jpg in pictures {
                        let bytes = STANDARD.decode(jpg)?;
                        ensure!(bytes.starts_with(&[0xff, 0xd8]), "动画帧为空");
                        pipe.write_all(&bytes).await.context("画面编码中断")?;
                    }
                    begin += count;
                }
            }
            let result = child.wait_with_output().await?;
            ensure!(
                result.status.success(),
                "第 {} 镜编码失败：{}",
                i + 1,
                String::from_utf8_lossy(&result.stderr)
                    .chars()
                    .take(260)
                    .collect::<String>()
            );
            check(s, &video, t.frames, (w, h)).await?;
            if preview {
                ensure!(
                    fs::metadata(&video).await?.len() <= 24 * 1024 * 1024,
                    "样片过大，请先缩短本镜"
                );
                return Ok(Output::Sample(
                    STANDARD.encode(fs::read(&video).await?),
                    t.frames,
                ));
            }
            let name = format!(
                "火柴人导演 · {} · {:03} {}.mp4",
                b.style,
                i + 1,
                super::vocabulary()["action"][&x.action].as_str().unwrap()
            );
            let pending = Pending::create(&s.config.data_dir, &name).await?;
            fs::copy(&video, pending.path()).await?;
            let m = pending
                .finish(
                    &s.config,
                    name,
                    format!("Frameflow Director · {} · {}", b.style, t.key),
                    None,
                )
                .await?;
            t.id = m.id;
            takes.push(t);
        }
        Ok(Output::Takes(takes))
    }
}

async fn check(s: &AppState, path: &Path, frames: u32, dimensions: (u32, u32)) -> Result<()> {
    let output = Command::new(&s.config.ffprobe_command)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,nb_frames,sample_rate,r_frame_rate",
            "-of",
            "json",
        ])
        .arg(path)
        .kill_on_drop(true)
        .output()
        .await?;
    ensure!(output.status.success(), "无法探测镜头成片");
    let info: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let v = &info["streams"][0];
    let a = &info["streams"][1];
    ensure!(
        v["codec_name"] == "h264"
            && v["r_frame_rate"] == "30/1"
            && v["nb_frames"].as_str().and_then(|n| n.parse().ok()) == Some(frames)
            && v["width"] == dimensions.0
            && v["height"] == dimensions.1
            && a["codec_name"] == "aac"
            && a["sample_rate"] == "48000",
        "编码结果未通过 {}×{}、{frames} 帧或音轨检查",
        dimensions.0,
        dimensions.1
    );
    Ok(())
}
