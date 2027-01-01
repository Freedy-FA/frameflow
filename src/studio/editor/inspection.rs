//! Small, revision-pinned reads for editors that don't need the full snapshot.
use super::{
    Answer, AppState, Catalog, Content, Editor, FPS, Op, Project, Timeline, captions::Line, load,
    media, reviews,
};
use anyhow::{Context, Result, ensure};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) fn samples(mut frames: Vec<u32>, total: u32, video: bool) -> Result<Vec<u32>> {
    ensure!(video && total > 0, "抽帧需要非空的视频预览");
    if frames.is_empty() {
        frames = vec![0, total / 2, total - 1];
        frames.dedup();
    }
    ensure!(
        frames.len() <= 6
            && frames.windows(2).all(|w| w[0] < w[1])
            && frames.iter().all(|&f| f < total),
        "sample_frames 须为递增且不重复的 0–{} 帧，最多 6 帧",
        total - 1
    );
    Ok(frames)
}

// Match the order of the contact sheet. Indices are edit addresses on this
// cut, not object identities or a guess at which layer the reviewer meant.
pub(super) fn frame_context(t: &Timeline, lines: &[Line<'_>], frames: &[u32]) -> Vec<Value> {
    let mut context = Vec::with_capacity(frames.len());
    let mut base = 0;
    for (index, clip) in t.clips.iter().enumerate() {
        let end = base + clip.frames;
        for &frame in frames.iter().filter(|&&f| (base..end).contains(&f)) {
            let at = frame - base;
            let mut text = vec![];
            let mut overlays = vec![];
            for (i, layer) in t.layers.iter().enumerate() {
                if layer.hidden || !(layer.start..layer.start + layer.frames).contains(&frame) {
                    continue;
                }
                let local = frame - layer.start;
                if layer
                    .animation
                    .is_some_and(|a| a.pose(layer.frames, local).alpha == 0.)
                {
                    continue;
                }
                match layer.content {
                    Content::Text { .. } => text.push(i + 1),
                    Content::Overlay { opacity, .. } if opacity > 0 => overlays.push(i + 1),
                    _ => {}
                }
            }
            let mut row = json!({"frame":frame, "clip":index+1, "at":at,
                "camera":clip.camera_at(at), "text_layers":text, "overlay_layers":overlays});
            let line = lines.partition_point(|l| l.end <= frame);
            if !t.caption_style.hidden && lines.get(line).is_some_and(|l| l.start <= frame) {
                row["caption_line"] = json!(line + 1);
            }
            if let Some((_, duration)) = clip.incoming_transition(index)
                && at < duration
            {
                row["transition"] =
                    json!({"from_clip":index, "kind":clip.transition, "frames":duration});
            }
            context.push(row);
        }
        base = end;
    }
    context
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum View {
    Full,
    Summary,
    Transcript,
    Clips,
    Layers,
    Reviews,
    Versions,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    pub revision: Option<u64>,
    pub saved_revision: Option<u64>,
    view: Option<View>,
    review_id: Option<Uuid>,
    review_number: Option<u32>,
    query: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    ops: Vec<Op>,
}

pub(super) fn dry_run(p: &Project, catalog: &Catalog, revision: u64) -> Value {
    json!({"dry_run":true, "id":p.id, "revision":revision, "timeline":p.timeline,
        "frames":p.timeline.total(), "assets":media::assets(catalog), "transcript":p.timeline.transcript()})
}

// A separate read-only route keeps even a malformed inspection away from
// commit. Apply to a private copy so line numbers match the next edit round.
pub(super) async fn proposed(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Query(options): Query<Options>,
    Json(draft): Json<Draft>,
) -> Answer {
    if options.saved_revision.is_some() {
        return Err(super::Error(anyhow::anyhow!("试剪查询不能指定命名版本")));
    }
    let revision = options.revision.context("试剪查询需要工程版本 revision")?;
    let mut p = load(&s, id, Some(revision)).await?;
    p.timeline = p.timeline.apply(&draft.ops)?;
    let catalog = ed.cache.catalog(&s, &p.timeline).await?;
    let result = options
        .inspect(&p, Some(revision))?
        .unwrap_or_else(|| dry_run(&p, &catalog, revision));
    Ok(Json(result))
}

fn overview(p: &Project, lines: usize, dry_run_base: Option<u64>) -> Value {
    let t = &p.timeline;
    json!({
        "id":p.id, "revision":dry_run_base.unwrap_or(p.revision), "dry_run":dry_run_base.is_some(),
        "title":t.title, "aspect":t.aspect, "fps":FPS, "frames":t.total(),
        "clip_count":t.clips.len(), "layer_count":t.layers.len(), "line_count":lines,
        "pending_reviews":reviews::pending(p),
    })
}

pub(super) fn summary(p: &Project, dry_run_base: Option<u64>) -> Value {
    overview(p, p.timeline.transcript().len(), dry_run_base)
}

pub(super) fn versions(p: &Project) -> impl Iterator<Item = Value> + '_ {
    p.versions.iter().rev().map(|v| {
        json!({
            "revision":v.revision, "name":v.name, "created_at":v.created_at,
            "frames":v.timeline.total(), "count":v.timeline.clips.len(), "aspect":v.timeline.aspect,
            "current":v.timeline == p.timeline,
        })
    })
}

// Compare positions, not identities. An insert or a reorder may shift all
// subsequent indices. Report the first differing position to start reading.
fn comparison(saved: &Timeline, current: &Timeline) -> Value {
    fn first<T>(a: &[T], b: &[T], equal: impl Fn(&T, &T) -> bool) -> Option<usize> {
        a.iter()
            .zip(b)
            .position(|(l, r)| !equal(l, r))
            .map(|i| i + 1)
            .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len()) + 1))
    }
    let clip = first(&saved.clips, &current.clips, PartialEq::eq);
    let layer = first(&saved.layers, &current.layers, PartialEq::eq);
    let line = first(&saved.transcript(), &current.transcript(), |l, r| {
        l.start == r.start && l.end == r.end && l.text == r.text && l.words == r.words
    });
    let fields = [
        ("title", saved.title != current.title),
        ("description", saved.description != current.description),
        ("tags", saved.tags != current.tags),
        ("aspect", saved.aspect != current.aspect),
        ("clips", clip.is_some()),
        ("layers", layer.is_some()),
        (
            "caption_style",
            saved.caption_style != current.caption_style,
        ),
        ("terms", saved.terms != current.terms),
    ];
    json!({
        "changed_fields":fields.into_iter().filter_map(|(name, changed)| changed.then_some(name)).collect::<Vec<_>>(),
        "frame_delta":i64::from(saved.total()) - i64::from(current.total()),
        "first_clip":clip, "first_layer":layer, "first_line":line,
    })
}

impl Options {
    fn selected_view(&self, draft: bool) -> View {
        self.view.unwrap_or(
            if self.review_id.is_some() || self.review_number.is_some() {
                View::Reviews
            } else if self.limit.is_some() || self.offset.is_some() || self.query.is_some() {
                View::Transcript
            } else if draft {
                View::Summary
            } else {
                View::Full
            },
        )
    }

    pub(super) async fn named_cut(
        self,
        s: &AppState,
        ed: &Editor,
        mut p: Project,
        saved: u64,
    ) -> Answer {
        let revision = self.revision.context("核对命名版本需要当前工程 revision")?;
        let cut = p.saved_cut(saved)?.timeline.clone();
        let current = std::mem::replace(&mut p.timeline, cut);
        // Only the summary compares against the live cut. Pages and the full
        // snapshot never include today's notes or the contents of other cuts.
        let compare = self.selected_view(true) == View::Summary;
        let mut result = match self.inspect(&p, Some(revision))? {
            Some(page) => page,
            None => {
                let c = ed.cache.catalog(s, &p.timeline).await?;
                dry_run(&p, &c, revision)
            }
        };
        if let Some(fields) = result.as_object_mut() {
            fields.remove("pending_reviews");
        }
        result["saved_revision"] = json!(saved);
        if compare {
            result["vs_current"] = comparison(&p.timeline, &current);
        }
        Ok(Json(result))
    }

    pub(super) fn inspect(self, p: &Project, dry_run_base: Option<u64>) -> Result<Option<Value>> {
        let paging = self.limit.is_some() || self.offset.is_some();
        let view = self.selected_view(dry_run_base.is_some());
        ensure!(
            matches!(view, View::Transcript | View::Reviews) || self.query.is_none(),
            "query 仅用于 transcript 文字稿或 reviews 批注"
        );
        ensure!(
            view == View::Reviews || (self.review_id.is_none() && self.review_number.is_none()),
            "review_id 和 review_number 仅用于 reviews 批注"
        );
        ensure!(
            self.review_number
                .is_none_or(|n| n > 0 && self.review_id.is_none()),
            "批注短编号从 1 开始，请勿同时传 review_id 和 review_number"
        );
        ensure!(
            !matches!(view, View::Versions | View::Reviews) || self.saved_revision.is_none(),
            "命名版本只保存剪辑，不包含批注或版本历史"
        );
        ensure!(
            view != View::Versions || dry_run_base.is_none(),
            "请从当前工程查询命名版本列表"
        );
        if matches!(view, View::Full | View::Summary) {
            ensure!(
                !paging,
                "请对 transcript、clips、layers、reviews 或 versions 使用分页参数"
            );
            return Ok((view == View::Summary).then(|| summary(p, dry_run_base)));
        }

        let limit = self.limit.unwrap_or(20);
        ensure!((1..=100).contains(&limit), "limit 必须在 1–100 之间");
        let offset = self.offset.unwrap_or_default();
        let t = &p.timeline;
        let lines = t.transcript();
        let mut result = overview(p, lines.len(), dry_run_base);
        let mut total = 0;
        let mut items = Vec::new();
        // Count every match, but only materialize the requested page.
        let mut on_page = || {
            let include = total >= offset && total - offset < limit;
            total += 1;
            include
        };
        match view {
            View::Versions => {
                total = p.versions.len();
                items = versions(p).skip(offset).take(limit).collect();
            }
            View::Reviews => {
                let query = self.query.unwrap_or_default().trim().to_lowercase();
                (total, items) = reviews::page(
                    p,
                    &lines,
                    self.review_id,
                    self.review_number,
                    &query,
                    offset,
                    limit,
                );
            }
            View::Transcript => {
                let query = self.query.unwrap_or_default().trim().to_lowercase();
                // Keep original line numbers after both filtering and paging.
                for (i, row) in lines.iter().enumerate() {
                    if (query.is_empty() || row.text.to_lowercase().contains(&query)) && on_page() {
                        let mut line = serde_json::to_value(row)?;
                        line["line"] = json!(i + 1);
                        items.push(line);
                    }
                }
            }
            View::Clips => {
                let mut start = 0;
                for (i, c) in t.clips.iter().enumerate() {
                    let end = start + c.frames;
                    if on_page() {
                        // Keep framing and mix settings visible without repeating the
                        // entire transcript (a single clip can contain every cue).
                        let mut item = json!({"clip":i+1,"start":start,"end":end,"media":c.media,
                            "in_frame":c.in_frame,"frames":c.frames,"speed":c.speed,"volume":c.volume,
                            "transition":c.transition,"transition_frames":c.transition_frames,
                            "look":c.look,"mirror":c.mirror,"fit":c.fit,"grade":c.grade,
                            "zoom":c.zoom,"x":c.x,"y":c.y,"motion":c.motion,
                            "fade_in":c.fade_in,"fade_out":c.fade_out});
                        if !c.keys.is_empty() {
                            item["keys"] = json!(c.keys);
                        }
                        if let Some(mix) = &c.mix {
                            item["mix"] = json!(mix);
                        }
                        if !c.audio_role.is_empty() {
                            item["audio_role"] = json!(c.audio_role);
                        }
                        items.push(item);
                    }
                    start = end;
                }
            }
            View::Layers => {
                for (i, layer) in t.layers.iter().enumerate() {
                    if on_page() {
                        items.push(json!({"index":i+1,"item":layer}));
                    }
                }
            }
            View::Full | View::Summary => unreachable!(),
        }
        let next = offset + items.len();
        result["total"] = json!(total);
        result["offset"] = json!(offset);
        result["next_offset"] = json!((next < total).then_some(next));
        result["items"] = Value::Array(items);
        Ok(Some(result))
    }
}
