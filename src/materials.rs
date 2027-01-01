//! Reusable local footage. A material becomes visible only after media validation
//! and thumbnail creation succeed and the staging directory is renamed.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tokio::{fs, process::Command};
use uuid::Uuid;

use crate::{
    analysis,
    config::Config,
    models::{Shot, ShotChoice, VideoAnalysis},
};

pub const VIDEO_OPTIONS: &[&str] = &[
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,ogg",
];
const IMAGE_OPTIONS: &[&str] = &[
    "-protocol_whitelist",
    "file",
    "-f",
    "image2",
    "-pattern_type",
    "none",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Material {
    pub id: Uuid,
    pub name: String,
    pub credit: String,
    pub source_url: Option<String>,
    pub width: u32,
    pub height: u32,
    pub duration_seconds: Option<f64>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    extension: String,
    signature: Vec<u8>,
}

pub type Library = HashMap<Uuid, Material>;

fn directory(root: &Path, id: Uuid) -> PathBuf {
    root.join("materials").join(id.to_string())
}

fn is_image(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "png")
}

impl Material {
    pub fn path(&self, root: &Path) -> PathBuf {
        directory(root, self.id).join(format!("source.{}", self.extension))
    }
    pub fn thumb(&self, root: &Path) -> PathBuf {
        directory(root, self.id).join("thumb.jpg")
    }
    pub fn input_options(&self) -> &'static [&'static str] {
        if self.duration_seconds.is_some() {
            VIDEO_OPTIONS
        } else {
            IMAGE_OPTIONS
        }
    }
    pub fn fits(&self, start: f64, length: f64) -> bool {
        start.is_finite()
            && start >= 0.
            && match self.duration_seconds {
                Some(seconds) => start + length <= seconds + 0.0005,
                None => start == 0.,
            }
    }
    pub async fn load(root: &Path, id: Uuid) -> Result<Self> {
        let bytes = fs::read(directory(root, id).join("material.json")).await?;
        let item: Self = serde_json::from_slice(&bytes)?;
        ensure!(
            item.id == id && item.extension.bytes().all(|b| b.is_ascii_alphanumeric()),
            "无效的素材记录"
        );
        ensure!(item.path(root).is_file(), "素材文件已丢失");
        Ok(item)
    }
}

pub async fn list(root: &Path) -> Result<Library> {
    let mut entries = fs::read_dir(root.join("materials")).await?;
    let mut items = Library::new();
    while let Some(entry) = entries.next_entry().await? {
        if let Ok(id) = Uuid::parse_str(&entry.file_name().to_string_lossy()) {
            match Material::load(root, id).await {
                Ok(item) => {
                    items.insert(id, item);
                }
                Err(error) => tracing::warn!(%id, %error, "skipping unavailable material"),
            }
        }
    }
    Ok(items)
}

pub struct Pending {
    dir: PathBuf,
    id: Uuid,
    ext: String,
    poster_seconds: Option<f64>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.dir.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}
impl Pending {
    // Staging names remain unique even when importing the same bundled media.
    pub(crate) async fn bundled(
        cfg: &Config,
        id: Uuid,
        name: String,
        bytes: &[u8],
        poster_seconds: Option<f64>,
    ) -> Result<Material> {
        if directory(&cfg.data_dir, id).exists() {
            let item = Material::load(&cfg.data_dir, id).await?;
            ensure!(
                item.name == name
                    && name.ends_with(&format!(".{}", item.extension))
                    && item.duration_seconds.is_none() == is_image(&item.extension)
                    && fs::metadata(item.path(&cfg.data_dir)).await?.len() == bytes.len() as u64
                    && fs::read(item.path(&cfg.data_dir)).await? == bytes,
                "示例素材已被修改，请先检查本机素材库"
            );
            return Ok(item);
        }
        let mut pending = Self::create(&cfg.data_dir, &name).await?;
        pending.id = id;
        pending.poster_seconds = poster_seconds;
        fs::write(pending.path(), bytes).await?;
        pending
            .finish(cfg, name, "frameflow 本机内置素材".into(), None)
            .await
    }

    pub async fn create(root: &Path, name: &str) -> Result<Self> {
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        ensure!(
            is_image(&ext)
                || matches!(
                    ext.as_str(),
                    "mp4" | "mov" | "m4v" | "webm" | "avi" | "mkv" | "ogv" | "ogg"
                ),
            "请选择视频或 JPG、PNG 图片"
        );
        let id = Uuid::new_v4();
        let dir = directory(root, id).with_extension("part");
        fs::create_dir(&dir).await?;
        Ok(Self {
            dir,
            id,
            ext,
            poster_seconds: None,
        })
    }
    pub fn path(&self) -> PathBuf {
        self.dir.join(format!("source.{}", self.ext))
    }
    pub async fn finish(
        mut self,
        cfg: &Config,
        name: String,
        credit: String,
        source_url: Option<String>,
    ) -> Result<Material> {
        let path = self.path();
        let (width, height, duration_seconds, options) = if is_image(&self.ext) {
            let (w, h) =
                image::image_dimensions(&path).context("图片格式与扩展名不符或文件损坏")?;
            ensure!(
                w > 0 && h > 0 && w <= 10000 && h <= 10000 && w * h <= 40_000_000,
                "图片最长边限 10000 像素，总像素限 4000 万"
            );
            (w, h, None, IMAGE_OPTIONS)
        } else {
            let info = analysis::probe_media(&cfg.ffprobe_command, &path, true)
                .await
                .context("无法读取视频，请检查格式和 FFprobe")?;
            (
                info.width,
                info.height,
                Some(info.duration_seconds),
                VIDEO_OPTIONS,
            )
        };
        let thumb = self.dir.join("thumb.jpg");
        let mut command = Command::new(&cfg.ffmpeg_command);
        command.args(["-v", "error", "-nostdin"]).args(options);
        if let Some(d) = duration_seconds {
            let at = self.poster_seconds.unwrap_or_else(|| (d * 0.25).min(0.45));
            command.arg("-ss").arg(format!("{at:.3}"));
        }
        let result = command
            .arg("-i")
            .arg(&path)
            .args([
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-vf",
                "scale=360:360:force_original_aspect_ratio=decrease,setsar=1",
                "-q:v",
                "3",
            ])
            .arg(&thumb)
            .kill_on_drop(true)
            .output()
            .await
            .context("启动 FFmpeg 失败")?;
        ensure!(
            result.status.success() && thumb.is_file(),
            "素材解码失败，无法生成预览"
        );
        let signature = tokio::task::spawn_blocking(move || signature(&thumb)).await??;
        let item = Material {
            id: self.id,
            name,
            credit,
            source_url,
            width,
            height,
            duration_seconds,
            created_at: chrono::Utc::now(),
            extension: self.ext.clone(),
            signature,
        };
        fs::write(
            self.dir.join("material.json"),
            serde_json::to_vec_pretty(&item)?,
        )
        .await?;
        fs::rename(&self.dir, directory(&cfg.data_dir, self.id)).await?;
        self.dir.clear();
        Ok(item)
    }
}

pub fn validate(
    analysis: &VideoAnalysis,
    choices: &mut [ShotChoice],
    library: &Library,
) -> Result<()> {
    ensure!(
        choices.len() == analysis.shots.len(),
        "镜头数量已变化，请重新打开配素材窗口"
    );
    for (shot, choice) in analysis.shots.iter().zip(choices) {
        ensure!(
            shot.index == choice.index,
            "请按镜头顺序提交，每个镜头只出现一次"
        );
        choice.keyword = choice.keyword.trim().to_owned();
        ensure!(
            choice.keyword.chars().count() <= 100,
            "关键词最多 100 个字符"
        );
        if let Some(id) = choice.material_id {
            let item = library
                .get(&id)
                .with_context(|| format!("镜头 {} 的素材已丢失，请重新选择", shot.index))?;
            ensure!(
                item.fits(choice.in_seconds, shot.duration_seconds),
                "镜头 {} 的素材时长不足或入点无效",
                shot.index
            );
        } else {
            ensure!(choice.in_seconds == 0., "未配素材的镜头不能设置入点");
        }
    }
    Ok(())
}

fn signature(path: &Path) -> Result<Vec<u8>> {
    Ok(image::open(path)?
        .thumbnail_exact(4, 4)
        .into_rgb8()
        .into_raw())
}

// Prefer a similar spatial color distribution with little loss to centre cropping.
// This is deliberately independent of the keyword filter (no object recognition).
fn cost(reference: &[u8], ratio: f64, item: &Material) -> f64 {
    let delta = reference
        .iter()
        .zip(&item.signature)
        .map(|(a, b)| a.abs_diff(*b) as f64)
        .sum::<f64>();
    let relative = ratio * item.height as f64 / item.width as f64;
    delta / (48. * 255.) + 0.28 * (1. - relative.min(1. / relative))
}

fn first_gap(item: &Material, shot: &Shot, used: Option<&Vec<(f64, f64)>>) -> Option<f64> {
    let mut at = 0.;
    if let Some(spans) = used {
        item.duration_seconds?;
        for &(start, end) in spans {
            if start >= at + shot.duration_seconds {
                break;
            }
            at = end.max(at);
        }
    }
    item.fits(at, shot.duration_seconds).then_some(at)
}

pub fn fill(dir: &Path, analysis: &VideoAnalysis, choices: &mut [ShotChoice], library: &Library) {
    let mut used: HashMap<Uuid, Vec<(f64, f64)>> = HashMap::new();
    let mut empty = vec![];
    for (shot, choice) in analysis.shots.iter().zip(choices) {
        if let Some(id) = choice.material_id {
            used.entry(id)
                .or_default()
                .push((choice.in_seconds, choice.in_seconds + shot.duration_seconds));
        } else {
            empty.push((shot, choice));
        }
    }
    for spans in used.values_mut() {
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    // Allocate the most constrained shots before the short, unlabelled ones.
    empty.sort_by(|(a, x), (b, y)| {
        x.keyword
            .is_empty()
            .cmp(&y.keyword.is_empty())
            .then_with(|| b.duration_seconds.total_cmp(&a.duration_seconds))
    });
    let ratio = analysis.width as f64 / analysis.height as f64;
    for (shot, choice) in empty {
        let keyword = choice.keyword.to_lowercase();
        let Ok(reference) = signature(&dir.join(format!("shot-{:04}.jpg", shot.index))) else {
            continue;
        };
        let best = library
            .values()
            .filter(|item| keyword.is_empty() || item.name.to_lowercase().contains(&keyword))
            .filter_map(|item| {
                let spans = used.get(&item.id);
                let at = first_gap(item, shot, spans)?;
                Some((item.id, at, spans.is_some(), cost(&reference, ratio, item)))
            })
            .min_by(|a, b| {
                a.2.cmp(&b.2)
                    .then_with(|| a.3.total_cmp(&b.3))
                    .then_with(|| a.0.cmp(&b.0))
            });
        if let Some((id, at, ..)) = best {
            choice.material_id = Some(id);
            choice.in_seconds = at;
            let spans = used.entry(id).or_default();
            spans.insert(
                spans.partition_point(|s| s.0 < at),
                (at, at + shot.duration_seconds),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(name: &str, seconds: Option<f64>, tone: u8) -> Material {
        Material {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            width: 640,
            height: 360,
            duration_seconds: seconds,
            signature: vec![tone; 48],
            credit: String::new(),
            source_url: None,
            created_at: chrono::Utc::now(),
            extension: "mp4".to_owned(),
        }
    }

    #[test]
    fn preserves_manual_choices_and_reuses_only_unoccupied_ranges() -> Result<()> {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        std::fs::create_dir(&dir)?;
        let mut shots = Vec::new();
        let mut choices = Vec::new();
        for index in 1..=6 {
            let keyframe_file = format!("shot-{index:04}.jpg");
            image::RgbImage::new(16, 16).save(dir.join(&keyframe_file))?;
            shots.push(Shot {
                index,
                keyframe_file,
                start_seconds: index as f64 - 1.,
                end_seconds: index as f64,
                duration_seconds: 1.,
            });
            choices.push(ShotChoice {
                index,
                ..Default::default()
            });
        }
        let analysis = VideoAnalysis {
            schema: String::new(),
            source_file: String::new(),
            duration_seconds: 6.,
            width: 640,
            height: 360,
            frame_rate: None,
            video_codec: None,
            has_audio: false,
            audio: None,
            scene_threshold: 0.24,
            min_shot_seconds: 0.45,
            shots,
        };
        let video = material("Sea.mp4", Some(3.), 180);
        let dark = material("night.png", None, 0);
        let bright = material("sun.jpg", None, 255);
        let (v, d, b) = (video.id, dark.id, bright.id);
        let library = Library::from([(v, video), (d, dark), (b, bright)]);
        choices[1].material_id = Some(v);
        choices[1].in_seconds = 1.;
        choices[2].keyword = "sea".into();
        choices[3].keyword = "SEA".into();
        choices[4].keyword = "missing".into();
        fill(&dir, &analysis, &mut choices, &library);
        std::fs::remove_dir_all(dir)?;
        assert_eq!(choices[0].material_id, Some(d));
        assert_eq!(choices[1].in_seconds, 1.);
        assert_eq!(choices[2].in_seconds, 0.);
        assert_eq!(choices[3].in_seconds, 2.);
        assert!(choices[4].material_id.is_none());
        assert_eq!(choices[5].material_id, Some(b));
        validate(&analysis, &mut choices, &library)?;
        choices[3].in_seconds = 2.1;
        assert!(validate(&analysis, &mut choices, &library).is_err());
        choices[3].in_seconds = 2.;
        choices[0].in_seconds = 0.1;
        assert!(validate(&analysis, &mut choices, &library).is_err());
        choices[0].in_seconds = 0.;
        choices.swap(0, 1);
        assert!(validate(&analysis, &mut choices, &library).is_err());
        Ok(())
    }
}
