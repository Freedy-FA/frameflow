//! Timed dialogue lives on the main clips. A subtitle may cross camera cuts.
//! Keep its fragments together for text editing while they remain contiguous.
use super::timeline::{Clip, FPS, Timeline};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_CUES: usize = 1500;

/// On a clip, frame offsets are clip-local. Transcript and edit operations
/// use absolute frames. Character bounds always refer to the full line.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub from: usize,
    pub to: usize,
    pub start: u32,
    pub end: u32,
}

impl Word {
    fn project(self, a: u32, b: u32) -> Option<Self> {
        let start = self.start.max(a);
        let end = self.end.min(b);
        (start < end).then(|| Self {
            start: start - a,
            end: end - a,
            ..self
        })
    }
}

fn validate_words(text: &str, start: u32, end: u32, words: &[Word]) -> Result<()> {
    if words.is_empty() {
        return Ok(());
    }
    let chars: Vec<_> = text.chars().collect();
    let mut at = start;
    for w in words {
        ensure!(
            at <= w.start && w.start < w.end && w.end <= end,
            "高亮时段必须在字幕内，按时间排列且不可重叠"
        );
        ensure!(
            w.from < w.to
                && w.to <= chars.len()
                && chars[w.from..w.to].iter().any(|c| !c.is_whitespace()),
            "请指定字幕中要高亮的字词"
        );
        at = w.end;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub group: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

#[derive(Debug, Serialize)]
pub struct Line<'a> {
    pub start: u32,
    pub end: u32,
    pub text: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
    #[serde(skip)]
    group: Option<u32>,
}

impl Line<'_> {
    // The media renderer collapses whitespace. Keep text selection and
    // project data in the original character coordinates nevertheless.
    pub(super) fn display_words(&self, display: &[char]) -> Vec<Word> {
        if self.words.is_empty() {
            return vec![];
        }
        let mut indices = display
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.is_whitespace());
        let positions: Vec<_> = self
            .text
            .chars()
            .map(|c| {
                if c.is_whitespace() {
                    None
                } else {
                    indices.next().map(|v| v.0)
                }
            })
            .collect();
        self.words
            .iter()
            .filter_map(|w| {
                let mut at = positions[w.from..w.to].iter().flatten();
                let from = *at.next()?;
                let to = *at.next_back().unwrap_or(&from) + 1;
                Some(Word { from, to, ..*w })
            })
            .collect()
    }
}

impl Clip {
    pub(super) fn retain_cues(&mut self, start: u32, end: u32) {
        self.cues.retain_mut(|cue| {
            cue.words = cue
                .words
                .iter()
                .filter_map(|w| w.project(start, end))
                .collect();
            cue.start = cue.start.saturating_sub(start);
            cue.end = cue.end.min(end).saturating_sub(start);
            cue.start < cue.end
        });
    }

    pub(super) fn retime_cues(&mut self, speed: u32) -> Result<()> {
        let scale = |frame| (frame * self.speed + speed / 2) / speed;
        for cue in &mut self.cues {
            cue.words.retain_mut(|w| {
                w.start = scale(w.start);
                w.end = scale(w.end);
                w.start < w.end
            });
            cue.start = scale(cue.start);
            cue.end = scale(cue.end);
            ensure!(
                cue.start < cue.end,
                "变速后字幕不足一帧，请先延长这句字幕或减小速度"
            );
        }
        Ok(())
    }
}

impl Timeline {
    pub(super) fn validate_captions(&self) -> Result<()> {
        let mut count = 0;
        let mut bytes = 0;
        for (i, c) in self.clips.iter().enumerate() {
            ensure!(
                c.cues.is_empty() || c.caption.is_empty(),
                "第 {} 段字幕重复",
                i + 1
            );
            let mut previous = 0;
            for cue in &c.cues {
                validate_words(&cue.text, cue.start, cue.end, &cue.words)?;
                count += 1;
                bytes += cue.text.len();
                ensure!(
                    count <= MAX_CUES && bytes <= 180_000,
                    "分句字幕最多 1500 段、180 KB"
                );
                ensure!(
                    previous <= cue.start
                        && cue.start < cue.end
                        && cue.end <= c.frames
                        && !cue.text.trim().is_empty()
                        && cue.text.chars().count() <= 240
                        && !cue.text.chars().any(char::is_control),
                    "第 {} 段分句字幕无效，请检查文字、重叠和时间范围",
                    i + 1
                );
                previous = cue.end;
            }
        }
        Ok(())
    }

    pub fn transcript(&self) -> Vec<Line<'_>> {
        let mut lines: Vec<Line<'_>> = vec![];
        let mut pos = 0;
        for c in &self.clips {
            if !c.caption.trim().is_empty() {
                lines.push(Line {
                    start: pos,
                    end: pos + c.frames,
                    text: &c.caption,
                    words: vec![],
                    group: None,
                });
            }
            for cue in &c.cues {
                if let Some(last) = lines.last_mut()
                    && last.group == Some(cue.group)
                    && last.end == pos + cue.start
                    && last.text == cue.text
                {
                    last.end = pos + cue.end;
                } else {
                    lines.push(Line {
                        start: pos + cue.start,
                        end: pos + cue.end,
                        text: &cue.text,
                        words: vec![],
                        group: Some(cue.group),
                    });
                }
                let line = lines.last_mut().unwrap();
                for w in &cue.words {
                    if let Some(last) = line.words.last_mut()
                        && last.end == pos + w.start
                        && last.from == w.from
                        && last.to == w.to
                    {
                        last.end = pos + w.end;
                    } else {
                        line.words.push(Word {
                            start: pos + w.start,
                            end: pos + w.end,
                            ..*w
                        });
                    }
                }
            }
            pos += c.frames;
        }
        lines
    }

    // Attach to existing shots without introducing new video/audio cuts.
    fn attach(&mut self, start: u32, end: u32, text: &str, group: u32) {
        let mut pos = 0;
        for c in &mut self.clips {
            if pos >= end {
                break;
            }
            if pos + c.frames > start {
                let local = start.saturating_sub(pos);
                let index = c.cues.partition_point(|cue| cue.start < local);
                c.cues.insert(
                    index,
                    Cue {
                        start: local,
                        end: (end - pos).min(c.frames),
                        text: text.to_owned(),
                        group,
                        words: vec![],
                    },
                );
            }
            pos += c.frames;
        }
    }

    pub(super) fn highlights(&mut self, line: usize, words: &[Word]) -> Result<()> {
        let lines = self.transcript();
        let row = &lines[super::timeline::idx(line, lines.len())?];
        let (start, end) = (row.start, row.end);
        validate_words(row.text, start, end, words)?;
        if row.group.is_none() {
            if words.is_empty() {
                return Ok(());
            }
            let text = row.text.to_owned();
            self.edit_line(Some(line), "", None, None)?;
            let group = self.free_caption_groups().next().context("字幕编号不足")?;
            self.attach(start, end, &text, group);
        }
        self.place_words(start, end, words);
        Ok(())
    }

    fn place_words(&mut self, start: u32, end: u32, words: &[Word]) {
        let mut pos = 0;
        for clip in &mut self.clips {
            if pos >= end {
                break;
            }
            for cue in &mut clip.cues {
                if pos + cue.start >= start && pos + cue.end <= end {
                    cue.words = words
                        .iter()
                        .filter_map(|w| w.project(pos, pos + clip.frames))
                        .collect();
                }
            }
            pos += clip.frames;
        }
    }

    pub(super) fn import_srt(&mut self, srt: &str) -> Result<()> {
        let total = self.total();
        ensure!(total > 0, "请先添加主轨片段");
        ensure!(srt.len() <= 512_000, "SRT 文件最大 512 KB");
        let normalized = srt
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut lines = normalized.lines().map(str::trim);
        let mut count = 0;
        let mut prev = 0;
        for c in &mut self.clips {
            c.caption.clear();
            c.cues.clear();
        }
        while let Some(mut row) = lines.next() {
            if row.is_empty() {
                continue;
            }
            count += 1;
            ensure!(count <= MAX_CUES, "SRT 最多 1500 句");
            if row.bytes().all(|b| b.is_ascii_digit()) {
                row = lines.next().context("SRT 末尾缺少时间码")?;
            }
            let (a, b) = row
                .split_once("-->")
                .with_context(|| format!("SRT 第 {count} 句缺少时间码"))?;
            let start = parse_time(a).with_context(|| format!("SRT 第 {count} 句开始时间无效"))?;
            let end = parse_time(b).with_context(|| format!("SRT 第 {count} 句结束时间无效"))?;
            ensure!(start >= prev, "SRT 第 {count} 句与前一句重叠或顺序错误");
            ensure!(
                start < end && end <= total,
                "SRT 第 {count} 句不足一帧或超出主轨"
            );
            let text = lines
                .by_ref()
                .take_while(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            ensure!(
                !text.split_once("-->").is_some_and(|(left, right)| left
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|v| parse_time(v).is_ok())
                    && right
                        .split_whitespace()
                        .next()
                        .is_some_and(|v| parse_time(v).is_ok())),
                "SRT 第 {count} 句后缺少空行"
            );
            ensure!(
                !text.is_empty() && text.chars().count() <= 240,
                "SRT 第 {count} 句需为 1–240 字"
            );
            self.attach(start, end, &text, count as u32);
            prev = end;
        }
        ensure!(count > 0, "SRT 没有字幕");
        Ok(())
    }

    pub(super) fn edit_line(
        &mut self,
        line: Option<usize>,
        text: &str,
        start: Option<u32>,
        end: Option<u32>,
    ) -> Result<()> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        ensure!(text.chars().count() <= 240, "字幕最多 240 字");
        let old = if let Some(n) = line {
            let index = n.checked_sub(1).context("字幕从第 1 句开始")?;
            let lines = self.transcript();
            let row = lines
                .get(index)
                .with_context(|| format!("第 {n} 句不存在"))?;
            Some((row.start, row.end))
        } else {
            ensure!(!text.is_empty(), "请输入字幕");
            None
        };
        let a = start.or(old.map(|v| v.0)).context("缺少开始时间")?;
        let b = end.or(old.map(|v| v.1)).context("缺少结束时间")?;
        ensure!(
            a < b && b <= self.total(),
            "字幕时间需在主轨内，至少保留一帧"
        );
        if let Some((first, last)) = old {
            let same = a == first && b == last;
            let mut pos = 0;
            for c in &mut self.clips {
                if pos < last && pos + c.frames > first {
                    if !c.caption.is_empty() {
                        c.caption = if same { text.clone() } else { String::new() };
                    }
                    c.cues.retain_mut(|cue| {
                        if pos + cue.end <= first || pos + cue.start >= last {
                            return true;
                        }
                        if !same || text.is_empty() {
                            return false;
                        }
                        if cue.text != text {
                            cue.words.clear();
                        }
                        cue.text = text.clone();
                        true
                    });
                }
                pos += c.frames;
            }
            if same || text.is_empty() {
                return Ok(());
            }
        }
        ensure!(
            self.transcript().iter().all(|l| l.end <= a || b <= l.start),
            "时间与已有字幕重叠，请调整起止时间"
        );
        let group = self.free_caption_groups().next().context("字幕编号不足")?;
        self.attach(a, b, &text, group);
        Ok(())
    }

    // Text offsets count Unicode scalar values, independently of the frame
    // chosen by ear. Never estimate word timestamps by character count.
    pub(super) fn split_line(&mut self, line: usize, at: u32, offset: usize) -> Result<()> {
        let lines = self.transcript();
        let row = &lines[super::timeline::idx(line, lines.len())?];
        ensure!(row.start < at && at < row.end, "播放头需在这句字幕内部");
        let byte = row
            .text
            .char_indices()
            .nth(offset)
            .context("请把光标放在两个字之间")?
            .0;
        let (left, right) = row.text.split_at(byte);
        let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let (left, right, start, end) = (normalize(left), normalize(right), row.start, row.end);
        ensure!(
            !left.is_empty() && !right.is_empty(),
            "分句前后都需保留文字"
        );
        let count = left.chars().count();
        let full = format!("{left} {right}");
        let words = row.display_words(&full.chars().collect::<Vec<_>>());
        let mut before = vec![];
        let mut after = vec![];
        for w in words {
            if w.from < count && w.start < at {
                before.push(Word {
                    to: w.to.min(count),
                    end: w.end.min(at),
                    ..w
                });
            }
            if w.to > count + 1 && w.end > at {
                after.push(Word {
                    from: w.from.saturating_sub(count + 1),
                    to: w.to - count - 1,
                    start: w.start.max(at),
                    ..w
                });
            }
        }
        self.edit_line(Some(line), &left, None, Some(at))?;
        self.edit_line(None, &right, Some(at), Some(end))?;
        self.place_words(start, at, &before);
        self.place_words(at, end, &after);
        Ok(())
    }

    /// Every offset in this batch refers to the unmodified transcript.
    /// Rewrite each caption once, then slice all tracks in one pass.
    pub(super) fn cut_phrases(&mut self, cuts: &[super::cleanup::Cut], ripple: bool) -> Result<()> {
        ensure!((1..=120).contains(&cuts.len()), "一次请选择 1–120 处字词");
        let mut ordered = cuts.to_vec();
        ordered.sort_by_key(|c| (c.line, c.from));
        let lines = self.transcript();
        let mut ranges = Vec::with_capacity(cuts.len());
        let mut edits = vec![];
        for group in ordered.chunk_by(|a, b| a.line == b.line) {
            let line = group[0].line;
            let row = &lines[super::timeline::idx(line, lines.len())?];
            let chars: Vec<_> = row.text.chars().collect();
            let mut kept = String::new();
            let (mut cursor, mut frame, mut removed) = (0, row.start, 0);
            for c in group {
                ensure!(
                    c.from < c.to
                        && c.to <= chars.len()
                        && chars[c.from..c.to].iter().any(|ch| !ch.is_whitespace()),
                    "请在第 {line} 句中选择有效字词"
                );
                ensure!(
                    c.start < c.end && c.start >= row.start && c.end <= row.end,
                    "切点必须在第 {line} 句内，至少剪掉一帧"
                );
                ensure!(
                    c.from >= cursor && c.start >= frame,
                    "第 {line} 句的选词或切点重叠、顺序不一致，请调整后重试"
                );
                kept.extend(&chars[cursor..c.from]);
                cursor = c.to;
                frame = c.end;
                removed += c.end - c.start;
                ranges.push(super::timeline::Interval {
                    start: c.start,
                    end: c.end,
                });
            }
            kept.extend(&chars[cursor..]);
            let rest = kept.split_whitespace().collect::<Vec<_>>().join(" ");
            ensure!(
                rest.is_empty() || removed < row.end - row.start,
                "请为第 {line} 句保留的文字留下对应的音画"
            );
            // Re-index surviving emphasis against the whitespace-normalized
            // line. Frame projection happens once, below, via excise.
            let mut map = vec![None; chars.len()];
            let mut next = rest
                .chars()
                .enumerate()
                .filter(|(_, ch)| !ch.is_whitespace());
            for (i, ch) in chars.iter().enumerate() {
                if !ch.is_whitespace() && !group.iter().any(|c| c.from <= i && i < c.to) {
                    map[i] = next.next().map(|v| v.0);
                }
            }
            let words: Vec<_> = row
                .words
                .iter()
                .filter_map(|w| {
                    if group.iter().any(|c| c.from < w.to && c.to > w.from) {
                        return None;
                    }
                    let mut kept = map[w.from..w.to].iter().flatten();
                    let from = *kept.next()?;
                    let to = *kept.next_back().unwrap_or(&from) + 1;
                    Some(Word { from, to, ..*w })
                })
                .collect();
            edits.push((line, row.start, row.end, rest, words));
        }
        // Work backwards: a vanished caption must not renumber a later one.
        // A whole-shot caption becomes a shared cue across all retained pieces.
        for (line, start, end, rest, words) in edits.into_iter().rev() {
            self.edit_line(Some(line), "", None, None)?;
            if !rest.is_empty() {
                let group = self.free_caption_groups().next().context("字幕编号不足")?;
                self.attach(start, end, &rest, group);
                self.place_words(start, end, &words);
            }
        }
        self.excise(&ranges, ripple)
    }

    pub(super) fn merge_lines(&mut self, line: usize) -> Result<()> {
        let lines = self.transcript();
        let a = &lines[super::timeline::idx(line, lines.len())?];
        let b = lines.get(line).context("已经是最后一句")?;
        let space = if a.text.ends_with(|c: char| c.is_ascii())
            && b.text.starts_with(|c: char| c.is_ascii_alphanumeric())
        {
            " "
        } else {
            ""
        };
        let (text, start, end) = (format!("{}{space}{}", a.text, b.text), a.start, b.end);
        let left = a
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .collect::<Vec<_>>();
        let right = b
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .collect::<Vec<_>>();
        let mut words = a.display_words(&left);
        let shift = left.len() + space.len();
        words.extend(b.display_words(&right).into_iter().map(|w| Word {
            from: w.from + shift,
            to: w.to + shift,
            ..w
        }));
        self.edit_line(Some(line + 1), "", None, None)?;
        self.edit_line(Some(line), &text, None, Some(end))?;
        self.place_words(start, end, &words);
        Ok(())
    }

    pub(super) fn free_caption_groups(&self) -> impl Iterator<Item = u32> + use<> {
        let used: HashSet<_> = self
            .clips
            .iter()
            .flat_map(|c| c.cues.iter().map(|v| v.group))
            .collect();
        (1..=u32::MAX).filter(move |k| !used.contains(k))
    }
}

fn parse_time(raw: &str) -> Result<u32> {
    let parse = |s: &str| -> Result<u32> {
        ensure!(
            s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit()),
            "时间码只能使用数字"
        );
        Ok(s.parse()?)
    };
    let (h, rest) = raw.trim().split_once(':').context("缺少小时")?;
    let (m, rest) = rest.split_once(':').context("缺少分钟")?;
    let (s, ms) = rest.split_once([',', '.']).context("缺少毫秒")?;
    ensure!(ms.len() == 3, "请使用三位毫秒");
    let (h, m, s, ms) = (parse(h)?, parse(m)?, parse(s)?, parse(ms)?);
    ensure!(h == 0 && m < 60 && s < 60, "超出时间范围");
    Ok((m * 60 + s) * FPS + (ms * FPS + 500) / 1000)
}
