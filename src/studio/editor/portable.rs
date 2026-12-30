//! A portable archive is opt-in and single-aspect. Resolve only files
//! referenced by the exported cut, never paths supplied by the uploader.
use super::*;
use crate::materials::Pending;
use axum::extract::Query;
use futures_util::StreamExt;
use std::{
    collections::BTreeSet,
    io::{self, Read},
};
use tokio::io::AsyncWriteExt;
use zip::{CompressionMethod, ZipArchive};

pub(super) struct Original {
    pub name: String,
    pub file: std::fs::File,
    pub size: u64,
}

fn prefix(key: Media) -> String {
    match key {
        Media::Material(id) => format!("sources/material-{id}."),
        Media::Task(id) => format!("sources/task-{id}."),
        Media::Music(id) => format!("sources/music-{id}."),
    }
}

pub(super) async fn originals(s: &AppState, ed: &Editor, t: &Timeline) -> Result<Vec<Original>> {
    let mut items = Vec::new();
    for (key, source) in ed.cache.catalog(s, t).await? {
        let ext = source
            .path
            .extension()
            .and_then(|s| s.to_str())
            .context("源文件缺少扩展名")?;
        let file = fs::File::open(&source.path).await?;
        let metadata = file.metadata().await?;
        ensure!(metadata.is_file() && metadata.len() > 0, "无法读取源文件");
        items.push(Original {
            name: format!("{}{ext}", prefix(key)),
            file: file.into_std().await,
            size: metadata.len(),
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

// Only generated file names are ever written to disk. On failure, discard
// the staging directory and only the new UUIDs installed by this import.
struct Staging {
    root: PathBuf,
    installed: Vec<PathBuf>,
}

impl Drop for Staging {
    fn drop(&mut self) {
        for p in self.installed.iter().rev() {
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(p);
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn sources(t: &Timeline) -> BTreeSet<Media> {
    t.clips
        .iter()
        .flat_map(|c| [c.media, c.audio().0])
        .chain(t.layers.iter().filter_map(|l| l.content.media()))
        .collect()
}

fn unpack(root: PathBuf, limit: u64) -> Result<(Snapshot, Vec<(Media, PathBuf)>)> {
    let mut zip = ZipArchive::new(std::fs::File::open(root.join("upload.zip"))?)
        .context("请导入完整的交接 ZIP")?;
    ensure!(zip.len() <= 300, "交接包文件过多");
    let entries = zip
        .file_names()
        .map(|n| n.map(|x| x.into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    let projects = entries
        .iter()
        .map(String::as_str)
        .filter(|n| {
            matches!(
                *n,
                "vertical/project.json" | "landscape/project.json" | "square/project.json"
            )
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    ensure!(projects.len() == 1, "请选择单个画幅的附源素材 ZIP");
    let snap: Snapshot = {
        let file = zip.by_name(&projects[0])?;
        ensure!(
            file.compression() == CompressionMethod::Stored && file.size() <= 4 * 1024 * 1024,
            "工程文件过大或格式不符"
        );
        serde_json::from_reader(file.take(4 * 1024 * 1024 + 1)).context("工程快照格式错误")?
    };
    snap.timeline.validate()?;
    let keys = sources(&snap.timeline);
    ensure!(
        !snap.timeline.clips.is_empty()
            && projects[0] == format!("{}/project.json", snap.timeline.aspect)
            && keys.len() == snap.assets.len()
            && keys == snap.assets.iter().map(|a| a.media).collect(),
        "快照与素材清单不一致"
    );
    let mut paths = Vec::new();
    let mut total = 0u64;
    for (i, key) in keys.into_iter().enumerate() {
        let prefix = prefix(key);
        let names = entries
            .iter()
            .map(String::as_str)
            .filter(|n| n.starts_with(&prefix))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        ensure!(
            names.len() == 1,
            "未找到唯一的源素材，请使用「附源素材 ZIP」下载的完整包"
        );
        let ext = &names[0][prefix.len()..];
        ensure!(
            match key {
                Media::Music(_) => ext == "m4a",
                _ => matches!(
                    ext,
                    "mp4"
                        | "mov"
                        | "m4v"
                        | "webm"
                        | "avi"
                        | "mkv"
                        | "ogv"
                        | "ogg"
                        | "png"
                        | "jpg"
                        | "jpeg"
                ),
            },
            "源素材格式无效"
        );
        let file = zip.by_name(&names[0])?;
        let size = file.size();
        ensure!(
            file.compression() == CompressionMethod::Stored && size > 0 && size <= limit - total,
            "源素材大小或格式不符"
        );
        total += size;
        let path = root.join(format!("input-{i}.{ext}"));
        let mut out = std::fs::File::create_new(&path)?;
        ensure!(
            io::copy(&mut file.take(size + 1), &mut out)? == size,
            "源文件不完整"
        );
        paths.push((key, path));
    }
    Ok((snap, paths))
}

fn remap(t: &mut Timeline, map: &HashMap<Media, Media>) {
    for c in &mut t.clips {
        c.media = map[&c.media];
        if let Some(mix) = &c.mix {
            let (source, in_frame) = mix.audio();
            c.mix = Some(Mix::Source {
                source: map[&source],
                in_frame,
            });
        }
    }
    for l in &mut t.layers {
        match &mut l.content {
            Content::Sound { media, .. } | Content::Overlay { media, .. } => *media = map[media],
            Content::Text { .. } => {}
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Permission {
    #[serde(default)]
    rights_confirmed: bool,
}

pub(super) async fn restore(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Query(q): Query<Permission>,
    body: Body,
) -> Answer {
    q.rights_confirmed
        .then_some(())
        .context("请确认有权导入和编辑源素材")?;
    Ok(Json(import(&s, &ed, body).await?))
}

async fn import(s: &AppState, ed: &Editor, body: Body) -> Result<Value> {
    let root = s.config.data_dir.join(format!("relink-{}", Uuid::new_v4()));
    fs::create_dir(&root).await?;
    let stage = Staging {
        root: root.clone(),
        installed: Vec::new(),
    };
    let limit = s.config.upload_max_bytes as u64;
    let mut size = 0;
    let mut file = fs::File::create(root.join("upload.zip")).await?;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        size += bytes.len() as u64;
        ensure!(size <= limit, "交接 ZIP 超过当前工作台的导入上限");
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    drop(file);
    let _permit = ed.encoders.acquire().await?;
    // Keep the staging guard with the reader even if the request is cancelled.
    let (mut stage, mut snap, paths) = tokio::task::spawn_blocking(move || -> Result<_> {
        let (snap, paths) = unpack(stage.root.clone(), limit)?;
        Ok((stage, snap, paths))
    })
    .await??;
    let mut config = (*s.config).clone();
    config.data_dir = root.clone();
    fs::create_dir(root.join("materials")).await?;
    fs::create_dir(root.join("music")).await?;
    let mut mapping = HashMap::new();
    let mut installs = Vec::new();
    for (key, path) in paths {
        let asset = snap
            .assets
            .iter()
            .find(|a| a.media == key)
            .context("缺少素材说明")?;
        let (new, relative) = if matches!(key, Media::Music(_)) {
            let id = Uuid::new_v4();
            let name = PathBuf::from(format!("music/{id}.m4a"));
            fs::rename(path, root.join(&name)).await?;
            (Media::Music(id), name)
        } else {
            let pending = Pending::create(
                &root,
                path.file_name()
                    .and_then(|s| s.to_str())
                    .context("素材文件名无效")?,
            )
            .await?;
            fs::rename(path, pending.path()).await?;
            let mut credit = asset.credit.clone();
            if asset.ai_generated && !credit.starts_with("AI 生成 · ") {
                credit = format!("AI 生成 · {credit}");
            }
            let name = asset
                .name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_owned();
            let item = pending
                .finish(&config, name, credit, asset.source_url.clone())
                .await?;
            (
                Media::Material(item.id),
                PathBuf::from(format!("materials/{}", item.id)),
            )
        };
        mapping.insert(key, new);
        installs.push(relative);
    }
    remap(&mut snap.timeline, &mapping);
    let p = Project::new(snap.timeline);
    let staged = AppState {
        config: Arc::new(config),
        ..s.clone()
    };
    let catalog = Cache::default().catalog(&staged, &p.timeline).await?;
    for asset in &snap.assets {
        let restored = &catalog[&mapping[&asset.media]].asset;
        ensure!(
            (asset.width, asset.height, asset.has_audio)
                == (restored.width, restored.height, restored.has_audio)
                && match (asset.frames, restored.frames) {
                    (Some(a), Some(b)) => a.abs_diff(b) <= 1,
                    (None, None) => true,
                    _ => false,
                },
            "源素材与快照中的画幅、时长或音轨不符"
        );
    }
    fs::create_dir_all(s.config.data_dir.join("music")).await?;
    for relative in installs {
        let dest = s.config.data_dir.join(&relative);
        ensure!(!dest.exists(), "素材编号冲突");
        fs::rename(root.join(relative), &dest).await?;
        stage.installed.push(dest);
    }
    save(s, ed, &p, None).await?;
    stage.installed.clear();
    Ok(view(&p, &catalog))
}
