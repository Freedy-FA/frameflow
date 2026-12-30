//! Freeze editorial sidecars using the same immutable cut as the MP4.
use super::*;
use std::fmt::Write;

pub(crate) async fn write(
    dir: &std::path::Path,
    snap: &Snapshot,
    task: &VideoTask,
) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for (name, contents) in files(snap, Some(task))? {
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
    let (filename, bytes) = files(snap, None)?
        .into_iter()
        .find(|(file, _)| *file == name)
        .context("此版本没有该交接文件")?;
    let mime = match filename {
        "project.json" => "application/json",
        "subtitles.srt" => "application/x-subrip; charset=utf-8",
        "shots.tsv" => "text/tab-separated-values; charset=utf-8",
        _ => "text/plain; charset=utf-8",
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}

fn files(snap: &Snapshot, package: Option<&VideoTask>) -> Result<Vec<(&'static str, Vec<u8>)>> {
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
    let mut start = 0;
    for (i, c) in t.clips.iter().enumerate() {
        let end = start + c.frames;
        let (audio, offset) = c.audio();
        let sound = if c.volume > 0 && snap.assets.iter().any(|a| a.media == audio && a.has_audio) {
            format!("{} @ {} 帧 · {}%", name(audio), offset, c.volume)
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
        let (track, media, offset, text) = match &l.content {
            Content::Overlay {
                media, in_frame, ..
            } => ("配画", name(*media), *in_frame, ""),
            Content::Sound {
                media,
                in_frame,
                repeat,
                ..
            } => (
                "声音",
                name(*media),
                *in_frame,
                if *repeat { "循环" } else { "" },
            ),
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
    checks.push_str("\n请回看成片，核对字幕、口播、证据画面、封面与素材授权。\nsubtitles.srt 只含主轨台词，包含被设为隐藏的字幕。\nshots.tsv 使用 30 fps，结束帧不计入。素材栏给出名称，精确引用、循环、变速、调色和动效见工程。\nproject.json 需同一工作台资料库才能继续剪辑，未打包原始素材。\n");
    let mut files = vec![
        ("project.json", serde_json::to_vec_pretty(snap)?),
        ("shots.tsv", shots.into_bytes()),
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
