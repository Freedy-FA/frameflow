//! Import once, then prepare a sound layer without reading or writing a project.
use super::{ClientError, FrameflowClient};
use anyhow::{Context, Result, ensure};
use frameflow::{TIMELINE_FPS, TIMELINE_LIMIT};
use reqwest::multipart;
use serde_json::{Value, json};
use std::{fmt, path::Path};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, clap::ValueEnum, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum AudioKind {
    /// Play once at 100% volume. Up to 30 minutes, 128 MiB request.
    #[default]
    Narration,
    /// Loop at 35% volume. Only the first 180 seconds, 32 MiB request.
    Music,
}

#[derive(Debug, Default, clap::Args, serde::Deserialize)]
#[serde(default)]
pub struct AudioOptions {
    /// Select the upload limit and layer defaults.
    #[arg(long, value_enum, default_value = "narration")]
    kind: AudioKind,
    /// First output frame of the layer (30 fps).
    #[arg(long, default_value_t = 0)]
    start: u32,
    /// Desired layer length. Music loops, narration stops at its end. Defaults to source length.
    #[arg(long)]
    frames: Option<u32>,
    /// Layer volume in percent (0–200).
    #[arg(long)]
    volume: Option<u32>,
    /// Lower music under main audio and narration. Music only.
    #[arg(long)]
    duck: bool,
}

#[derive(Debug)]
pub(super) struct CheckingAudio(pub Uuid);

impl fmt::Display for CheckingAudio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Imported audio {} but could not verify its duration",
            self.0
        )
    }
}

impl FrameflowClient {
    pub async fn import_audio(&self, file: &Path, options: AudioOptions) -> Result<Value> {
        let AudioOptions {
            kind,
            start,
            frames,
            volume,
            duck,
        } = options;
        let (route, max_mib, voice, default_volume, role) = match kind {
            AudioKind::Narration => ("/api/studio/narration", 128, true, 100, "旁白"),
            AudioKind::Music => ("/api/studio/music", 32, false, 35, "配乐"),
        };
        let volume = volume.unwrap_or(default_volume);
        ensure!(volume <= 200, "volume must be 0–200");
        ensure!(!voice || !duck, "duck is only available for music");
        ensure!(
            start < TIMELINE_LIMIT
                && frames.is_none_or(|n| (1..=TIMELINE_LIMIT - start).contains(&n)),
            "choose a positive layer length ending within {TIMELINE_LIMIT} frames"
        );

        let input = tokio::fs::File::open(file)
            .await
            .with_context(|| format!("open audio file {}", file.display()))?;
        let meta = input.metadata().await?;
        ensure!(
            meta.is_file() && meta.len() > 0,
            "choose a nonempty audio file"
        );
        ensure!(
            meta.len() < max_mib * 1024 * 1024,
            "audio request must fit within {max_mib} MiB"
        );
        // Studio reads the file as the first multipart field. The other
        // import routes expect a rights field first and use upload_form.
        let part = multipart::Part::stream_with_length(input, meta.len()).file_name("audio");
        let response = self
            .http
            .post(self.url(route))
            .header("X-Frameflow", "studio")
            .multipart(multipart::Form::new().part("file", part))
            .send()
            .await?;
        let uploaded = self.read_json(response).await?;
        let id = uploaded["id"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(ClientError::InvalidResponse("an imported audio UUID"))?;
        let media = json!({"music":id});
        let (source_frames, seconds) = self
            .audio_duration(&media)
            .await
            .context(CheckingAudio(id))?;
        let mut length = frames.unwrap_or(source_frames).min(TIMELINE_LIMIT - start);
        if voice {
            length = length.min(source_frames);
        }
        let mut result = json!({
            "id":id, "kind":kind, "media":media, "fps":TIMELINE_FPS,
            "frames":source_frames, "duration_seconds":seconds,
            "ops":[{"op":"layer", "item":{"start":start, "frames":length, "content":{
                "kind":"sound", "media":media, "in_frame":0, "volume":volume, "fade":0,
                "audio_role":role, "voice":voice, "repeat":!voice, "duck":duck
            }}}]
        });
        // The source is the transcoded file. At a service limit we cannot
        // tell whether there was more audio in the original.
        if voice && source_frames > TIMELINE_LIMIT {
            result["warning"] = json!(
                "Narration exceeds the 30-minute timeline. Only the portion that fits can play. Check the original before applying."
            );
        } else if !voice && source_frames >= 180 * TIMELINE_FPS {
            result["warning"] = json!(
                "Music reached the 180-second import limit. Check the end before looping or applying."
            );
        }
        Ok(result)
    }

    async fn audio_duration(&self, media: &Value) -> Result<(u32, f64)> {
        let source = self
            .studio_post("/api/studio/timeline-source", media.clone())
            .await?;
        let invalid = || ClientError::InvalidResponse("the imported audio source and its duration");
        ensure!(
            source["media"] == *media && source["has_audio"] == true,
            invalid()
        );
        let frames = source["frames"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0)
            .ok_or_else(invalid)?;
        let fps = f64::from(TIMELINE_FPS);
        // Older workbenches only expose the editor's rounded frame count.
        let seconds = match source.get("duration_seconds") {
            Some(v) => v
                .as_f64()
                .filter(|&s| s > 0. && (s * fps).round().max(1.) == f64::from(frames))
                .ok_or_else(invalid)?,
            None => f64::from(frames) / fps,
        };
        Ok((frames, seconds))
    }
}
