//! Scene-local mono Foley and speech. One 30 fps frame is exactly 1600 samples.
//! The envelope used by the acting rig is measured before the effects are mixed.
use super::{Board, Shot};
use crate::{
    AppState,
    studio::{Ai, config},
};
#[cfg(not(windows))]
use anyhow::Context;
use anyhow::{Result, ensure};
use std::{
    f32::consts::TAU,
    path::{Path, PathBuf},
};
use tokio::{fs, process::Command};
const RATE: usize = 48000;
const STEP: usize = 1600;

#[cfg(windows)]
async fn local(work: &Path, line: &str, lang: &str) -> Result<PathBuf> {
    // Text goes through a file as plain UTF-8, never PowerShell or SSML.
    fs::write(work.join("line.txt"), line).await?;
    let script = r#"$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$voice=New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
  $selected=$voice.GetInstalledVoices() | Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.TwoLetterISOLanguageName -eq $env:FRAMEFLOW_DIRECTOR_LANG} | Select-Object -First 1
  if (!$selected) {throw 'No installed voice'}
  $voice.SelectVoice($selected.VoiceInfo.Name)
  $voice.Rate=1
  $voice.SetOutputToWaveFile([IO.Path]::Combine((Get-Location).Path,'speech.wav'))
  $voice.Speak([IO.File]::ReadAllText([IO.Path]::Combine((Get-Location).Path,'line.txt'),[Text.Encoding]::UTF8))
} finally { $voice.Dispose() }"#;
    let result = Command::new("powershell.exe")
        .current_dir(work)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("FRAMEFLOW_DIRECTOR_LANG", lang)
        .kill_on_drop(true)
        .output()
        .await?;
    ensure!(
        result.status.success(),
        "本机缺少对应语言的 Windows 桌面语音，请安装语音包、导入录音或关闭旁白"
    );
    Ok(work.join("speech.wav"))
}
#[cfg(not(windows))]
async fn local(work: &Path, line: &str, lang: &str) -> Result<PathBuf> {
    use tokio::io::AsyncWriteExt;
    #[cfg(target_os = "macos")]
    let (bin, options, file) = (
        "say",
        vec![
            "-v",
            if lang == "zh" { "Tingting" } else { "Samantha" },
            "-o",
            "speech.aiff",
        ],
        "speech.aiff",
    );
    #[cfg(not(target_os = "macos"))]
    let (bin, options, file) = (
        "espeak-ng",
        vec![
            "-v",
            if lang == "zh" { "cmn" } else { "en" },
            "-w",
            "speech.wav",
            "--stdin",
        ],
        "speech.wav",
    );
    let mut child = Command::new(bin)
        .current_dir(work)
        .args(options)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .context("本机语音不可用，请安装相应系统语音、导入录音或关闭旁白")?;
    child
        .stdin
        .take()
        .context("语音输入失败")?
        .write_all(line.as_bytes())
        .await?;
    ensure!(child.wait().await?.success(), "无法使用本机语音");
    Ok(work.join(file))
}

async fn speech(s: &AppState, b: &Board, x: &Shot, work: &Path, consent: bool) -> Result<Vec<f32>> {
    let source = if let Some(id) = x.narration {
        s.config.data_dir.join("music").join(format!("{id}.m4a"))
    } else if b.voice == "off" || x.line.trim().is_empty() {
        return Ok(vec![]);
    } else if b.voice == "model" {
        ensure!(consent, "请核对本镜配音授权");
        let path = work.join("speech.mp3");
        fs::write(&path, Ai::new(config(s).await?)?.speak(&x.line).await?).await?;
        path
    } else {
        local(work, &x.line, &b.language).await?
    };
    let out = Command::new(&s.config.ffmpeg_command)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(source)
        .args([
            "-t", "31", "-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "pipe:1",
        ])
        .kill_on_drop(true)
        .output()
        .await?;
    ensure!(
        out.status.success() && !out.stdout.is_empty(),
        "无法读取旁白，请检查录音、配音配置与 FFmpeg"
    );
    let mut samples: Vec<_> = out
        .stdout
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
        .collect();
    let peak = samples.iter().map(|a| a.abs()).fold(0., f32::max);
    ensure!(peak > 0.001, "旁白没有可听的声音，请核对录音");
    let start = samples
        .iter()
        .position(|a| a.abs() > peak * 0.012)
        .unwrap_or(0)
        .saturating_sub(1200);
    let end = (samples
        .iter()
        .rposition(|a| a.abs() > peak * 0.012)
        .unwrap_or(0)
        + 2400)
        .min(samples.len());
    samples.truncate(end);
    samples.drain(..start);
    for a in &mut samples {
        *a *= 0.76 / peak;
    }
    Ok(samples)
}

fn foley(samples: &mut [f32], at: usize, kind: &str, gain: f32, seed: u32) {
    if at >= samples.len() || kind == "none" {
        return;
    }
    let mut state = seed.wrapping_add(0x42a6e991);
    let mut low = 0.;
    for (i, sample) in samples[at..].iter_mut().enumerate() {
        let t = i as f32 / RATE as f32;
        if t > 1.2 && !matches!(kind, "wind" | "rain" | "fire") {
            break;
        }
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = (state as i32) as f32 / 2147483648.;
        low += (noise - low) * 0.075;
        let sin = |freq: f32| (TAU * freq * t).sin();
        let decay = |v: f32| (-t * v).exp();
        let v = match kind {
            "step" => (sin(116.) * 0.35 + low * 3.) * decay(27.),
            "hit" => (sin(130. - 45. * t) + low * 2.) * decay(15.),
            "pop" => (sin(360. + 2100. * t) + noise * 0.05) * decay(24.),
            "click" => (noise + sin(1450.)) * decay(120.),
            "bell" => (sin(988.) + 0.35 * sin(2080.)) * decay(6.),
            "coin" => (sin(1672.) + sin(2093.) * 0.5 + noise * decay(65.)) * decay(12.),
            "drop" => sin(460. + 2400. * t) * decay(13.),
            "swish" => low * 3. * (-((t - 0.13) * 14.).powi(2)).exp(),
            "pen" => noise * (0.12 + 0.18 * sin(11.).abs()) * (1. - t * 2.).max(0.),
            "paper" => (noise - low) * sin(9.).abs() * decay(8.),
            "wind" => low * (0.6 + 0.33 * sin(0.64)),
            "rain" => low + 0.21 * noise,
            "fire" => 0.44 * low + if noise > 0.995 { noise } else { 0. },
            _ => 0.,
        };
        *sample += v * gain * (t * 800.).min(1.);
    }
}

pub(super) struct Track {
    pub frames: u32,
    pub mouth: Vec<u8>,
    pub spoken: Option<(u32, u32)>,
}
pub(super) async fn mix(
    s: &AppState,
    b: &Board,
    x: &Shot,
    work: &Path,
    consent: bool,
) -> Result<Track> {
    let speech = speech(s, b, x, work, consent).await?;
    let voiced = speech.len().div_ceil(STEP) as u32;
    let frames = if voiced == 0 {
        x.frames
    } else if x.material_id.is_some() {
        ensure!(
            voiced <= x.frames,
            "旁白长于模型镜头，至少需 {} 帧，请加长镜头或缩短台词",
            voiced
        );
        x.frames
    } else {
        x.frames.max(voiced + 8)
    };
    ensure!(
        frames <= if b.style == "B4" { 90 } else { 900 },
        "旁白超出本画风的镜长上限，请在停顿处拆分台词"
    );
    let lead = (frames - voiced).min(6) / 2;
    let mut pcm = vec![0.; frames as usize * STEP];
    let start = lead as usize * STEP;
    pcm[start..start + speech.len()].copy_from_slice(&speech);
    let mouth = pcm
        .chunks_exact(STEP)
        .map(|f| {
            let avg = f.iter().map(|x| x.abs()).sum::<f32>() / STEP as f32;
            if avg > 0.065 {
                2
            } else if avg > 0.012 {
                1
            } else {
                0
            }
        })
        .collect::<Vec<_>>();
    if b.effects {
        let at = (frames * x.beat / 100) as usize * STEP;
        let seed = frames ^ x.beat;
        let ambience = match x.scene.as_str() {
            "rain" => "rain",
            "sea" | "forest" | "desert" => "wind",
            _ if b.style == "B14" => "fire",
            _ if b.style == "B12" => "wind",
            _ => "none",
        };
        foley(&mut pcm, 0, ambience, 0.065, seed);
        match x.effect.as_str() {
            "step" | "pen" => {
                let gap = if x.effect == "pen" {
                    14
                } else if x.action == "run" {
                    8
                } else {
                    13
                };
                for frame in (3..frames - 4).step_by(gap) {
                    foley(
                        &mut pcm,
                        frame as usize * STEP,
                        &x.effect,
                        0.145,
                        seed + frame,
                    )
                }
            }
            "swish" => foley(&mut pcm, at.saturating_sub(6240), "swish", 0.16, seed),
            "rain" | "wind" | "fire" => {
                if x.effect != ambience {
                    foley(&mut pcm, 0, &x.effect, 0.11, seed)
                }
            }
            k => foley(&mut pcm, at, k, 0.17, seed),
        }
    }
    let len = pcm.len();
    let data: Vec<u8> = pcm
        .iter()
        .enumerate()
        .flat_map(|(i, v)| {
            let fade = (i.min(len - 1 - i) as f32 / 600.).min(1.);
            ((v.clamp(-0.96, 0.96) * fade * 32767.) as i16).to_le_bytes()
        })
        .collect();
    fs::write(work.join("mix.pcm"), data).await?;
    Ok(Track {
        frames,
        mouth,
        spoken: (voiced > 0).then_some((lead, lead + voiced)),
    })
}
