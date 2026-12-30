//! Build an independent cut from an explicit allow-list. A saved version is
//! read directly, never restored into the previous episode's working copy.
use super::*;

use std::collections::HashSet;

mod starts;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .merge(starts::routes())
        .route("/episodes", post(create_episode))
        .route("/timelines/{id}/outline", get(outline))
        .route("/editor-check", get(capabilities))
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Term {
    pub from: String,
    pub to: String,
}

pub(super) fn validate_terms(terms: &[Term]) -> Result<()> {
    ensure!(terms.len() <= 100, "每份栏目专名表最多 100 条");
    let mut seen = HashSet::new();
    for rule in terms {
        ensure!(
            rule.from != rule.to
                && seen.insert(&rule.from)
                && [&rule.from, &rule.to].iter().all(|s| !s.trim().is_empty()
                    && s.trim() == **s
                    && s.chars().count() <= 60
                    && !s.chars().any(char::is_control)),
            "专名需为 1–60 字，请移除重复、相同或空白的写法"
        );
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub id: Uuid,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Episode {
    title: String,
    source: Option<Origin>,
    #[serde(default)]
    pacing: Pacing,
    aspect: Option<String>,
    video: Option<Media>,
    narration: Option<Uuid>,
    srt: Option<String>,
    #[serde(default)]
    intro: usize,
    #[serde(default)]
    outro: usize,
    #[serde(default)]
    bookend_audio: bool,
    #[serde(default)]
    guide_overlays: bool,
    #[serde(default)]
    reset_style: bool,
    #[serde(default)]
    reset_terms: bool,
    #[serde(default)]
    dry_run: bool,
}

fn outline_info(t: &Timeline) -> Value {
    json!({
        "title":t.title, "aspect":t.aspect, "frames":t.total(),
        "lines":t.transcript().len(), "layers":t.layers.len(), "terms":t.terms,
        "caption_style":t.caption_style, "overlay_starts":overlay_starts(t).collect::<Vec<_>>(),
        "clips":t.clips.iter().map(|c| json!({
            "media":c.media, "frames":c.frames, "in_frame":c.in_frame,
            "bookend":c.bookend,"look":c.look,"speed":c.speed
        })).collect::<Vec<_>>()
    })
}

fn overlay_starts(t: &Timeline) -> impl Iterator<Item = u32> + '_ {
    t.layers.iter().filter_map(|l| {
        (!l.hidden && matches!(l.content, Content::Overlay { opacity: 1.., .. })).then_some(l.start)
    })
}

// A guide contains only a time hint. Never copy a picture, its caption,
// file reference, or a marker supplied by the previous project.
fn guide_overlays(t: &mut Timeline, old: &Timeline, from: u32, span: u32) -> Result<()> {
    if span == 0 {
        return Ok(());
    }
    let total = t.total();
    let lines = t.transcript();
    let positions: std::collections::BTreeSet<_> = overlay_starts(old)
        .filter(|&at| at >= from && at < from + span)
        .map(|at| {
            let target = (at - from) * total / span;
            lines
                .iter()
                .find(|l| l.start <= target && target < l.end)
                .or_else(|| lines.iter().min_by_key(|l| l.start.abs_diff(target)))
                .map_or(target, |l| l.start)
        })
        .collect();
    for at in positions {
        t.clips[0].mark(at, "待配画 · 参考上期位置")?;
    }
    Ok(())
}

// Listing a cut should not require the old evidence or mix to be online.
async fn outline(State(s): State<AppState>, Path(id): Path<Uuid>) -> Answer {
    let p = load(&s, id, None).await?;
    Ok(Json(json!({
        "id":id,"revision":p.revision,"current":outline_info(&p.timeline),
        "versions":p.versions.iter().rev().map(|v|json!({
            "revision":v.revision,"name":v.name,"cut":outline_info(&v.timeline)
        })).collect::<Vec<_>>()
    })))
}

async fn capabilities(State(s): State<AppState>) -> Answer {
    async fn probe(command: &str, arg: &str) -> Option<String> {
        let out = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            tokio::process::Command::new(command)
                .kill_on_drop(true)
                .args(["-hide_banner", arg])
                .output(),
        )
        .await
        .ok()?
        .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
    let cfg = &s.config;
    let (filters, probe, encoders) = tokio::join!(
        probe(&cfg.ffmpeg_command, "-filters"),
        probe(&cfg.ffprobe_command, "-version"),
        probe(&cfg.ffmpeg_command, "-encoders")
    );
    let has = |s: &str| {
        filters
            .as_ref()
            .is_some_and(|v| v.lines().any(|l| l.split_whitespace().nth(1) == Some(s)))
    };
    Ok(Json(
        json!({"ffmpeg":filters.is_some(),"ffprobe":probe.is_some(),
        "h264":encoders.is_some_and(|v|v.contains("libx264 ")),
        "subtitles":has("ass"),"whisper":has("whisper"),
        "model":cfg.data_dir.join("models/whisper.bin").is_file()}),
    ))
}

fn bookend(c: &Clip, kind: Bookend, audio: bool) -> Clip {
    let mut clean = c.clone();
    clean.bookend = Some(kind);
    clean.caption.clear();
    clean.cues.clear();
    clean.markers.clear();
    clean.mix = None;
    clean.audio_role.clear();
    clean.volume = if audio { 100 } else { 0 };
    clean
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Pacing {
    #[default]
    Follow,
    Sentences,
    Continuous,
}

// Select distinct sentence boundaries, reserving enough cuts for the remaining
// shots. Long opening or closing shots must not swallow the intervening ones.
fn layout(draft: &Timeline, old: &[Clip], pacing: Pacing) -> Result<Vec<(u32, u32, usize)>> {
    let total = draft.total();
    let rows = draft.transcript();
    let ends: Vec<_> = rows.iter().skip(1).map(|r| r.start).collect();
    if matches!(pacing, Pacing::Sentences) {
        ensure!(!rows.is_empty(), "逐句分镜需要选择本期 SRT");
        ensure!(
            rows.len() <= MAX_CLIPS,
            "逐句分镜最多 120 句，请选择沿用切点或连续口播"
        );
    }
    let max_parts = if rows.is_empty() {
        total as usize
    } else {
        rows.len()
    };
    let count = match pacing {
        Pacing::Continuous => 1,
        Pacing::Sentences => max_parts,
        Pacing::Follow => old.len().max(1).min(max_parts),
    };
    let old_total = old.iter().map(|c| u64::from(c.frames)).sum::<u64>().max(1);
    let mut last = 0;
    let mut pos = 0;
    let mut next = 0;
    let mut parts = Vec::with_capacity(count);
    for i in 0..count {
        let index = i * old.len().saturating_sub(1) / (count - 1).max(1);
        let remaining = count - 1 - i;
        let cut = if remaining == 0 {
            total
        } else if count == max_parts && !rows.is_empty() {
            ends[i]
        } else if count == max_parts {
            i as u32 + 1
        } else {
            pos += u64::from(old[i].frames);
            let target = ((pos * u64::from(total) + old_total / 2) / old_total) as u32;
            if rows.is_empty() {
                target.clamp(last + 1, total - remaining as u32)
            } else {
                let right = ends.len() - remaining;
                let best = (next..=right)
                    .min_by_key(|&k| ends[k].abs_diff(target))
                    .context("没有合适的句间切点")?;
                next = best + 1;
                ends[best]
            }
        };
        parts.push((last, cut, index));
        last = cut;
    }
    Ok(parts)
}

fn compose(r: &Episode, old: &Timeline, mut body: Clip, script_only: bool) -> Result<Timeline> {
    let count = old.clips.len();
    ensure!(
        r.intro <= count && r.outro <= count - r.intro,
        "片头和片尾不能重叠或超出上期主轨"
    );
    ensure!(!r.title.trim().is_empty(), "请为本期填写新标题");
    let mut t = seed::blank(
        r.title.trim().to_owned(),
        r.aspect.clone().unwrap_or_else(|| old.aspect.clone()),
    );
    if !r.reset_style {
        t.caption_style = old.caption_style;
        t.caption_style.hidden = false;
    }
    if !r.reset_terms {
        t.terms.clone_from(&old.terms);
    }
    // Declining a previously identified intro/outro should remove that
    // slot, not turn its duration and colour grade into a new body shot.
    let first = r.intro.max(
        old.clips
            .iter()
            .take_while(|c| c.bookend == Some(Bookend::Intro))
            .count(),
    );
    let tail = r.outro.max(
        old.clips
            .iter()
            .rev()
            .take_while(|c| c.bookend == Some(Bookend::Outro))
            .count(),
    );
    let source = old.clips.get(first..count - tail).unwrap_or_default();
    if let Some(srt) = &r.srt {
        t.clips.push(body);
        t.import_srt(srt)?;
        if script_only {
            let end = t.transcript().last().context("没有可用的字幕")?.end;
            t.clips[0].frames = end;
        }
        body = t.clips.pop().unwrap();
    }
    t.clips.push(body);
    if r.guide_overlays {
        let from = old.clips[..first].iter().map(|c| c.frames).sum();
        let span = source.iter().map(|c| c.frames).sum();
        guide_overlays(&mut t, old, from, span)?;
    }
    let parts = layout(&t, source, r.pacing)?;
    ensure!(
        parts.len() + r.intro + r.outro <= MAX_CLIPS,
        "加上片头尾后超过 120 段，请减少片头尾或改用连续口播"
    );
    let body = t.clips.pop().unwrap();
    t.clips.extend(
        old.clips[..r.intro]
            .iter()
            .map(|c| bookend(c, Bookend::Intro, r.bookend_audio)),
    );
    for (start, end, index) in parts {
        let mut shot = body.slice(start, end)?;
        if !r.reset_style
            && let Some(style) = source.get(index)
        {
            shot.look = style.look;
            shot.grade = style.grade;
            shot.fit = style.fit;
            shot.transition = style.transition;
            shot.transition_frames = style.transition_frames;
        }
        t.clips.push(shot);
    }
    t.clips.extend(
        old.clips[count - r.outro..]
            .iter()
            .map(|c| bookend(c, Bookend::Outro, r.bookend_audio)),
    );
    t.validate()?;
    Ok(t)
}

// A blank background is a normal, replaceable local still. Create it only
// after a valid recording or SRT has been checked and the user commits.
const BLANK: Uuid = Uuid::from_u128(0x7742c540_4564_4cc8_9ca1_411acda33f7d);

async fn source_cut(s: &AppState, src: &Origin) -> Result<Timeline> {
    Ok(if let Some(id) = src.export {
        let task = s
            .store
            .get(&id.to_string())
            .await
            .context("找不到这条成片任务")?;
        let snap = task.edit.context("这条成片没有时间线快照")?;
        ensure!(
            src.version.is_none()
                && src.id == snap.project_id
                && src.revision == snap.revision
                && task.file_path.is_some(),
            "成片与所选工程版本不符"
        );
        snap.timeline.validate()?;
        snap.timeline
    } else {
        let p = load(s, src.id, Some(src.revision)).await?;
        if let Some(rev) = src.version {
            let v = p
                .versions
                .into_iter()
                .find(|v| v.revision == rev)
                .context("找不到指定的上期版本")?;
            v.timeline.validate()?;
            v.timeline
        } else {
            p.timeline
        }
    })
}

async fn prepare(s: &AppState, ed: &Editor, r: &Episode) -> Result<(Project, Value)> {
    let previous = if let Some(src) = &r.source {
        source_cut(s, src).await?
    } else {
        seed::blank("新建".into(), "vertical".into())
    };
    ensure!(
        !matches!(r.video, Some(Media::Music(_))),
        "主画面需要视频或图片"
    );
    let visual = r.video.unwrap_or(Media::Material(BLANK));
    let placeholder = visual == Media::Material(BLANK);
    let asset = if placeholder {
        None
    } else {
        Some(ed.cache.resolve(s, visual).await?.asset)
    };
    let voice = if let Some(id) = r.narration {
        Some(ed.cache.resolve(s, Media::Music(id)).await?.asset)
    } else {
        None
    };
    let frames = voice.as_ref().or(asset.as_ref()).and_then(|v| v.frames);
    ensure!(
        frames.is_some() || r.srt.is_some(),
        "请选择本期口播视频、录音或 SRT"
    );
    let duration = frames.unwrap_or(LIMIT);
    ensure!((1..=LIMIT).contains(&duration), "本期素材需在 30 分钟内");
    if let Some(n) = asset.as_ref().and_then(|v| v.frames) {
        ensure!(
            n >= duration,
            "画面短于本期录音，请换用较长的视频、图片或纯色底"
        );
    }
    let mut body = Clip::new(visual, duration);
    body.mix = voice
        .as_ref()
        .or(asset.as_ref())
        .filter(|v| v.has_audio)
        .map(|v| Mix::Source {
            source: v.media,
            in_frame: 0,
        });
    if voice.is_some() {
        body.audio_role = "口播".into();
    }
    let has_voice = body.mix.is_some();
    if !has_voice {
        body.volume = 0;
    }
    let timeline = compose(r, &previous, body, frames.is_none())?;
    let offset = timeline.clips[..r.intro]
        .iter()
        .map(|c| c.frames)
        .sum::<u32>();
    let summary = json!({"frames":timeline.total(),"aspect":timeline.aspect,
        "clips":timeline.clips.iter().map(|c|json!({"frames":c.frames,"bookend":c.bookend,"look":c.look})).collect::<Vec<_>>(),
        "transcript":timeline.transcript(),"terms":timeline.terms,"placeholder":placeholder,
        "guides":timeline.clips.iter().map(|c|c.markers.len()).sum::<usize>(),
        "offset":offset,"audible":has_voice,"cleared_lines":previous.transcript().len(),
        "cleared_layers":previous.layers.len()});
    let mut p = Project::new(timeline);
    p.based_on.clone_from(&r.source);
    Ok((p, summary))
}

async fn create_episode(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(r): Json<Episode>,
) -> Answer {
    let (p, summary) = prepare(&s, &ed, &r).await?;
    if r.dry_run {
        // The scratch background need not exist to validate the old bookends.
        let mut check = p.timeline.clone();
        check.clips.retain(|c| c.media != Media::Material(BLANK));
        ed.cache.catalog(&s, &check).await?;
        return Ok(Json(summary));
    }
    if p.timeline
        .clips
        .iter()
        .any(|c| c.media == Media::Material(BLANK))
    {
        let _lock = ed.writes.lock().await;
        crate::materials::Pending::bundled_image(
            &s.config,
            BLANK,
            "纯色底 · 待配画面.png".into(),
            include_bytes!("../../../web/episode-background.png"),
        )
        .await
        .context("无法准备口播底图")
        .map_err(Error)?;
    }
    let c = ed.cache.catalog(&s, &p.timeline).await?;
    save(&s, &ed, &p, None).await?;
    Ok(Json(view(&p, &c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(frames: u32) -> Clip {
        Clip::new(Media::Material(Uuid::new_v4()), frames)
    }

    #[test]
    fn follow_never_drops_a_frame_or_splits_a_sentence() {
        let mut draft = seed::blank("正文".into(), "square".into());
        for frames in [1, 2, 3, 30, 173, LIMIT] {
            draft.clips = vec![clip(frames)];
            for old_count in [0, 1, 2, 10, MAX_CLIPS] {
                let mut old = vec![clip(1); old_count];
                if let Some(first) = old.first_mut() {
                    first.frames = LIMIT - old_count as u32;
                }
                let parts = layout(&draft, &old, Pacing::Follow).unwrap();
                assert_eq!(parts.len(), old_count.max(1).min(frames as usize));
                let mut cursor = 0;
                for (start, end, _) in parts {
                    assert_eq!(start, cursor);
                    assert!(start < end);
                    cursor = end;
                }
                assert_eq!(cursor, frames);
            }
        }
        draft.clips = vec![clip(300)];
        draft.import_srt("1\n00:00:00,000 --> 00:00:01,000\n一\n\n2\n00:00:02,000 --> 00:00:02,500\n二\n\n3\n00:00:04,000 --> 00:00:06,000\n三\n\n4\n00:00:08,000 --> 00:00:09,000\n四").unwrap();
        let parts = layout(&draft, &[clip(999), clip(1), clip(1)], Pacing::Follow).unwrap();
        assert_eq!(parts, [(0, 120, 0), (120, 240, 1), (240, 300, 2)]);
    }

    #[test]
    fn guides_are_opt_in_deduplicated_and_never_copy_evidence() {
        let mut old = seed::blank("上期".into(), "square".into());
        old.clips = vec![clip(30), clip(120), clip(30)];
        let media = Media::Task(Uuid::new_v4());
        for (at, hidden) in [
            (0, false),
            (31, false),
            (45, false),
            (99, true),
            (150, false),
        ] {
            old.layers.push(
                serde_json::from_value(json!({
                    "start":at, "frames":10, "hidden":hidden,
                    "content":{"kind":"overlay", "media":media, "width":95, "x":50, "y":50}
                }))
                .unwrap(),
            );
        }
        let mut req: Episode = serde_json::from_value(json!({
            "title":"本期", "intro":1, "outro":1,
            "srt":"1\n00:00:00,000 --> 00:00:01,000\n甲\n\n2\n00:00:01,000 --> 00:00:02,000\n乙"
        }))
        .unwrap();
        let body = clip(60);
        let plain = compose(&req, &old, body.clone(), false).unwrap();
        assert!(plain.clips.iter().all(|c| c.markers.is_empty()));
        req.guide_overlays = true;
        let guided = compose(&req, &old, body, false).unwrap();
        assert!(guided.layers.is_empty());
        assert_eq!(guided.clips[1].markers.len(), 1);
        assert_eq!(guided.clips[1].markers[0].at, 0);
        assert_eq!(guided.transcript()[0].start, 30);
        assert_eq!(guided.clips[1].media, plain.clips[1].media);
        assert!(!guided.clips.iter().any(|c| c.media == media));
    }
}
