//! Find distinct musical attacks on an enabled backing layer. Do not infer
//! a fixed tempo or make up a beat grid on sustained or silent input.
use super::{AppState, assistant::Proposal, media::Catalog, timeline::*};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use tokio::process::Command;

#[derive(Deserialize, Clone, Copy)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Options {
    index: Option<usize>,
    gap: u32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            index: None,
            gap: 18,
        }
    }
}

fn attacks(bytes: &[u8], gap: u32) -> Vec<u32> {
    // 10 ms blocks at 8 kHz. Measure the change against the preceding
    // 50 ms, not just the level. Require the rise to last for two blocks.
    let levels = bytes
        .as_chunks::<160>()
        .0
        .iter()
        .map(|block| {
            let energy = block
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| {
                    let value = f64::from(i16::from_le_bytes(*p)) / 32768.;
                    value * value
                })
                .sum::<f64>();
            (energy / 80.).sqrt()
        })
        .collect::<Vec<_>>();
    let mut peaks = Vec::new();
    for (i, window) in levels.windows(7).enumerate() {
        let before = window[..5].iter().sum::<f64>() / 5.;
        let rise = window[5].min(window[6]) - before * 1.55;
        if rise > 0.006 {
            peaks.push((((i + 5) as u32 * FPS + 50) / 100, rise));
        }
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let floor = peaks.first().map_or(0., |v| v.1 * 0.12);
    let mut kept = std::collections::BTreeSet::<u32>::new();
    for (frame, strength) in peaks {
        if strength < floor {
            break;
        }
        let first = frame.saturating_sub(gap - 1);
        if kept.range(first..frame + gap).next().is_none() {
            kept.insert(frame);
        }
    }
    kept.into_iter().collect()
}

pub(super) async fn propose(
    s: &AppState,
    t: &Timeline,
    catalog: &Catalog,
    cfg: Options,
) -> Result<Proposal> {
    ensure!((8..=150).contains(&cfg.gap), "重音最小间隔须为 8–150 帧");
    let layer = t
        .layers
        .iter()
        .enumerate()
        .find(|(i, l)| {
            cfg.index.is_none_or(|k| k == i + 1)
                && !l.hidden
                && l.start < t.total()
                && matches!(
                    l.content,
                    Content::Sound {
                        voice: false,
                        volume: 1..,
                        ..
                    }
                )
        })
        .context("请先添加一段启用的配乐，旁白或静音轨道不参与检测")?
        .1;
    let Content::Sound {
        media,
        in_frame,
        repeat,
        ..
    } = layer.content
    else {
        unreachable!()
    };
    let src = &catalog[&media];
    let len = layer.frames.min(t.total() - layer.start);
    ensure!(len <= FPS * 600, "单次最多分析 10 分钟，请先分割配乐");
    let mut cmd = Command::new(&s.config.ffmpeg_command);
    cmd.kill_on_drop(true)
        .args(["-nostdin", "-v", "error"])
        .args(src.options);
    if repeat {
        cmd.args(["-stream_loop", "-1"]);
    } else if in_frame > 0 {
        cmd.args(["-ss", &seconds(in_frame).to_string()]);
    }
    // Mirror the loop and source offset used by render::encode. Analyze
    // the original stem before ducking so speech does not create false hits.
    let offset = if repeat { in_frame } else { 0 };
    let filter = format!(
        "aresample=48000,atrim=start_sample={}:end_sample={},asetpts=PTS-STARTPTS",
        offset * 1600,
        (offset + len) * 1600
    );
    let out = cmd
        .arg("-i")
        .arg(&src.path)
        .args([
            "-vn", "-map", "0:a:0", "-af", &filter, "-ar", "8000", "-ac", "1", "-f", "s16le",
            "pipe:1",
        ])
        .output()
        .await?;
    ensure!(
        out.status.success() && !out.stdout.is_empty(),
        "配乐解码失败"
    );
    let mut ops = Vec::new();
    let mut base = 0;
    let mut clip = 0;
    let mut occupied = 0;
    for at in attacks(&out.stdout, cfg.gap)
        .into_iter()
        .filter(|&p| p < len)
    {
        let frame = layer.start + at;
        while base + t.clips[clip].frames <= frame {
            base += t.clips[clip].frames;
            clip += 1;
        }
        let local = frame - base;
        if t.clips[clip].markers.iter().any(|m| m.at == local) {
            occupied += 1;
            continue;
        }
        ops.push(Op::Mark {
            clip: clip + 1,
            at: local,
            text: format!("重音 {:02}", ops.len() + 1),
        });
    }
    ensure!(
        !ops.is_empty(),
        "没有新的明显重音，请换一段节奏清晰的配乐或检查已有标记"
    );
    ensure!(
        ops.len() <= 120
            && ops.len() + t.clips.iter().map(|c| c.markers.len()).sum::<usize>() <= 500,
        "重音过多，请增大间隔或缩短配乐片段"
    );
    let mut summary = format!(
        "找到 {} 处配乐重音，最小间隔 {} 帧。勾选后可按标记配画面。",
        ops.len(),
        cfg.gap
    );
    if occupied > 0 {
        summary.push_str(&format!("保留 {occupied} 个已有标记。"));
    }
    Ok(Proposal { summary, ops })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sustained_sound_has_no_grid_and_close_attacks_favor_the_louder_one() {
        let pcm = |signal: fn(usize) -> i16| {
            (0..300)
                .flat_map(|n| signal(n).to_le_bytes().repeat(80))
                .collect::<Vec<_>>()
        };
        assert!(attacks(&pcm(|_| 4500), 9).is_empty());
        assert!(attacks(&pcm(|_| 0), 9).is_empty());
        let hits = pcm(|n| match n {
            50..=54 | 150..=155 | 225..=232 => 9000,
            66..=70 => 3000,
            200 => 16000,
            _ => 0,
        });
        assert_eq!(attacks(&hits, 10), [15, 45, 68]);
    }
}
