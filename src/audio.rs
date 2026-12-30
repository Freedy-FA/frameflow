//! A small, bounded description of the mixed soundtrack. No stems or audio are kept.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::process::Command;

const SAMPLE_RATE: usize = 8000;
const WINDOW: usize = SAMPLE_RATE / 100; // 10 ms
const BARS: usize = 72;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub seconds: f64,
    pub rms_dbfs: f64,
    pub peak_dbfs: f64,
    pub quiet_percent: u8,
    pub pulse_bpm: Option<u16>,
    pub envelope: Vec<u8>,
}

pub async fn analyze(command: &str, path: &Path) -> Result<Profile> {
    let result = Command::new(command)
        .kill_on_drop(true)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(path)
        .args([
            "-map", "0:a:0", "-t", "180", "-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1",
        ])
        .output()
        .await?;
    ensure!(
        result.status.success() && result.stdout.len() >= 2,
        "音轨解码失败"
    );
    Ok(measure(&result.stdout))
}

fn db(amp: f64) -> f64 {
    (200. * amp.max(0.00001).log10()).round() / 10.
}

fn measure(pcm: &[u8]) -> Profile {
    let mut power = 0.;
    let mut peak = 0_f64;
    let mut levels = Vec::new();
    for block in pcm.chunks(2 * WINDOW) {
        let mut sum = 0.;
        for pair in block.as_chunks::<2>().0 {
            let amp = i16::from_le_bytes([pair[0], pair[1]]) as f64 / 32768.;
            peak = peak.max(amp.abs());
            sum += amp * amp;
        }
        power += sum;
        levels.push((sum / (block.len() / 2) as f64).sqrt());
    }
    let n = (pcm.len() / 2) as f64;
    let quiet = levels.iter().filter(|&&v| v < 0.00316228).count(); // -50 dBFS
    let envelope = levels
        .chunks(levels.len().div_ceil(BARS))
        .map(|block| {
            let rms = (block.iter().map(|x| x * x).sum::<f64>() / block.len() as f64).sqrt();
            ((db(rms) + 60.).max(0.) * 100. / 60.).round() as u8
        })
        .collect();
    Profile {
        seconds: (100. * n / SAMPLE_RATE as f64).round() / 100.,
        rms_dbfs: db((power / n).sqrt()),
        peak_dbfs: db(peak),
        quiet_percent: (100. * quiet as f64 / levels.len() as f64).round() as u8,
        pulse_bpm: pulse(&levels),
        envelope,
    }
}

// Look for repeating amplitude attacks, not notes. Require several independent
// repetitions at a stable lag. Speech or percussion can also cause a pulse.
fn pulse(levels: &[f64]) -> Option<u16> {
    if levels.len() < 600 {
        return None;
    }
    let mut attacks = vec![0.; levels.len()];
    for (i, window) in levels.windows(6).enumerate() {
        let before = window[..4].iter().sum::<f64>() / 4.;
        let rise = (window[5] - 1.35 * before - 0.002).max(0.).sqrt();
        for (slot, weight) in attacks[i + 2..=i + 5].iter_mut().zip([0.3, 0.8, 1., 0.6]) {
            *slot = f64::max(*slot, rise * weight);
        }
    }
    let energy: f64 = attacks.iter().map(|v| v * v).sum();
    if energy < 0.15 {
        return None;
    }
    let score = |lag: usize| {
        attacks[lag..]
            .iter()
            .zip(&attacks)
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / energy
    };
    let mut best = 0.36;
    let mut bpm = None;
    for lag in 34..=86 {
        let next = score(2 * lag - 1)
            .max(score(2 * lag))
            .max(score(2 * lag + 1));
        let strength = 0.7 * score(lag) + 0.3 * next;
        if next >= 0.22 && strength > best {
            best = strength;
            bpm = Some((6000. / lag as f64).round() as u16);
        }
    }
    bpm
}

#[cfg(test)]
mod tests {
    use super::*;
    fn measure_signal(f: impl Fn(usize) -> i16) -> Profile {
        let bytes: Vec<_> = (0..SAMPLE_RATE * 10)
            .flat_map(|i| f(i).to_le_bytes())
            .collect();
        measure(&bytes)
    }

    #[test]
    fn silence_and_a_steady_tone_have_no_beat() {
        let silence = measure_signal(|_| 0);
        assert_eq!(silence.quiet_percent, 100);
        assert_eq!(silence.peak_dbfs, -100.);
        assert!(silence.envelope.iter().all(|&b| b == 0));
        assert_eq!(silence.pulse_bpm, None);
        let tone = measure_signal(|i| (16384. * (i as f64 * 0.3456).sin()) as i16);
        assert!((tone.rms_dbfs + 9.).abs() < 0.1);
        assert_eq!(tone.pulse_bpm, None);
    }

    #[test]
    fn measures_a_regular_pulse_and_bounds_the_envelope() {
        let p = measure_signal(|i| if i % 4000 < 240 { -16384 } else { 0 });
        assert_eq!(p.seconds, 10.);
        assert_eq!(p.pulse_bpm, Some(120));
        assert_eq!(p.quiet_percent, 94);
        assert_eq!(p.peak_dbfs, -6.);
        assert!(p.envelope.len() <= BARS);
        assert_eq!(measure(&[0, 0]).pulse_bpm, None);
    }
}
