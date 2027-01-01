//! Freeze editorial sidecars using the same immutable cut as the MP4.
use super::*;
use std::fmt::Write;
use std::io::{self, Write as IoWrite};
use tokio::sync::mpsc;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(crate) async fn write(
    dir: &std::path::Path,
    snap: &Snapshot,
    task: &VideoTask,
) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for (name, contents) in files(snap, Some(task), false)? {
        fs::write(dir.join(name), contents).await?;
        names.push(name.to_owned());
    }
    Ok(names)
}

/// Creators can hand off a local export without selecting a platform or
/// confirming publication rights. Only expose files derived from its cut.
pub(super) async fn download(
    State(s): State<AppState>,
    Path((id, name)): Path<(Uuid, String)>,
) -> Result<Response, Error> {
    let task = s
        .store
        .get(&id.to_string())
        .await
        .context("找不到成片任务")?;
    let snap = task
        .edit
        .as_ref()
        .filter(|_| task.file_path.is_some())
        .context("这条任务没有已导出的时间线成片")?;
    let (filename, bytes) = files(snap, None, false)?
        .into_iter()
        .find(|(file, _)| *file == name)
        .context("此版本没有该交接文件")?;
    let mime = match filename {
        "project.json" => "application/json",
        "subtitles.srt" => "application/x-subrip; charset=utf-8",
        "shots.tsv" | "markers.tsv" | "audio.tsv" => "text/tab-separated-values; charset=utf-8",
        _ => "text/plain; charset=utf-8",
    };
    selected_response(
        (
            [
                (header::CONTENT_TYPE, mime.to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{filename}\""),
                ),
            ],
            bytes,
        ),
        &[id],
        false,
    )
}

// Bind both the sidecar and ZIP responses to the selected exports. Keep the
// files themselves unchanged for existing readers and offline imports.
fn selected_response(
    body: impl IntoResponse,
    tasks: &[Uuid],
    include_sources: bool,
) -> Result<Response, Error> {
    let ids = tasks
        .iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(
        "x-frameflow-handoff-tasks",
        ids.parse().context("成片任务编号无效")?,
    );
    headers.insert(
        "x-frameflow-include-sources",
        header::HeaderValue::from_static(if include_sources { "true" } else { "false" }),
    );
    Ok(response)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    tasks: Vec<Uuid>,
    #[serde(default)]
    include_sources: bool,
}

type Sidecars = Vec<(&'static str, Vec<u8>)>;

struct Cut {
    aspect: String,
    movie: std::fs::File,
    size: u64,
    sidecars: Sidecars,
    sources: Vec<portable::Original>,
}

// Check and open every original before sending the first byte. A later
// transcode or change to a task's caption must not enter this archive.
async fn select(s: &AppState, ed: &Editor, selection: &Selection) -> Result<Vec<Cut>> {
    let tasks = &selection.tasks;
    let include_sources = selection.include_sources;
    ensure!(
        !include_sources || tasks.len() == 1,
        "附源素材时请单独选择一个画幅"
    );
    ensure!((1..=3).contains(&tasks.len()), "请选择同一版的 1–3 条成片");
    let mut cuts = Vec::new();
    let mut origin = None;
    for id in tasks {
        let task = s
            .store
            .get(&id.to_string())
            .await
            .context("找不到成片任务")?;
        let snap = task.edit.context("请只选择时间线成片")?;
        let key = (snap.project_id, snap.revision);
        ensure!(
            *origin.get_or_insert(key) == key,
            "只能合并同一工程、同一版的成片"
        );
        let aspect = &snap.timeline.aspect;
        ensure!(
            !cuts.iter().any(|c: &Cut| c.aspect == *aspect),
            "每种画幅只选一条成片"
        );
        let path = s.config.data_dir.join("media").join(format!("{id}.mp4"));
        ensure!(
            task.file_path.as_deref().map(std::path::Path::new) == Some(path.as_path()),
            "尚未生成对应的剪辑 MP4"
        );
        let movie = fs::File::open(path)
            .await
            .context("原始成片已移走，请重新导出")?;
        let meta = movie.metadata().await?;
        ensure!(meta.is_file() && meta.len() > 0, "原始成片无效，请重新导出");
        let sources = if include_sources {
            portable::originals(ed.cache.catalog(s, &snap.timeline).await?).await?
        } else {
            Vec::new()
        };
        cuts.push(Cut {
            sources,
            aspect: aspect.clone(),
            movie: movie.into_std().await,
            size: meta.len(),
            sidecars: files(&snap, None, include_sources)?,
        });
    }
    Ok(cuts)
}

// Apply back pressure while writing large MP4s. No temporary archive is
// retained, and closing the browser request stops the writer.
pub(super) struct Chunks(mpsc::Sender<io::Result<Vec<u8>>>);
impl IoWrite for Chunks {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0
            .blocking_send(Ok(data.to_vec()))
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn archive(output: impl IoWrite, cuts: Vec<Cut>) -> Result<()> {
    let mut zip = ZipWriter::new_stream(io::BufWriter::with_capacity(128 * 1024, output));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for mut cut in cuts {
        let dir = cut.aspect;
        zip.start_file(
            format!("{dir}/video.mp4"),
            options.large_file(cut.size >= u64::from(u32::MAX)),
        )?;
        ensure!(
            io::copy(&mut cut.movie, &mut zip)? == cut.size,
            "原始成片发生变化"
        );
        for mut src in cut.sources {
            zip.start_file(
                src.name,
                options.large_file(src.size >= u64::from(u32::MAX)),
            )?;
            ensure!(
                io::copy(&mut src.file, &mut zip)? == src.size,
                "源素材发生变化"
            );
        }
        for (name, contents) in cut.sidecars {
            zip.start_file(format!("{dir}/{name}"), options)?;
            zip.write_all(&contents)?;
        }
    }
    zip.finish()?.flush()?;
    Ok(())
}

pub(super) async fn bundle(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(selection): Json<Selection>,
) -> Result<Response, Error> {
    let cuts = select(&s, &ed, &selection).await?;
    let response = stream_zip("attachment; filename=\"handoff.zip\"", move |out| {
        archive(out, cuts)
    });
    selected_response(response, &selection.tasks, selection.include_sources)
}

pub(super) fn stream_zip(
    disposition: &'static str,
    write: impl FnOnce(Chunks) -> Result<()> + Send + 'static,
) -> Response {
    let (tx, rx) = mpsc::channel(4);
    tokio::task::spawn_blocking(move || {
        if let Err(e) = write(Chunks(tx.clone())) {
            let _ = tx.blocking_send(Err(io::Error::other(e)));
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|chunk| (chunk, rx))
    });
    (
        [
            (header::CONTENT_TYPE, "application/zip"),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        Body::from_stream(stream),
    )
        .into_response()
}

fn short(media: Media) -> String {
    let (kind, id) = match media {
        Media::Music(id) => ("A", id),
        Media::Task(id) => ("T", id),
        Media::Material(id) => ("M", id),
    };
    format!("{kind}-{}", &id.simple().to_string()[..8])
}

fn role<'a>(custom: &'a str, default: &'a str) -> &'a str {
    if custom.trim().is_empty() {
        default
    } else {
        custom.trim()
    }
}

fn files(snap: &Snapshot, package: Option<&VideoTask>, portable: bool) -> Result<Sidecars> {
    let t = &snap.timeline;
    t.validate()?;
    let name = |media| {
        snap.assets
            .iter()
            .find(|a| a.media == media)
            .map(|a| a.name.as_str())
            .unwrap_or("缺少来源")
    };
    let mut shots = String::from(
        "\u{feff}轨道\t序号\t起帧\t结束帧(不含)\t起始时间\t结束时间\t素材\t原片入点(帧)\t原片出点(帧)\t声音或说明\r\n",
    );
    let mut markers = String::from("\u{feff}镜号\t绝对帧\t时间码\t标签\t镜内帧\r\n");
    let mut sounds = String::from(
        "\u{feff}轨道\t序号\t角色\t素材短 ID\t时间线起帧\t结束帧(不含)\t源入帧\t源跨度(帧)\t速度(%)\t音量(%)\t循环\t素材\r\n",
    );
    let mut start = 0;
    for (i, c) in t.clips.iter().enumerate() {
        let end = start + c.frames;
        for m in &c.markers {
            let at = start + m.at;
            writeln!(
                markers,
                "{}\t{at}\t{}\t{}\t{}\r",
                i + 1,
                srt_time(at),
                cell(&m.text),
                m.at
            )?;
        }
        let (audio, offset) = c.audio();
        let sound = if c.volume > 0 && snap.assets.iter().any(|a| a.media == audio && a.has_audio) {
            let label = role(
                &c.audio_role,
                if c.mix.is_some() {
                    "绑定音轨"
                } else {
                    "原声"
                },
            );
            let id = short(audio);
            writeln!(
                sounds,
                "主轨\t{}\t{}\t{id}\t{start}\t{end}\t{offset}\t{}\t{}\t{}\t否\t{}\r",
                i + 1,
                cell(label),
                c.source_span(c.frames),
                c.speed,
                c.volume,
                cell(name(audio))
            )?;
            format!(
                "{label} · {id} · {} @ {} 帧 · {}%",
                name(audio),
                offset,
                c.volume
            )
        } else {
            "静音".into()
        };
        writeln!(
            shots,
            "主轨\t{}\t{start}\t{end}\t{}\t{}\t{}\t{}\t{}\t{}\r",
            i + 1,
            srt_time(start),
            srt_time(end),
            cell(name(c.media)),
            c.in_frame,
            u64::from(c.in_frame) + u64::from(c.source_span(c.frames)),
            cell(&sound)
        )?;
        start = end;
    }
    for (i, l) in t.layers.iter().enumerate() {
        if l.hidden || l.start >= t.total() {
            continue;
        }
        let end = (l.start + l.frames).min(t.total());
        let detail;
        let (track, media, offset, text) = match &l.content {
            Content::Overlay {
                media, in_frame, ..
            } => ("配画", name(*media), *in_frame, ""),
            Content::Sound {
                media,
                in_frame,
                repeat,
                audio_role,
                voice,
                duck,
                volume,
                ..
            } => {
                let label = role(
                    audio_role,
                    if *voice {
                        "旁白"
                    } else if *duck || *repeat {
                        "配乐"
                    } else {
                        "附加音轨"
                    },
                );
                let id = short(*media);
                writeln!(
                    sounds,
                    "声音\t{}\t{}\t{id}\t{}\t{end}\t{in_frame}\t{}\t100\t{volume}\t{}\t{}\r",
                    i + 1,
                    cell(label),
                    l.start,
                    end - l.start,
                    if *repeat { "是" } else { "否" },
                    cell(name(*media))
                )?;
                detail = format!(
                    "{label} · {id} · {volume}%{}",
                    if *repeat { " · 循环" } else { "" }
                );
                ("声音", name(*media), *in_frame, detail.as_str())
            }
            Content::Text { text, .. } => ("标题", "", 0, text.as_str()),
        };
        writeln!(
            shots,
            "{track}\t{}\t{}\t{end}\t{}\t{}\t{}\t{}\t{}\t{}\r",
            i + 1,
            l.start,
            srt_time(l.start),
            srt_time(end),
            cell(media),
            offset,
            u64::from(offset) + u64::from(end - l.start),
            cell(text)
        )?;
    }
    let mut checks = format!(
        "工程 {} · v{}\n{} · {} 帧 · 30 fps · {} 句\n剪辑标题　{}\n",
        snap.project_id,
        snap.revision,
        t.aspect,
        t.total(),
        t.transcript().len(),
        t.title,
    );
    if let Some(source) = &snap.source_aspect {
        writeln!(checks, "从 {source} 工程另导出此画幅，请复核构图和字幕。")?;
    }
    if let Some(task) = package {
        writeln!(
            checks,
            "本次标题　{}\n封面　{} 张",
            task.title,
            task.covers.len()
        )?;
        if t.title != task.title || t.description != task.description || t.tags != task.tags {
            checks.push_str("交付文案已在导出后调整，请以 caption.txt 为准。\n");
        }
        if task.rendered_path.is_some() {
            checks.push_str("视频另做过画幅转换，镜头表和工程记录的是转换前的剪辑。\n");
        }
    } else {
        checks.push_str("对应时间线原始导出，不含另选的封面、后改文案或二次转码。\n");
    }
    for (i, c) in t.clips.iter().enumerate() {
        for m in &c.markers {
            if m.text.starts_with("待补拍 · ") || m.text == "待配画 · 参考上期位置" {
                writeln!(checks, "第 {} 段　{}", i + 1, m.text)?;
            }
        }
    }
    checks.push_str("\n请回看成片，核对字幕、口播、证据画面、封面与素材授权。\nsubtitles.srt 只含主轨台词，包含被设为隐藏的字幕。\nmarkers.tsv 列出动作标记的绝对帧和镜内帧。audio.tsv 列出主轨和已启用附加声音的角色、素材短 ID、剪后位置和源入点。短 ID 前缀 A 为音频，T 为任务，M 为素材。\nshots.tsv 使用 30 fps，结束帧不计入。素材栏给出名称，精确引用、循环、变速、调色和动效见工程。\n");
    checks.push_str(if portable {
        "本包包含完整源素材。换机时在时间线首页点「重连工程或交接 ZIP」，导入完整 ZIP 新建工程。请核对素材授权后再分享。\n"
    } else {
        "project.json 需同一工作台资料库才能继续剪辑，未打包原始素材。\n"
    });
    let mut files = vec![
        ("project.json", serde_json::to_vec_pretty(snap)?),
        ("shots.tsv", shots.into_bytes()),
        ("markers.tsv", markers.into_bytes()),
        ("audio.tsv", sounds.into_bytes()),
        ("review.txt", checks.into_bytes()),
    ];
    if !t.transcript().is_empty() {
        files.push(("subtitles.srt", t.transcript_srt().into_bytes()));
    }
    Ok(files)
}

fn cell(s: &str) -> String {
    let mut value = s.replace(['\r', '\n', '\t'], " ");
    if value.trim_start().starts_with(['=', '+', '-', '@', '"']) {
        value.insert(0, '\'');
    }
    value
}
