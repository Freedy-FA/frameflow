//! Deterministic transcript requests. Resolve against the current draft and
//! return ordinary operations. No model, inference of speech or media writes.
use super::{
    captions::Line,
    grouping::{self, Options, SpeechCut, Unit},
    timeline::*,
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashSet;

fn term(value: &str) -> Result<String> {
    let value = value.trim();
    let quoted = [('「', '」'), ('“', '”'), ('『', '』'), ('"', '"')]
        .into_iter()
        .find_map(|(a, b)| value.strip_prefix(a)?.strip_suffix(b))
        .context("请用引号标明台词，如「灯塔」")?
        .trim();
    ensure!(
        !quoted.is_empty() && !quoted.contains(['「', '」', '“', '”', '『', '』', '"']),
        "请指定一个不为空的关键词"
    );
    Ok(quoted.to_lowercase())
}

fn matching(rows: &[Line<'_>], value: &str) -> Result<Vec<usize>> {
    let key = term(value)?;
    let found: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, l)| l.text.to_lowercase().contains(&key))
        .map(|(i, _)| i + 1)
        .collect();
    ensure!(!found.is_empty(), "文字稿中找不到「{key}」，请核对原文");
    Ok(found)
}

fn reference(raw: &str) -> &str {
    let s = raw.trim();
    let s = ["包含", "提到", "带有", "含有", "含"]
        .into_iter()
        .find_map(|prefix| s.strip_prefix(prefix))
        .unwrap_or(s);
    [
        "的那句话",
        "的那句",
        "的句子",
        "这句话",
        "那句话",
        "这句",
        "那句",
        "的句",
        "的话",
    ]
    .into_iter()
    .find_map(|suffix| s.strip_suffix(suffix))
    .unwrap_or(s)
}

// A bit per attainable frame count. Each newly reachable sum remembers just
// its last sentence. Descending updates ensure no sentence can be used twice.
// Prefer earlier candidates when several subsets fill the same duration.
fn fill(lengths: &[(usize, usize)], budget: usize) -> Vec<usize> {
    let mut reachable = vec![0u64; budget / 64 + 1];
    reachable[0] = 1;
    let mut parent = vec![None; budget + 1];
    let mut best = 0;
    for &(index, len) in lengths {
        if len == 0 || len > budget {
            continue;
        }
        let (offset, shift) = (len / 64, len % 64);
        for i in (offset..reachable.len()).rev() {
            let mut moved = reachable[i - offset] << shift;
            if shift != 0 && i > offset {
                moved |= reachable[i - offset - 1] >> (64 - shift);
            }
            let mut new = moved & !reachable[i];
            reachable[i] |= moved;
            while new != 0 {
                let sum = i * 64 + new.trailing_zeros() as usize;
                if sum > budget {
                    break;
                }
                parent[sum] = Some((index, sum - len));
                best = best.max(sum);
                new &= new - 1;
            }
        }
        if best == budget {
            break;
        }
    }
    let mut selected = Vec::new();
    while let Some((index, prev)) = parent[best] {
        selected.push(index);
        best = prev;
    }
    selected
}

// A continuous opening and ending need just one jump in the transcript.
// Accept at most one second (or 5% on shorter pieces) of unused time versus
// the best fit. Do not reintroduce fillers or drop required speech.
fn bookends(lengths: &[usize], required: &[bool], chosen: &mut [bool], budget: usize) -> bool {
    let total: usize = lengths.iter().sum();
    if total <= budget || lengths.len() < 3 {
        return false;
    }
    let best: usize = lengths
        .iter()
        .zip(chosen.iter())
        .filter_map(|(len, take)| take.then_some(*len))
        .sum();
    let slack = (budget / 20).min(FPS as usize);
    let (mut left, mut removed) = (1, 0);
    let mut gap = None;
    let mut most = 0;
    for right in 1..lengths.len() - 1 {
        if required[right] {
            left = right + 1;
            removed = 0;
            continue;
        }
        removed += lengths[right];
        while left <= right && total - removed + lengths[left] <= budget {
            removed -= lengths[left];
            left += 1;
        }
        let kept = total - removed;
        if kept <= budget && kept + slack >= best && kept > most {
            most = kept;
            gap = Some(left..=right);
        }
    }
    if let Some(gap) = gap {
        chosen.fill(true);
        chosen[gap].fill(false);
        return true;
    }
    false
}

fn compact(t: &Timeline, request: &str, ripple: bool, options: &Options) -> Result<(Op, String)> {
    let rows = t.transcript();
    ensure!(!rows.is_empty(), "请先识别主轨语音或导入 SRT");
    let (duration, rest) = request
        .split_once('秒')
        .context("请填写目标秒数，如「压缩到30秒」")?;
    let seconds: f64 = duration.trim().parse().context("请用数字填写秒数")?;
    ensure!((1.0..=1800.0).contains(&seconds), "目标需在 1–1800 秒之间");
    // An exact decimal boundary such as 4.1 * 30 can land one float below
    // the whole frame. Correct that single step before dropping partial frames.
    let budget = (seconds * f64::from(FPS)).next_up().floor() as usize;
    ensure!(budget < t.total() as usize, "当前片长已在目标内");
    let rest = rest
        .trim()
        .trim_start_matches("以内")
        .trim_start_matches(['，', ',', ' ']);
    let groups = options.resolve(t, &rows)?;
    let mut must_keep = options.must_keep.clone();
    for &n in &must_keep {
        idx(n, rows.len()).with_context(|| format!("必留第 {n} 行不存在"))?;
    }
    if !rest.is_empty() {
        let raw = rest
            .strip_prefix("必留")
            .or_else(|| rest.strip_prefix("保留"))
            .context("如需指定必留台词，请用「压缩到30秒，必留『灯塔』」")?;
        for part in raw.split('、') {
            let part = part.trim();
            if let Some(raw_number) = part
                .strip_prefix('第')
                .and_then(|s| s.strip_suffix(['行', '条', '句']))
            {
                let n = raw_number
                    .parse::<usize>()
                    .context("请用数字指定必留字幕行")?;
                idx(n, rows.len()).with_context(|| format!("必留第 {n} 行不存在"))?;
                must_keep.push(n);
                continue;
            }
            let key = term(part)?;
            let mut matched = false;
            for g in &groups {
                let text = g.iter().map(|n| rows[n - 1].text).collect::<String>();
                if text.to_lowercase().contains(&key) {
                    must_keep.push(
                        g.iter()
                            .copied()
                            .find(|n| rows[n - 1].text.to_lowercase().contains(&key))
                            .unwrap_or(g[0]),
                    );
                    matched = true;
                }
            }
            ensure!(matched, "文字稿中找不到「{key}」，请核对原文");
        }
    }
    must_keep.sort_unstable();
    must_keep.dedup();
    let length = |g: &[usize]| (rows[g[g.len() - 1] - 1].end - rows[g[0] - 1].start) as usize;
    let mut selected = vec![false; groups.len()];
    let mut required = 0;
    let mut mandatory = Vec::new();
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for (i, g) in groups.iter().enumerate() {
        let words = g
            .iter()
            .flat_map(|n| rows[n - 1].text.chars())
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>();
        let duplicate = !seen.insert(words.clone());
        if g.iter().any(|n| must_keep.binary_search(n).is_ok()) {
            mandatory.push(g.as_slice());
            selected[i] = true;
            required += length(g);
        } else if !duplicate
            && !matches!(
                words.as_str(),
                "" | "呃" | "嗯" | "啊" | "额" | "嗯嗯" | "uh" | "um"
            )
        {
            candidates.push((i, length(g)));
        }
    }
    grouping::check_budget(required as u32, budget as u32, &mandatory)?;
    let mandatory_count = mandatory.len();
    // With no sentence cues or joins, preserve the legacy best fit. The UI
    // posts its partition explicitly while the CLI can infer the same one.
    let grouped = options.unit == Unit::Speech
        && (groups.len() != rows.len() || grouping::terminal(rows[0].text));
    let all_usable = candidates.len() + mandatory_count == groups.len();
    let pinned = selected.clone();
    let mut remaining = budget - required;
    // Give the opening a chance before optimizing the remaining duration.
    // Explicit requirements always win, and the opening stays editable.
    if grouped
        && let Some(&(0, frames)) = candidates.first()
        && frames <= remaining
    {
        selected[0] = true;
        remaining -= frames;
        candidates.remove(0);
    }
    for i in fill(&candidates, remaining) {
        selected[i] = true;
    }
    let joined = grouped
        && all_usable
        && bookends(
            &groups.iter().map(|g| length(g)).collect::<Vec<_>>(),
            &pinned,
            &mut selected,
            budget,
        );
    let decision = if joined {
        "保留首尾，集中删去中间一段。"
    } else {
        ""
    };
    let kept = groups
        .iter()
        .zip(selected)
        .filter_map(|(g, keep)| keep.then_some(g))
        .collect::<Vec<_>>();
    if kept.is_empty() {
        if let Some(&(i, len)) = candidates.iter().min_by_key(|c| c.1) {
            grouping::check_budget(len as u32, budget as u32, &[&groups[i]])?;
        }
        bail!("目标内没有可用台词，请检查字幕或指定必留");
    }
    let frames: usize = kept.iter().map(|g| length(g)).sum();
    let lines: Vec<usize> = kept.iter().flat_map(|g| g.iter().copied()).collect();
    let unit = if options.unit == Unit::Lines {
        "字幕行"
    } else {
        "口播组"
    };
    let summary = format!(
        "{decision}按原序保留 {} / {} 个{unit}（{} 行字幕），其中必留 {mandatory_count} 个。共 {frames} 帧，上限 {budget} 帧。请试听剪口并核对上下文",
        kept.len(),
        groups.len(),
        lines.len()
    );
    // Even a track of singletons must retain its budget and any prompt pins
    // when the user edits or reopens the proposal.
    let speech = Some(SpeechCut {
        unit: options.unit,
        groups,
        must_keep,
        max_frames: budget as u32,
    });
    Ok((
        Op::Assemble {
            lines,
            speech,
            padding: 0,
            ripple,
        },
        summary,
    ))
}

pub(super) fn instruction(
    t: &Timeline,
    phrase: &str,
    ripple: bool,
    options: &Options,
) -> Result<Option<(Op, String)>> {
    if let Some(s) = phrase
        .strip_prefix("压缩到")
        .or_else(|| phrase.strip_prefix("精简到"))
        .or_else(|| phrase.strip_prefix("剪到"))
    {
        return compact(t, s, ripple, options).map(Some);
    }
    if let Some(rest) = phrase.strip_prefix('把') {
        let Some((subject, to_end)) = [
            ("放到开头", false),
            ("放到结尾", true),
            ("移到开头", false),
            ("移到结尾", true),
            ("放到片头", false),
            ("放到片尾", true),
        ]
        .into_iter()
        .find_map(|(tail, end)| rest.strip_suffix(tail).map(|s| (s.trim(), end))) else {
            return Ok(None);
        };
        let rows = t.transcript();
        let line = if let Some(number) = subject
            .strip_prefix('第')
            .and_then(|s| s.strip_suffix('句'))
        {
            number.parse::<usize>().context("请用数字指定台词序号")?
        } else {
            let matches = matching(&rows, reference(subject))?;
            if matches.len() != 1 {
                bail!(
                    "匹配到 {} 句，请用序号指定其中一句，如「把第{}句放到开头」",
                    matches.len(),
                    matches[0]
                );
            }
            matches[0]
        };
        let row = &rows[idx(line, rows.len()).context("找不到指定台词")?];
        let position = if to_end { "片尾" } else { "片头" };
        return Ok(Some((
            Op::MoveLine {
                line,
                to_end,
                ripple,
            },
            format!(
                "将第 {line} 句「{}」移到{position}，其余音画按原顺序保留",
                row.text
            ),
        )));
    }
    if let Some(rest) = phrase
        .strip_prefix("只保留")
        .or_else(|| phrase.strip_prefix("剪掉"))
    {
        if !["包含", "提到", "含有", "带有", "含"]
            .iter()
            .any(|s| rest.starts_with(s))
        {
            return Ok(None);
        }
        let rows = t.transcript();
        let lines = matching(&rows, reference(rest))?;
        let n = lines.len();
        if phrase.starts_with("只保留") {
            return Ok(Some((
                Op::Assemble {
                    speech: None,
                    lines,
                    padding: 0,
                    ripple,
                },
                format!("仅保留匹配的 {n} 句音画，按原顺序紧剪"),
            )));
        }
        let ranges = lines
            .iter()
            .map(|i| {
                let row = &rows[i - 1];
                Interval {
                    start: row.start,
                    end: row.end,
                }
            })
            .collect();
        return Ok(Some((
            Op::Excise { ranges, ripple },
            format!("剪掉匹配的 {n} 句音画，可逐句试听和取消"),
        )));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_a_single_join_only_when_it_fits_and_respects_pins() {
        let mut keep = [true, true, true, false];
        assert!(bookends(
            &[30, 31, 30, 30],
            &[true, false, true, false],
            &mut keep,
            91
        ));
        assert_eq!(keep, [true, false, true, true]);
        assert!(!bookends(
            &[30, 31, 30, 30],
            &[false, true, true, false],
            &mut keep,
            91
        ));
        assert!(!bookends(
            &[30, 60, 30, 30],
            &[false, false, true, false],
            &mut [true, true, true, false],
            120
        ));
    }

    #[test]
    fn whole_sentence_budget_matches_exhaustive_search_including_word_boundaries() {
        let lengths = [65, 1, 32, 64, 127, 96, 30, 30, 47, 3];
        let candidates = lengths.iter().copied().enumerate().collect::<Vec<_>>();
        let mut sums = vec![0];
        for n in lengths {
            sums.extend(sums.clone().into_iter().map(|v| v + n));
        }
        for cap in 0..=540 {
            let picked = fill(&candidates, cap);
            assert_eq!(picked.len(), picked.iter().collect::<HashSet<_>>().len());
            assert_eq!(
                picked.iter().map(|i| lengths[*i]).sum::<usize>(),
                *sums.iter().filter(|&&n| n <= cap).max().unwrap()
            );
        }
    }
}
