//! A review describes a position on a particular cut. It survives deleting
//! that footage, but must not quietly point the editor at unrelated footage.
use super::{
    Answer, AppState, Editor, Interval, Media, Project, Timeline, captions::Line, inspection, load,
    save,
};
use anyhow::{Context, Result, ensure};
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const MAX_REVIEWS: usize = 100;

// Integer thousandths of the output canvas. A point has two zero extents.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Region {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    start: u32,
    end: u32,
    text: String,
    region: Option<Region>,
}

fn clean(text: &str) -> Result<String> {
    let text = text.trim();
    ensure!(
        (1..=500).contains(&text.chars().count())
            && !text.chars().any(|c| c.is_control() && c != '\n'),
        "批注或处理说明需为 1–500 字"
    );
    Ok(text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Span {
    media: Media,
    // Hundredths of a source frame preserve fractional speed changes.
    source: u64,
    speed: u32,
    frames: u32,
}

impl Note {
    fn validate(&mut self, timeline: &Timeline) -> Result<()> {
        ensure!(
            self.start < self.end && self.end <= timeline.total(),
            "批注区间须在当前时间线内"
        );
        self.text = clean(&self.text)?;
        if let Some(r) = self.region {
            ensure!(
                (r.width == 0) == (r.height == 0)
                    && u32::from(r.x) + u32::from(r.width) <= 1000
                    && u32::from(r.y) + u32::from(r.height) <= 1000,
                "批注位置须在画布内，点选时宽高均为 0，框选时宽高均为正数"
            );
        }
        Ok(())
    }

    fn spans(&self, timeline: &Timeline) -> Vec<Span> {
        source_spans(timeline, self.start, self.end)
    }
}

// Compare the entire covered source interval, not just the first frame.
// Splitting a continuous shot alone needn't invalidate a review.
fn source_spans(timeline: &Timeline, from: u32, until: u32) -> Vec<Span> {
    let mut spans: Vec<Span> = vec![];
    let mut base = 0;
    for clip in &timeline.clips {
        let next = base + clip.frames;
        let start = base.max(from);
        let end = next.min(until);
        if start < end {
            let source = u64::from(clip.in_frame) * 100 + u64::from((start - base) * clip.speed);
            if let Some(last) = spans.last_mut()
                && last.media == clip.media
                && last.speed == clip.speed
                && last.source + u64::from(last.frames * last.speed) == source
            {
                last.frames += end - start;
            } else {
                spans.push(Span {
                    media: clip.media,
                    source,
                    speed: clip.speed,
                    frames: end - start,
                });
            }
        }
        base = next;
        if base >= until {
            break;
        }
    }
    spans
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Review {
    id: Uuid,
    #[serde(default)]
    number: u32,
    request_version: u64,
    note: Note,
    aspect: String,
    spans: Vec<Span>,
    reply: Option<String>,
    resolved_revision: Option<u64>,
}

fn next_number(last: u32) -> Result<u32> {
    last.checked_add(1).context("工程批注编号已用尽")
}

// Older projects stored notes in creation order. Fill any gaps in memory
// before sorting or deleting. A read or a dry run never rewrites the file.
pub(super) fn prepare_numbers(p: &mut Project) -> Result<()> {
    let mut used = std::collections::HashSet::new();
    for row in &p.reviews {
        if row.number != 0 {
            ensure!(used.insert(row.number), "工程批注编号重复");
            p.review_sequence = p.review_sequence.max(row.number);
        }
    }
    for row in &mut p.reviews {
        if row.number == 0 {
            p.review_sequence = next_number(p.review_sequence)?;
            row.number = p.review_sequence;
        }
    }
    Ok(())
}

impl Review {
    fn new(
        id: Uuid,
        number: u32,
        request_version: u64,
        mut note: Note,
        timeline: &Timeline,
    ) -> Result<Self> {
        note.validate(timeline)?;
        Ok(Self {
            id,
            number,
            request_version,
            aspect: timeline.aspect.clone(),
            spans: note.spans(timeline),
            note,
            reply: None,
            resolved_revision: None,
        })
    }

    fn stale(&self, timeline: &Timeline) -> bool {
        self.aspect != timeline.aspect
            || self.note.end > timeline.total()
            || self.spans != self.note.spans(timeline)
    }

    // Find every exact occurrence, including repetitions. A hit only proposes
    // a new time: framing, captions and layers may have changed independently.
    fn source_matches(&self, t: &Timeline) -> Vec<Interval> {
        let mut matches = vec![];
        let Some(first) = self.spans.first() else {
            return matches;
        };
        if self.aspect != t.aspect {
            return matches;
        }
        let duration = self.note.end - self.note.start;
        let total = t.total();
        let mut base = 0;
        for clip in &t.clips {
            let origin = u64::from(clip.in_frame) * 100;
            let speed = u64::from(clip.speed);
            if clip.media == first.media
                && clip.speed == first.speed
                && let Some(delta) = first.source.checked_sub(origin)
                && delta < u64::from(clip.frames) * speed
                && delta.is_multiple_of(speed)
            {
                let start = base + (delta / speed) as u32;
                let end = start + duration;
                if end <= total && source_spans(t, start, end) == self.spans {
                    matches.push(Interval { start, end });
                }
            }
            base += clip.frames;
        }
        matches
    }

    fn pin(&self, t: &Timeline) -> Value {
        json!({"id":self.id, "number":self.number, "start":self.note.start, "end":self.note.end,
            "resolved":self.resolved_revision.is_some(), "stale":self.stale(t)})
    }

    fn samples(&self) -> Vec<u32> {
        let start = self.note.start;
        let last = self.note.end - 1;
        let mut samples = vec![start, start + (last - start) / 2, last];
        samples.dedup();
        samples
    }

    fn item(&self, t: &Timeline, lines: &[Line<'_>]) -> Value {
        let mut v = self.pin(t);
        v["request_version"] = json!(self.request_version);
        v["text"] = json!(self.note.text);
        v["region"] = json!(self.note.region);
        v["aspect"] = json!(self.aspect);
        v["reply"] = json!(self.reply);
        v["resolved_revision"] = json!(self.resolved_revision);
        if v["stale"] == true {
            v["source_matches"] = json!(self.source_matches(t));
        } else {
            let start = self.note.start;
            let frames = self.samples();
            let context = inspection::frame_context(t, lines, &frames);
            if let Some(first) = context.first() {
                for key in ["clip", "at", "camera"] {
                    v[key] = first[key].clone();
                }
            }
            v["sample_frames"] = json!(frames);
            v["frame_context"] = Value::Array(context);
            v["layers"] = json!(
                t.layers
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| !l.hidden && l.start <= start && start < l.start + l.frames)
                    .map(|(i, _)| i + 1)
                    .collect::<Vec<_>>()
            );
        }
        v
    }
}

pub(super) fn pins(p: &Project) -> Vec<Value> {
    p.reviews.iter().map(|r| r.pin(&p.timeline)).collect()
}

pub(super) fn pending(p: &Project) -> usize {
    p.reviews
        .iter()
        .filter(|r| r.resolved_revision.is_none())
        .count()
}

pub(super) fn page(
    p: &Project,
    lines: &[Line<'_>],
    id: Option<Uuid>,
    number: Option<u32>,
    query: &str,
    offset: usize,
    limit: usize,
) -> (usize, Vec<Value>) {
    let mut rows: Vec<_> = p
        .reviews
        .iter()
        .filter(|r| id.is_none_or(|id| id == r.id))
        .filter(|r| number.is_none_or(|n| n == r.number))
        .filter(|r| query.is_empty() || r.note.text.to_lowercase().contains(query))
        .collect();
    rows.sort_by_key(|r| (r.resolved_revision.is_some(), r.note.start));
    let total = rows.len();
    let items = rows
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|r| r.item(&p.timeline, lines))
        .collect();
    (total, items)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reference {
    id: Uuid,
    request_version: u64,
}

impl Reference {
    pub(super) fn inspect(
        &self,
        rows: &[Review],
        t: &Timeline,
    ) -> Result<(Vec<u32>, Option<Region>)> {
        let row = rows
            .iter()
            .find(|r| r.id == self.id)
            .context("找不到这条批注")?;
        row.check_version(self.request_version)?;
        ensure!(
            !row.stale(t),
            "当前画面与原批注位置不符，请重新定位后再抽帧"
        );
        Ok((row.samples(), row.note.region))
    }
}

impl Region {
    // Draw only on the first tile, after compositing. Give points and tiny
    // boxes a visible outline and keep it entirely inside that tile.
    pub(super) fn outline(self, size: (u32, u32)) -> String {
        let bounds = |pos: u16, extent: u16, pixels: u32| {
            let center = (2 * u32::from(pos) + u32::from(extent)) * pixels / 2000;
            let length = (u32::from(extent) * pixels)
                .div_ceil(1000)
                .clamp(14, pixels);
            (
                center.saturating_sub(length / 2).min(pixels - length),
                length,
            )
        };
        let (x, w) = bounds(self.x, self.width, size.0);
        let (y, h) = bounds(self.y, self.height, size.1);
        format!(
            ",drawbox=x={x}:y={y}:w={w}:h={h}:color=black:t=4,drawbox=x={x}:y={y}:w={w}:h={h}:color=0xDFFF63:t=2"
        )
    }
}

impl Review {
    fn check_version(&self, version: u64) -> Result<()> {
        if self.request_version != version {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "批注已变更，请重新读取批注并核对",
            )
            .into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    Add {
        note: Note,
    },
    Update {
        id: Uuid,
        request_version: u64,
        note: Note,
    },
    Progress {
        id: Uuid,
        request_version: u64,
        reply: String,
    },
    Resolve {
        id: Uuid,
        request_version: u64,
        reply: String,
        #[serde(default)]
        acknowledge_change: bool,
    },
    Reopen {
        id: Uuid,
        request_version: u64,
    },
    Delete {
        id: Uuid,
        request_version: u64,
    },
}

fn edit(p: &mut Project, edit: Edit) -> Result<Option<usize>> {
    let (id, version) = match &edit {
        Edit::Add { .. } => (Uuid::new_v4(), 0),
        Edit::Update {
            id,
            request_version,
            ..
        }
        | Edit::Progress {
            id,
            request_version,
            ..
        }
        | Edit::Resolve {
            id,
            request_version,
            ..
        }
        | Edit::Reopen {
            id,
            request_version,
        }
        | Edit::Delete {
            id,
            request_version,
        } => (*id, *request_version),
    };
    if let Edit::Add { note } = edit {
        ensure!(
            p.reviews.len() < MAX_REVIEWS,
            "每个工程最多 {MAX_REVIEWS} 条批注"
        );
        let number = next_number(p.review_sequence)?;
        p.reviews
            .push(Review::new(id, number, 1, note, &p.timeline)?);
        p.review_sequence = number;
        return Ok(Some(p.reviews.len() - 1));
    }
    let index = p
        .reviews
        .iter()
        .position(|r| r.id == id)
        .context("找不到这条批注")?;
    let row = &mut p.reviews[index];
    row.check_version(version)?;
    match edit {
        Edit::Update { note, .. } => {
            *row = Review::new(id, row.number, version + 1, note, &p.timeline)?;
        }
        Edit::Progress { reply, .. } => {
            ensure!(row.resolved_revision.is_none(), "请先重新打开这条批注");
            row.reply = Some(clean(&reply)?);
            row.request_version += 1;
        }
        Edit::Resolve {
            reply,
            acknowledge_change,
            ..
        } => {
            ensure!(row.resolved_revision.is_none(), "这条批注已处理");
            ensure!(
                acknowledge_change || !row.stale(&p.timeline),
                "画幅或对应素材已变化，请核对后重新定位，或确认已检查变化"
            );
            row.reply = Some(clean(&reply)?);
            row.resolved_revision = Some(p.revision);
            row.request_version += 1;
        }
        Edit::Reopen { .. } => {
            ensure!(row.resolved_revision.is_some(), "这条批注仍待处理");
            row.request_version += 1;
            row.resolved_revision = None;
            row.reply = None;
        }
        Edit::Delete { .. } => {
            p.reviews.remove(index);
            return Ok(None);
        }
        Edit::Add { .. } => unreachable!(),
    }
    Ok(Some(index))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    revision: u64,
    review: Edit,
    #[serde(default)]
    dry_run: bool,
}

pub(super) async fn write(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(change): Json<Change>,
) -> Answer {
    let mut p = load(&s, id, Some(change.revision)).await?;
    let index = edit(&mut p, change.review)?;
    if !change.dry_run {
        p.revision += 1;
        p.updated_at = chrono::Utc::now();
        save(&s, &ed, &p, Some(change.revision)).await?;
    }
    Ok(Json(
        json!({"id":id, "revision":p.revision,"dry_run":change.dry_run,
        "pending_reviews":pending(&p), "item":index.map(|i| p.reviews[i].item(&p.timeline, &p.timeline.transcript()))}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::editor::timeline::{CaptionStyle, Clip, Media, Op, Timeline};

    fn timeline() -> Timeline {
        Timeline {
            title: "批注测试".into(),
            description: String::new(),
            tags: vec![],
            aspect: "landscape".into(),
            clips: vec![Clip::new(Media::Task(Uuid::new_v4()), 120)],
            layers: vec![],
            caption_style: CaptionStyle::default(),
            terms: vec![],
        }
    }

    fn note() -> Note {
        Note {
            start: 10,
            end: 40,
            text: "标题在这里偏低".into(),
            region: Some(Region {
                x: 120,
                y: 220,
                width: 0,
                height: 0,
            }),
        }
    }

    #[test]
    fn old_reviews_get_stable_numbers_in_storage_order_even_after_deleting_all() {
        let mut p = Project::new(timeline());
        let add = || Edit::Add { note: note() };
        edit(&mut p, add()).unwrap();
        edit(&mut p, add()).unwrap();
        let mut legacy = json!(p);
        legacy.as_object_mut().unwrap().remove("review_sequence");
        for row in legacy["reviews"].as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("number");
        }
        let mut p: Project = serde_json::from_value(legacy).unwrap();
        prepare_numbers(&mut p).unwrap();
        assert_eq!(p.reviews[0].number, 1);
        assert_eq!(p.reviews[1].number, 2);
        let id = p.reviews[0].id;
        edit(
            &mut p,
            Edit::Update {
                id,
                request_version: 1,
                note: Note {
                    start: 20,
                    ..note()
                },
            },
        )
        .unwrap();
        let (_, items) = page(&p, &[], None, None, "", 0, 100);
        assert_eq!(items[0]["number"], 2);
        assert_eq!(items[1]["number"], 1);
        while let Some(row) = p.reviews.last() {
            let remove = Edit::Delete {
                id: row.id,
                request_version: row.request_version,
            };
            edit(&mut p, remove).unwrap();
        }
        let mut p: Project = serde_json::from_value(json!(p)).unwrap();
        prepare_numbers(&mut p).unwrap();
        assert!(
            edit(
                &mut p,
                Edit::Add {
                    note: Note {
                        start: 40,
                        ..note()
                    }
                }
            )
            .is_err()
        );
        edit(&mut p, add()).unwrap();
        assert_eq!(p.reviews[0].number, 3);
        assert_eq!(page(&p, &[], None, Some(2), "", 0, 20).0, 0);
    }

    #[test]
    fn numbers_never_wrap_or_silently_select_a_duplicate() {
        let mut p = Project::new(timeline());
        let add = || Edit::Add { note: note() };
        edit(&mut p, add()).unwrap();
        edit(&mut p, add()).unwrap();
        p.reviews[1].number = 1;
        assert!(prepare_numbers(&mut p).is_err());
        p.reviews[1].number = u32::MAX;
        prepare_numbers(&mut p).unwrap();
        assert!(edit(&mut p, add()).is_err());
        assert_eq!(p.reviews.len(), 2);
    }

    #[test]
    fn review_is_time_and_pixel_anchored() {
        let mut project = Project::new(timeline());
        let index = edit(&mut project, Edit::Add { note: note() })
            .unwrap()
            .unwrap();
        let item = project.reviews[index].item(&project.timeline, &project.timeline.transcript());
        assert_eq!(item["start"], 10);
        assert_eq!(item["end"], 40);
        assert_eq!(item["sample_frames"], json!([10, 24, 39]));
        assert_eq!(item["region"]["x"], 120);
        assert!(!item["stale"].as_bool().unwrap());
    }

    #[test]
    fn relocation_requires_the_entire_interval_and_lists_all_occurrences() {
        let mut original = timeline();
        original.clips[0].frames = 25;
        original
            .clips
            .push(Clip::new(Media::Task(Uuid::new_v4()), 20));
        let review = Review::new(Uuid::new_v4(), 1, 1, note(), &original).unwrap();
        // The first occurrence is split in the middle of the same source.
        let moved = original
            .apply(&[
                Op::Split { clip: 1, at: 12 },
                Op::Insert {
                    at: 1,
                    item: Clip::new(Media::Task(Uuid::new_v4()), 7),
                },
            ])
            .unwrap();
        let mut repeated = moved.clone();
        repeated.clips.extend(original.clips.clone());
        assert!(review.stale(&repeated));
        assert_eq!(
            review.source_matches(&repeated),
            [
                Interval { start: 17, end: 47 },
                Interval { start: 62, end: 92 }
            ]
        );
        let stale = review.item(&repeated, &[]);
        assert!(stale.get("frame_context").is_none() && stale.get("sample_frames").is_none());
        assert_eq!(stale["source_matches"].as_array().unwrap().len(), 2);
        // Matching the first half is insufficient, even if the length is unchanged.
        repeated.clips[3].in_frame += 1;
        repeated.clips.last_mut().unwrap().frames = 14;
        assert!(review.source_matches(&repeated).is_empty());
        let mut resized = moved;
        resized.aspect = "vertical".into();
        assert!(review.source_matches(&resized).is_empty());
    }

    #[test]
    fn relocation_does_not_round_speed_offsets_or_include_exclusive_ends() {
        let mut t = timeline();
        t.clips[0].speed = 75;
        let review = Review::new(Uuid::new_v4(), 1, 1, note(), &t).unwrap();
        // Source 7.50 is exactly 6 frames after source 3 at 75% speed.
        t.clips[0].in_frame = 3;
        assert_eq!(review.source_matches(&t), [Interval { start: 6, end: 36 }]);
        t.clips[0].in_frame = 4;
        assert!(review.source_matches(&t).is_empty());
        t.clips[0].in_frame = 0;
        t.clips[0].speed = 50;
        assert!(review.source_matches(&t).is_empty());
        let review = Review::new(Uuid::new_v4(), 1, 1, note(), &t).unwrap();
        let cut = t
            .apply(&[Op::Split { clip: 1, at: 10 }, Op::Duplicate { clip: 1 }])
            .unwrap();
        assert_eq!(
            review.source_matches(&cut),
            [Interval { start: 20, end: 50 }]
        );
        assert!(review.stale(&cut));
    }

    #[test]
    fn sampled_context_tracks_the_render_clock_without_loading_text_or_sound() {
        let mut t = timeline();
        let media = t.clips[0].media;
        t.clips[0].frames = 10;
        t.clips[0].caption = "private".into();
        let mut incoming = Clip::new(media, 8);
        incoming.transition = super::super::timeline::Transition::Wipe;
        incoming.caption = "private".into();
        t.clips.push(incoming);
        let title = json!({"kind":"text","text":"private","size":48,"x":0,"y":0});
        t.layers = serde_json::from_value(json!([
            {"start":0,"frames":18,"content":{"kind":"sound","media":media,"volume":50}},
            {"start":0,"frames":18,"content":title,"hidden":true},
            {"start":10,"frames":4,"content":title,"animation":{"enter":"fade","enter_frames":1}},
            {"start":0,"frames":18,"content":{"kind":"overlay","media":media,"x":0,"y":0,"width":10,"opacity":0}},
            {"start":9,"frames":3,"content":{"kind":"overlay","media":media,"x":0,"y":0,"width":10}}
        ])).unwrap();
        t.validate().unwrap();
        let rows = inspection::frame_context(&t, &t.transcript(), &[9, 10, 11, 13, 14]);
        assert_eq!(rows[0]["caption_line"], 1);
        assert_eq!(rows[1]["caption_line"], 2);
        assert_eq!(rows[1]["clip"], 2);
        assert_eq!(rows[1]["at"], 0);
        assert_eq!(
            rows[1]["transition"],
            json!({"kind":"wipe","from_clip":1,"frames":4})
        );
        assert_eq!(rows[1]["text_layers"], json!([]));
        assert_eq!(rows[2]["text_layers"], json!([3]));
        assert_eq!(rows[2]["overlay_layers"], json!([5]));
        assert_eq!(rows[3]["overlay_layers"], json!([]));
        assert!(rows[3].get("transition").is_some());
        assert!(rows[4].get("transition").is_none());
        assert_eq!(rows[4]["text_layers"], json!([]));
        assert!(!json!(rows).to_string().contains("private"));
        t.caption_style.hidden = true;
        let hidden = inspection::frame_context(&t, &t.transcript(), &[10]);
        assert!(hidden[0].get("caption_line").is_none());
    }

    #[test]
    fn splitting_a_continuous_shot_keeps_a_review_but_retiming_stales_it() {
        let mut project = Project::new(timeline());
        let index = edit(&mut project, Edit::Add { note: note() })
            .unwrap()
            .unwrap();
        let split = project
            .timeline
            .apply(&[Op::Split { clip: 1, at: 25 }])
            .unwrap();
        assert!(!project.reviews[index].stale(&split));
        let mut changed = split;
        changed.clips[1].in_frame += 1;
        assert!(project.reviews[index].stale(&changed));

        let mut retimed = project.timeline.clone();
        retimed.clips[0].speed = 200;
        assert!(project.reviews[index].stale(&retimed));
    }

    #[test]
    fn replies_advance_request_version_and_stale_resolve_requires_acknowledgement() {
        let mut project = Project::new(timeline());
        let index = edit(&mut project, Edit::Add { note: note() })
            .unwrap()
            .unwrap();
        let id = project.reviews[index].id;
        let version = project.reviews[index].request_version;
        edit(
            &mut project,
            Edit::Progress {
                id,
                request_version: version,
                reply: "已定位".into(),
            },
        )
        .unwrap();
        assert_eq!(project.reviews[index].request_version, version + 1);
        assert!(
            edit(
                &mut project,
                Edit::Progress {
                    id,
                    request_version: version,
                    reply: "旧回复".into(),
                },
            )
            .is_err()
        );

        project.timeline.clips[0].speed = 200;
        let current = project.reviews[index].request_version;
        assert!(
            edit(
                &mut project,
                Edit::Resolve {
                    id,
                    request_version: current,
                    reply: "已处理".into(),
                    acknowledge_change: false,
                },
            )
            .is_err()
        );
        edit(
            &mut project,
            Edit::Resolve {
                id,
                request_version: current,
                reply: "已重新核对".into(),
                acknowledge_change: true,
            },
        )
        .unwrap();
        assert!(project.reviews[index].resolved_revision.is_some());
        assert_eq!(project.reviews[index].request_version, current + 1);
    }
}
