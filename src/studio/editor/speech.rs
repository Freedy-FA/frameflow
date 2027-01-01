//! Offline-only dialogue proposal. Decode the exact retimed main mix used
//! by export, without spending time rendering video or adding music layers.
use super::{Scratch, media::Catalog, render, timeline::*};
use crate::{config::Config, montage::execute};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::fmt::Write;
use tokio::{fs, io::AsyncReadExt, process::Command};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Language {
    Zh,
    En,
    Auto,
}

pub(super) async fn recognize(
    cfg: &Config,
    t: &Timeline,
    catalog: &Catalog,
    language: Language,
) -> Result<String> {
    ensure!(
        t.clips
            .iter()
            .any(|c| c.volume > 0 && catalog[&c.audio().0].asset.has_audio),
        "主轨没有可识别的声音，请先检查片段原声或绑定混音"
    );
    ensure!(
        cfg.data_dir.join("models/whisper.bin").is_file(),
        "未安装离线语音模型。请将多语种 whisper.cpp GGML 模型放到工作台数据目录的 models/whisper.bin，或导入本机 SRT。"
    );
    let work = cfg
        .data_dir
        .join("renders")
        .join(format!("speech-{}", Uuid::new_v4()));
    fs::create_dir(&work).await?;
    let _scratch = Scratch(work.clone());
    let mut track = fs::File::create(work.join("main.pcm")).await?;
    let mut end = 0;
    for (i, c) in t.clips.iter().enumerate() {
        end += c.frames;
        render::audio(cfg, c, catalog, &work, &mut track, end)
            .await
            .with_context(|| format!("无法读取第 {} 段声音", i + 1))?;
    }
    drop(track);
    let audible = activity(fs::File::open(work.join("main.pcm")).await?, end).await?;
    ensure!(
        audible.iter().any(|&v| v),
        "主轨声音太轻或全为静音，请检查音量"
    );
    let lang = match language {
        Language::Zh => "zh",
        Language::En => "en",
        Language::Auto => "auto",
    };
    // Only fixed local paths and known language codes enter the filter.
    let filter = format!(
        "aresample=16000,aformat=channel_layouts=mono,whisper=model=../../models/whisper.bin:language={lang}:use_gpu=false:queue=20:max_len=24:destination=speech.json:format=json"
    );
    execute(Command::new(&cfg.ffmpeg_command).current_dir(&work).args([
        "-nostdin", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "main.pcm",
        "-af", &filter, "-f", "null", "-",
    ]))
    .await
    .context("离线识别失败，请检查 FFmpeg 的 whisper 滤镜和本机模型")?;
    let result = fs::read_to_string(work.join("speech.json"))
        .await
        .context("没有识别到语音")?;
    subtitles(&result, &audible, language)
}

// Each video frame spans exactly 1600 stereo pairs. Scan bounded chunks
// instead of retaining up to half an hour of raw audio in memory.
async fn activity(mut file: fs::File, frames: u32) -> Result<Vec<bool>> {
    const STRIDE: usize = 48000 / FPS as usize * 4;
    let mut chunk = vec![0; STRIDE * 60];
    let mut audible = vec![false; frames as usize];
    for window in audible.chunks_mut(60) {
        file.read_exact(&mut chunk[..STRIDE * window.len()]).await?;
        for (loud, audio) in window.iter_mut().zip(chunk.as_chunks::<STRIDE>().0) {
            *loud = audio
                .as_chunks::<2>()
                .0
                .iter()
                .any(|v| i16::from_le_bytes(*v).unsigned_abs() > 184);
        }
    }
    Ok(audible)
}

// Some encodings cause Whisper to combine several sentences in one
// segment. A punctuation mark alone is not a reliable point to cut audio.
// Only separate clauses where a nearby measured pause confirms the break.
fn phrases<'a>(text: &'a str, sound: &[bool]) -> Vec<(usize, usize, &'a str)> {
    let mut out = vec![];
    let Some(first) = sound.iter().position(|v| *v) else {
        return out;
    };
    let last = sound.iter().rposition(|v| *v).unwrap_or(first) + 1;
    let mut start = first.saturating_sub(3);
    let end = (last + 3).min(sound.len());
    let gaps: Vec<_> = sound[first..last]
        .chunk_by(|a, b| a == b)
        .scan(first, |i, run| {
            let left = *i;
            *i += run.len();
            Some((left, *i, run[0]))
        })
        .filter(|(a, b, loud)| !loud && b - a >= 21)
        .collect();
    let length = text.chars().count().max(1);
    let mut from = 0;
    for (n, (offset, ch)) in text.char_indices().enumerate() {
        if !matches!(
            ch,
            ',' | '，' | '。' | '？' | '！' | '?' | '!' | '；' | ';' | '.'
        ) {
            continue;
        }
        let next = offset + ch.len_utf8();
        if matches!(ch, ',' | '.')
            && text[..offset].ends_with(|v: char| v.is_ascii_digit())
            && text[next..].starts_with(|v: char| v.is_ascii_digit())
        {
            continue;
        }
        let clause = text[from..next].trim();
        if text[next..].trim().is_empty() || clause.chars().count() < 3 {
            continue;
        }
        let estimate = first + (last - first) * (n + 1) / length;
        let gap = gaps
            .iter()
            .filter(|&&(a, b, _)| a >= start + 6 && last >= b + 6)
            .min_by_key(|&&(a, b, _)| ((a + b) / 2).abs_diff(estimate));
        if let Some(&(a, b, _)) = gap
            && ((a + b) / 2).abs_diff(estimate) <= ((last - first) / 6).clamp(9, 36)
        {
            out.push((start, a + 3, clause.trim_end_matches([',', '，'])));
            from = next;
            start = b - 3;
        }
    }
    out.push((start, end, text[from..].trim()));
    out
}

#[derive(Deserialize)]
struct Segment {
    start: u32,
    end: u32,
    text: String,
}

// Some FFmpeg whisper builds insert the transcript verbatim between quotes.
// Recover only their fixed three-field layout, never a second object or key.
fn unescaped_whisper_segment(row: &str) -> Option<Segment> {
    let row = row
        .trim()
        .strip_prefix(r#"{"start":"#)?
        .strip_suffix("\"}")?;
    let (start, rest) = row.split_once(r#","end":"#)?;
    let (end, text) = rest.split_once(r#","text":""#)?;
    if !text.contains('"')
        || text.contains(['{', '}', '\\'])
        || text.chars().any(char::is_control)
        || text
            .split('"')
            .skip(1)
            .any(|s| s.trim_start().starts_with(':'))
    {
        return None;
    }
    Some(Segment {
        start: serde_json::from_str(start).ok()?,
        end: serde_json::from_str(end).ok()?,
        text: text.to_owned(),
    })
}

fn subtitles(result: &str, audible: &[bool], language: Language) -> Result<String> {
    let frames = audible.len() as u32;
    let to_frame = |ms: u32| (ms.min(1_800_000) * FPS + 500) / 1000;
    let mut srt = String::new();
    let (mut count, mut prev) = (0, 0);
    for row in result.lines().filter(|s| !s.trim().is_empty()) {
        let seg = serde_json::from_str(row)
            .or_else(|error| unescaped_whisper_segment(row).ok_or(error))
            .context("无法读取本机语音识别结果")?;
        let start = to_frame(seg.start).max(prev);
        let end = to_frame(seg.end).min(frames);
        let text = seg.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if start >= end || text.is_empty() {
            continue;
        }
        let text = if matches!(language, Language::Zh) {
            simplified(text)
        } else {
            text
        };
        for (a, b, part) in phrases(&text, &audible[start as usize..end as usize]) {
            if part.is_empty() {
                continue;
            }
            count += 1;
            writeln!(
                srt,
                "{count}\n{} --> {}\n{part}\n",
                srt_time(start + a as u32),
                srt_time(start + b as u32)
            )?;
        }
        prev = end;
    }
    ensure!(
        count > 0,
        "没有识别到有效语音，请检查主轨音量或改用手动字幕"
    );
    Ok(srt)
}

#[cfg(windows)]
pub(super) fn simplified(text: String) -> String {
    use windows_sys::Win32::Globalization::{LCMAP_SIMPLIFIED_CHINESE, LCMapStringEx};
    let src: Vec<u16> = text.encode_utf16().collect();
    let mut dst = vec![0u16; src.len() * 2];
    // SAFETY: locale is terminated, buffers are disjoint, and both lengths
    // are passed as UTF-16 code units. Fall back if the OS cannot convert.
    let n = unsafe {
        LCMapStringEx(
            windows_sys::core::w!("zh-CN"),
            LCMAP_SIMPLIFIED_CHINESE,
            src.as_ptr(),
            src.len() as i32,
            dst.as_mut_ptr(),
            dst.len() as i32,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if n > 0 {
        // Windows preserves 後 on some locale tables even in zh-CN.
        String::from_utf16_lossy(&dst[..n as usize]).replace('後', "后")
    } else {
        text
    }
}

#[cfg(not(windows))]
pub(super) fn simplified(text: String) -> String {
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognition_preserves_quotes_and_timing_from_whisper() {
        let input = r#"{"start":0,"end":1000,"text":"正常的\"引号\"和反斜杠\\"}
{"start":15000,"end":19000,"text":"点一下"待处理",看数字怎么变。"}
{"start":19000,"end":20000,"text":""完成""}"#;
        assert_eq!(
            subtitles(input, &[true; 600], Language::Zh).unwrap(),
            "1\n00:00:00,000 --> 00:00:01,000\n正常的\"引号\"和反斜杠\\\n\n\
             2\n00:00:15,000 --> 00:00:19,000\n点一下\"待处理\",看数字怎么变。\n\n\
             3\n00:00:19,000 --> 00:00:20,000\n\"完成\"\n\n"
        );
    }

    #[test]
    fn recognition_rejects_damaged_rows_even_after_valid_speech() {
        for row in [
            r#"{"start":"0","end":2000,"text":"say "go""}"#,
            r#"{"start":1000,"end":-1,"text":"say "go""}"#,
            r#"{"start":1000,"end":2000,"text":"say "go"" "#,
            r#"{"start":1000,"end":2000,"text":"say "go"","text":"other"}"#,
            r#"{"start":1000,"end":2000,"text":"say "go""}{"text":"other"}"#,
            r#"{"start":1000,"end":2000,"text":"say "go"", "extra": "other"}"#,
            r#"{"start":1000,"end":2000,"text":"bad\q"}"#,
        ] {
            let input = format!("{{\"start\":0,\"end\":1000,\"text\":\"first\"}}\n{row}");
            assert!(
                subtitles(&input, &[true; 60], Language::En).is_err(),
                "{row}"
            );
        }
    }

    #[test]
    fn recognition_clamps_overlapping_or_padded_segments_to_output_frames() {
        let input = r#"{"start":0,"end":1500,"text":"  one  "}
{"start":1480,"end":3300,"text":"two"}
{"start":3600,"end":3900,"text":"out of range"}"#;
        assert_eq!(
            subtitles(input, &[true; 90], Language::En).unwrap(),
            "1\n00:00:00,000 --> 00:00:01,500\none\n\n2\n00:00:01,500 --> 00:00:03,000\ntwo\n\n"
        );
        assert!(subtitles("", &[true; 90], Language::Auto).is_err());
        assert!(subtitles("invalid", &[true; 90], Language::Zh).is_err());
        assert!(subtitles(input, &[false; 90], Language::Zh).is_err());
    }

    #[test]
    fn punctuation_only_splits_at_real_pauses() {
        let mut sound = [true; 300];
        sound[65..95].fill(false);
        sound[109..126].fill(false);
        sound[179..210].fill(false);
        sound[285..].fill(false);
        let text = "清晨的海面很平静,午后风从远处吹来,傍晚灯塔亮了起来。";
        assert_eq!(
            phrases(text, &sound),
            [
                (0, 68, "清晨的海面很平静"),
                (92, 182, "午后风从远处吹来"),
                (207, 288, "傍晚灯塔亮了起来。")
            ]
        );
        assert_eq!(phrases(text, &[true; 300]), [(0, 300, text)]);
        assert_eq!(phrases("800,000", &sound), [(0, 288, "800,000")]);
    }
    #[cfg(windows)]
    #[test]
    fn local_chinese_recognition_uses_simplified_characters() {
        assert_eq!(
            simplified("午後，風從遠處吹來。".into()),
            "午后，风从远处吹来。"
        );
    }
}
