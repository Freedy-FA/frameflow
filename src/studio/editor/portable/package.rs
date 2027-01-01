//! A single editable cut and its referenced originals. No render job or local
//! project record is needed on the receiving side.
use super::*;
use ring::digest;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    format: String,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    bytes: u64,
    sha256: String,
}

// Only this inventory may be shown to the caller before they authorize
// sending complete originals. Do not forward an arbitrary JSON response.
#[derive(Serialize, Deserialize)]
pub struct PackInventory {
    id: Uuid,
    revision: u64,
    saved_revision: Option<u64>,
    cut_revision: u64,
    title: String,
    aspect: String,
    frames: u32,
    dry_run: bool,
    source_count: usize,
    sources: Vec<SourceInfo>,
    source_bytes: u64,
    snapshot_bytes: u64,
    local_upload_limit: u64,
}

#[derive(Serialize, Deserialize)]
struct SourceInfo {
    name: String,
    bytes: u64,
}

impl PackInventory {
    pub fn matches(&self, id: Uuid, revision: u64, saved: Option<u64>) -> bool {
        self.dry_run
            && self.id == id
            && self.revision == revision
            && self.saved_revision == saved
            && self.cut_revision == saved.unwrap_or(revision)
            && self.source_count == self.sources.len()
            && self.source_count > 0
            && self.sources.iter().all(|f| f.bytes > 0)
            && self
                .sources
                .iter()
                .try_fold(0u64, |n, f| n.checked_add(f.bytes))
                == Some(self.source_bytes)
    }
}

impl Manifest {
    pub(super) fn new() -> Self {
        Self {
            format: "frameflow.project.v1".into(),
            files: Vec::new(),
        }
    }

    pub(super) fn copy(
        &mut self,
        name: &str,
        size: u64,
        mut source: impl Read,
        mut dest: impl Write,
    ) -> Result<()> {
        let mut hash = digest::Context::new(&digest::SHA256);
        let mut buffer = vec![0; 128 * 1024];
        let mut bytes = 0;
        loop {
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            ensure!(n as u64 <= size - bytes, "工程包文件长度发生变化");
            dest.write_all(&buffer[..n])?;
            hash.update(&buffer[..n]);
            bytes += n as u64;
        }
        ensure!(bytes == size, "工程包文件不完整");
        let sha256 =
            hash.finish()
                .as_ref()
                .iter()
                .fold(String::with_capacity(64), |mut text, b| {
                    use std::fmt::Write;
                    write!(&mut text, "{b:02x}").unwrap();
                    text
                });
        self.files.push(Entry {
            name: name.into(),
            bytes,
            sha256,
        });
        Ok(())
    }

    pub(super) fn matches(mut self, mut declared: Self) -> bool {
        for m in [&mut self, &mut declared] {
            m.files.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        }
        self == declared
    }
}

fn write(output: impl Write, snapshot: Vec<u8>, sources: Vec<Original>) -> Result<()> {
    let mut zip = ZipWriter::new_stream(io::BufWriter::with_capacity(128 * 1024, output));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut manifest = Manifest::new();
    zip.start_file("project.json", options)?;
    manifest.copy(
        "project.json",
        snapshot.len() as u64,
        &snapshot[..],
        &mut zip,
    )?;
    for source in sources {
        zip.start_file(
            &source.name,
            options.large_file(source.size >= u64::from(u32::MAX)),
        )?;
        manifest.copy(&source.name, source.size, source.file, &mut zip)?;
    }
    zip.start_file("manifest.json", options)?;
    serde_json::to_writer_pretty(&mut zip, &manifest)?;
    zip.finish()?.flush()?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    revision: u64,
    #[serde(default, deserialize_with = "saved_revision")]
    saved_revision: Option<u64>,
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    rights_confirmed: bool,
}

// Only omission selects the live cut. An explicit null must not silently
// change which originals the user consented to include.
fn saved_revision<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(d).map(Some)
}

pub(crate) async fn pack(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(q): Json<Selection>,
) -> Result<Response, Error> {
    if !q.dry_run && !q.rights_confirmed {
        return Err(Error(anyhow::anyhow!(
            "请确认有权打包完整源素材，包括未剪入的片段、原声和隐藏轨道"
        )));
    }
    let project = load(&s, id, Some(q.revision)).await?;
    let timeline = match q.saved_revision {
        Some(version) => project.saved_cut(version)?.timeline.clone(),
        None => project.timeline,
    };
    if timeline.clips.is_empty() {
        return Err(Error(anyhow::anyhow!("主轨为空，请先添加视频或图片")));
    }
    let catalog = ed.cache.catalog(&s, &timeline).await?;
    let snapshot = Snapshot {
        project_id: id,
        revision: q.saved_revision.unwrap_or(q.revision),
        timeline,
        assets: media::assets(&catalog),
        source_aspect: None,
    };
    let data = serde_json::to_vec(&snapshot).context("无法保存剪辑快照")?;
    if data.len() as u64 > MAX_SNAPSHOT || catalog.len() + 2 > MAX_ENTRIES {
        return Err(Error(anyhow::anyhow!(
            "工程超过重连上限，快照最多 4 MiB，素材最多 298 份"
        )));
    }
    let sources = originals(catalog).await?;
    if q.dry_run {
        let files: Vec<_> = sources
            .iter()
            .map(|file| SourceInfo {
                name: file.label.clone(),
                bytes: file.size,
            })
            .collect();
        return Ok(Json(PackInventory {
            id,
            revision: q.revision,
            saved_revision: q.saved_revision,
            cut_revision: snapshot.revision,
            frames: snapshot.timeline.total(),
            title: snapshot.timeline.title,
            aspect: snapshot.timeline.aspect,
            dry_run: true,
            source_count: files.len(),
            sources: files,
            source_bytes: sources.iter().map(|file| file.size).sum(),
            snapshot_bytes: data.len() as u64,
            local_upload_limit: s.config.upload_max_bytes as u64,
        })
        .into_response());
    }
    let mut response = handoff::stream_zip(
        "attachment; filename=\"frameflow-project.zip\"",
        move |out| write(out, data, sources),
    );
    // The browser can stream directly to disk without opening the ZIP.
    response.headers_mut().insert(
        "x-frameflow-project-id",
        id.to_string().parse().context("工程编号无效")?,
    );
    response
        .headers_mut()
        .insert("x-frameflow-cut-revision", snapshot.revision.into());
    Ok(response)
}
