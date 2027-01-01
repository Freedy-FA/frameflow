//! Follow the original transcript through real, validated edits. Matching by
//! subtitle text alone would confuse repeated takes and corrected subtitles.
use super::*;
use std::collections::BTreeMap;

struct Trace {
    frames: u32,
    bounds: Vec<Interval>,
    sources: Vec<usize>,
}

fn bounds(t: &Timeline) -> Vec<Interval> {
    t.transcript()
        .iter()
        .map(|r| Interval {
            start: r.start,
            end: r.end,
        })
        .collect()
}

impl Trace {
    fn new(t: &Timeline) -> Self {
        let bounds = bounds(t);
        Self {
            frames: t.total(),
            sources: (1..=bounds.len()).collect(),
            bounds,
        }
    }

    // Map both endpoints through the same retained spans as the renderer.
    // Deleting an entire phrase may remove the caption but leave some audio.
    fn project(&self, ranges: &[Interval], after: &[Interval]) -> Option<Vec<usize>> {
        let spans = precision::retained(ranges, self.frames).ok()?;
        let source = |at: u32| {
            let i = spans
                .partition_point(|(_, dest)| *dest <= at)
                .checked_sub(1)?;
            let (span, dest) = spans[i];
            let frame = span.start + (at - dest);
            let line = self.bounds.partition_point(|r| r.end <= frame);
            (frame < span.end && self.bounds.get(line)?.start <= frame).then_some(line)
        };
        after
            .iter()
            .map(|r| {
                let from = source(r.start)?;
                let to = source(r.end - 1)?;
                (from == to).then_some(self.sources[from])
            })
            .collect()
    }

    fn step(mut self, op: &Op, result: &Timeline) -> Option<Self> {
        match op {
            Op::Title { .. }
            | Op::CaptionStyle { .. }
            | Op::Highlights { .. }
            | Op::Layer { .. }
            | Op::LayerControl { .. }
            | Op::LayerOrder { .. }
            | Op::LayerSplit { .. }
            | Op::LayerTrim { .. }
            | Op::Erase { .. }
            | Op::Canvas { .. }
            | Op::Mark { .. }
            | Op::Keyframe { .. }
            | Op::PasteKeys { .. }
            | Op::Glossary { .. }
            | Op::Copywriting { .. } => return Some(self),
            _ => {}
        }
        let after = bounds(result);
        match op {
            Op::Assemble { lines, .. } => {
                self.sources = lines.iter().map(|n| self.sources[n - 1]).collect();
            }
            Op::MoveLine { line, to_end, .. } => {
                let source = self.sources.remove(line - 1);
                if *to_end {
                    self.sources.push(source);
                } else {
                    self.sources.insert(0, source);
                }
            }
            Op::EditLine {
                line: Some(n),
                text,
                start: None,
                end: None,
            } => {
                if text.trim().is_empty() {
                    self.sources.remove(n - 1);
                }
            }
            Op::Excise { ranges, .. } => self.sources = self.project(ranges, &after)?,
            Op::CutRange { start, end } | Op::CutWords { start, end, .. } => {
                self.sources = self.project(
                    &[Interval {
                        start: *start,
                        end: *end,
                    }],
                    &after,
                )?;
            }
            Op::CutPhrases { cuts, .. } => {
                let ranges: Vec<_> = cuts
                    .iter()
                    .map(|c| Interval {
                        start: c.start,
                        end: c.end,
                    })
                    .collect();
                self.sources = self.project(&ranges, &after)?;
            }
            // A whole-clip caption can split into two rows. Only keep a
            // positional mapping if every original row survived exactly once.
            Op::Set {
                media: None,
                in_frame: None,
                caption: None,
                frames: None,
                ..
            }
            | Op::Split { .. }
            | Op::SliceAt { .. } => {}
            _ => return None,
        }
        if self.sources.len() != after.len() {
            return None;
        }
        self.frames = result.total();
        self.bounds = after;
        Some(self)
    }
}

#[derive(Serialize, Default)]
struct Pair {
    source: usize,
    occurrence: usize,
    a: Option<usize>,
    b: Option<usize>,
}

fn pair(a: &[usize], b: &[usize]) -> Vec<Pair> {
    let mut rows = BTreeMap::new();
    for (side, lines) in [a, b].into_iter().enumerate() {
        let mut counts = HashMap::new();
        for (i, &source) in lines.iter().enumerate() {
            let count = counts.entry(source).or_insert(0);
            *count += 1;
            let row = rows.entry((source, *count)).or_insert_with(|| Pair {
                source,
                occurrence: *count,
                ..Default::default()
            });
            if side == 0 {
                row.a = Some(i + 1);
            } else {
                row.b = Some(i + 1);
            }
        }
    }
    rows.into_values().collect()
}

async fn side(
    s: &AppState,
    ed: &Editor,
    p: &Project,
    trial: &Trial,
    track: bool,
) -> Result<(Value, Option<Trace>)> {
    trial.base.validate()?;
    let mut trace = track.then(|| Trace::new(&trial.base));
    let t = replay(&trial.base, &trial.ops, &trial.rounds, |op, next| {
        trace = trace.take().and_then(|prev| prev.step(op, next));
    })?;
    ensure!(t.total() > 0, "方案「{}」没有可播放的主轨", trial.name);
    let catalog = ed.cache.catalog(s, &t).await?;
    Ok((
        json!({"trial":trial.summary(p),"timeline":t,"frames":t.total(),
        "assets":media::assets(&catalog),"transcript":t.transcript()}),
        trace,
    ))
}

pub(super) async fn compare(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path((id, a, b)): Path<(Uuid, Uuid, Uuid)>,
) -> Answer {
    if a == b {
        return Err(Error(anyhow::anyhow!("请选择两个不同的试剪方案")));
    }
    let p = load(&s, id, None).await?;
    // A single read keeps both proposals from the same catalog snapshot.
    let trials = read(&s, id).await?;
    let find = |key| {
        trials
            .iter()
            .find(|t| t.id == key)
            .context("找不到试剪方案，请刷新列表")
    };
    let (left, right) = (find(a)?, find(b)?);
    let shared = left.base == right.base;
    let (left, ta) = side(&s, &ed, &p, left, shared).await?;
    let (right, tb) = side(&s, &ed, &p, right, shared).await?;
    let (alignment, rows) = match (ta, tb) {
        (Some(a), Some(b)) if a.sources.is_empty() && b.sources.is_empty() => {
            ("no_dialogue", vec![])
        }
        (Some(a), Some(b)) => ("source", pair(&a.sources, &b.sources)),
        _ if !shared => ("different_base", vec![]),
        _ => ("untracked", vec![]),
    };
    load(&s, id, Some(p.revision)).await?;
    Ok(Json(
        json!({"project_id":id,"revision":p.revision,"alignment":alignment,"rows":rows,"a":left,"b":right}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_pair_by_occurrence_without_losing_one_sided_lines() {
        let rows = pair(&[3, 1, 3, 3], &[2, 3, 3]);
        assert_eq!(
            rows.iter()
                .map(|r| (r.source, r.occurrence, r.a, r.b))
                .collect::<Vec<_>>(),
            [
                (1, 1, Some(2), None),
                (2, 1, None, Some(1)),
                (3, 1, Some(1), Some(2)),
                (3, 2, Some(3), Some(3)),
                (3, 3, Some(4), None)
            ]
        );
    }

    #[test]
    fn overlapping_ranges_and_missing_captions_use_original_frames() {
        let trace = Trace {
            frames: 90,
            sources: vec![3, 1, 2],
            bounds: vec![
                Interval { start: 0, end: 30 },
                Interval { start: 30, end: 60 },
                Interval { start: 60, end: 90 },
            ],
        };
        let cuts = [
            Interval { start: 35, end: 60 },
            Interval { start: 28, end: 48 },
        ];
        assert_eq!(
            trace.project(
                &cuts,
                &[
                    Interval { start: 0, end: 28 },
                    Interval { start: 28, end: 58 }
                ]
            ),
            Some(vec![3, 2])
        );
        assert_eq!(
            trace.project(&cuts, &[Interval { start: 28, end: 58 }]),
            Some(vec![2])
        );
        assert!(
            trace
                .project(&cuts, &[Interval { start: 27, end: 29 }])
                .is_none()
        );
    }
}
