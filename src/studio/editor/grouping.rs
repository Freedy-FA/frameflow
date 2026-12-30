//! Speech groups are a partition of the *display* transcript. Never merge
//! caption text or renumber its words to express an editorial constraint.
use super::{captions::Line, timeline::*};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    Speech,
    Lines,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub unit: Unit,
    pub groups: Option<Vec<Vec<usize>>>,
    pub script_srt: Option<String>,
    pub atomic_groups: Vec<Vec<usize>>,
    pub must_keep: Vec<usize>,
}

/// Carried by the proposal and any saved trial. Re-validate when a client
/// checks/unchecks takes or sends the operation back to another revision.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeechCut {
    #[serde(default)]
    pub unit: Unit,
    pub groups: Vec<Vec<usize>>,
    pub must_keep: Vec<usize>,
    pub max_frames: u32,
}

fn partition(groups: &[Vec<usize>], count: usize) -> Result<()> {
    ensure!(
        groups.iter().all(|g| !g.is_empty()) && groups.iter().flatten().copied().eq(1..=count),
        "口播分组需按顺序覆盖第 1–{count} 行，每行恰好出现一次"
    );
    Ok(())
}

pub(super) fn terminal(text: &str) -> bool {
    text.trim_end_matches(['”', '」', '』', '’', '"', ')', '）', '】', ' '])
        .ends_with(['。', '？', '！', '…', '.', '?', '!', ';', '；'])
}

// Punctuation-poor ASR captions stay independent if the whole track
// lacks sentence boundaries. In punctuated transcripts, work backwards
// from sentence endings and cap inferred units at a short spoken phrase.
pub(super) fn suggested(rows: &[Line<'_>]) -> Vec<Vec<usize>> {
    let punctuated = rows.iter().any(|l| terminal(l.text));
    let mut groups = Vec::new();
    let mut end = rows.len();
    while end > 0 {
        let mut start = end - 1;
        while start > 0 {
            let prev = &rows[start - 1];
            let current = &rows[start];
            if current.start - prev.end >= 9 || rows[end - 1].end - prev.start > 6 * FPS {
                break;
            }
            // A brief standalone question followed immediately by an
            // unpunctuated response can be a single call-and-response.
            if terminal(prev.text) {
                if start + 1 == end
                    && prev.text.ends_with(['？', '?'])
                    && prev.end - prev.start <= FPS
                    && !terminal(current.text)
                {
                    start -= 1;
                }
                break;
            }
            let continuation = prev.text.ends_with(['，', ',', '、', '：', ':']);
            // A lead-in with its own comma often starts a new clause.
            if !continuation
                && !terminal(current.text)
                && current.text.contains(['，', ',', '：', ':'])
            {
                break;
            }
            if !continuation && (!punctuated || (end - start >= 2 && !terminal(rows[end - 1].text)))
            {
                break;
            }
            start -= 1;
        }
        groups.push((start + 1..=end).collect());
        end = start;
    }
    groups.reverse();
    groups
}

pub(super) fn script(t: &Timeline, srt: &str) -> Result<Vec<Vec<usize>>> {
    let mut reference = t.clone();
    reference.import_srt(srt)?;
    let rows = t.transcript();
    let mut next = 0;
    let mut groups = Vec::new();
    let normalize = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    for (i, sentence) in reference.transcript().iter().enumerate() {
        let first = next;
        while next < rows.len() && rows[next].end <= sentence.end {
            next += 1;
        }
        ensure!(
            next > first
                && rows[first].start == sentence.start
                && rows[next - 1].end == sentence.end
                && rows[first..next]
                    .iter()
                    .map(|l| normalize(l.text))
                    .collect::<String>()
                    == normalize(sentence.text),
            "原稿第 {} 句与显示字幕第 {} 行起的时间码或文字不符，请核对后再映射",
            i + 1,
            first + 1
        );
        groups.push((first + 1..=next).collect());
    }
    ensure!(
        next == rows.len(),
        "原稿未覆盖第 {} 行及之后的字幕",
        next + 1
    );
    Ok(groups)
}

impl Options {
    pub(super) fn references_rows(&self) -> bool {
        self.groups.is_some()
            || self.script_srt.is_some()
            || !self.atomic_groups.is_empty()
            || !self.must_keep.is_empty()
    }

    // The previous assembly has already been validated and applied. In a
    // second, tighter cut its retained rows now start at 1. Never reuse row
    // numbers after unrelated operations or with a replacement partition.
    pub(super) fn continue_from(&mut self, previous: &Op) {
        let Op::Assemble {
            lines,
            speech: Some(cut),
            ..
        } = previous
        else {
            return;
        };
        if self.unit != cut.unit || self.groups.is_some() || self.script_srt.is_some() {
            return;
        }
        if self.unit == Unit::Speech {
            let mut groups = Vec::new();
            for g in &cut.groups {
                if let Ok(first) = lines.binary_search(&g[0]) {
                    groups.push((first + 1..=first + g.len()).collect());
                }
            }
            self.groups = Some(groups);
        }
        self.must_keep.extend(
            cut.must_keep
                .iter()
                .filter_map(|n| lines.binary_search(n).ok().map(|i| i + 1)),
        );
    }

    pub(super) fn resolve(&self, t: &Timeline, rows: &[Line<'_>]) -> Result<Vec<Vec<usize>>> {
        ensure!(
            self.groups.is_none() || self.script_srt.is_none(),
            "原稿与自定义分组请只选一种"
        );
        if self.unit == Unit::Lines {
            ensure!(
                self.groups.is_none() && self.script_srt.is_none() && self.atomic_groups.is_empty(),
                "按字幕行剪时不能指定口播分组"
            );
            return Ok((1..=rows.len()).map(|n| vec![n]).collect());
        }
        let groups = match (&self.groups, &self.script_srt) {
            (Some(groups), _) => groups.clone(),
            (_, Some(srt)) => script(t, srt)?,
            _ => suggested(rows),
        };
        partition(&groups, rows.len())?;
        if self.atomic_groups.is_empty() {
            return Ok(groups);
        }
        // Joining a question and answer may bridge existing script groups.
        let mut ends = vec![false; rows.len()];
        for g in groups {
            ends[*g.last().unwrap() - 1] = true;
        }
        for lock in &self.atomic_groups {
            ensure!(
                lock.len() >= 2
                    && lock[0] >= 1
                    && *lock.last().unwrap() <= rows.len()
                    && lock.windows(2).all(|p| p[0].checked_add(1) == Some(p[1])),
                "一起剪的字幕需为至少两行连续的有效行号"
            );
            ends[lock[0] - 1..lock[lock.len() - 1] - 1].fill(false);
        }
        let mut start = 1;
        Ok(ends
            .into_iter()
            .enumerate()
            .filter_map(|(i, end)| {
                if !end {
                    return None;
                }
                let group = (start..=i + 1).collect();
                start = i + 2;
                Some(group)
            })
            .collect())
    }
}

pub(super) fn check_budget(required: u32, budget: u32, groups: &[&[usize]]) -> Result<()> {
    if required > budget {
        let delta = required - budget;
        let labels = groups
            .iter()
            .map(|g| {
                if g.len() == 1 {
                    g[0].to_string()
                } else {
                    format!("{}–{}", g[0], g[g.len() - 1])
                }
            })
            .collect::<Vec<_>>()
            .join("、");
        // Round *up* to a centisecond so pasting the new budget always works.
        anyhow::bail!(
            "第 {labels} 行共 {required} 帧，超过目标 {budget} 帧。至少增加 {delta} 帧（{:.2} 秒），将目标调至 {:.2} 秒，或减少所选内容",
            (delta * 100).div_ceil(FPS) as f64 / 100.,
            (required * 100).div_ceil(FPS) as f64 / 100.
        );
    }
    Ok(())
}

impl SpeechCut {
    pub(super) fn intervals(&self, rows: &[Line<'_>], lines: &[usize]) -> Result<Vec<Interval>> {
        partition(&self.groups, rows.len())?;
        ensure!(
            self.unit == Unit::Speech || self.groups.len() == rows.len(),
            "按字幕行剪时不能指定口播分组"
        );
        ensure!((1..=LIMIT).contains(&self.max_frames), "口播目标时长无效");
        ensure!(
            !lines.is_empty()
                && lines[0] >= 1
                && lines[lines.len() - 1] <= rows.len()
                && lines.windows(2).all(|w| w[0] < w[1]),
            "请按原序选择口播组"
        );
        ensure!(
            self.must_keep
                .iter()
                .all(|n| lines.binary_search(n).is_ok()),
            "不能取消必留台词"
        );
        let mut selected = Vec::new();
        let mut intervals = Vec::new();
        let mut frames = 0;
        for g in &self.groups {
            let count = g.iter().filter(|n| lines.binary_search(n).is_ok()).count();
            if count == 0 {
                continue;
            }
            let (a, b) = (g[0], g[g.len() - 1]);
            ensure!(count == g.len(), "第 {a}–{b} 行需一起保留或移除");
            let interval = Interval {
                start: rows[a - 1].start,
                end: rows[b - 1].end,
            };
            frames += interval.end - interval.start;
            intervals.push(interval);
            selected.push(g.as_slice());
        }
        check_budget(frames, self.max_frames, &selected)?;
        Ok(intervals)
    }
}
