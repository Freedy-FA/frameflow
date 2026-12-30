//! Text-first cleanup. Search is inexpensive and works without a speech
//! model. Only matching lines are ever decoded, at most once per request.
use super::*;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub start: u32,
    pub end: u32,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Scan {
    revision: u64,
    #[serde(default)]
    terms: Vec<String>,
    #[serde(default)]
    lines: Vec<usize>,
    fillers: Option<bool>,
    repeats: Option<bool>,
    #[serde(default)]
    align: bool,
    #[serde(default)]
    use_highlights: bool,
    language: Option<speech::Language>,
    #[serde(default)]
    ripple: bool,
}

#[derive(Serialize, Debug)]
struct Match {
    line: usize,
    from: usize,
    to: usize,
    kind: &'static str,
    text: String,
    start: Option<u32>,
    end: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

impl Match {
    fn cut(&self) -> Option<Cut> {
        Some(Cut {
            line: self.line,
            from: self.from,
            to: self.to,
            start: self.start?,
            end: self.end?,
        })
    }
}

const FILLERS: &[&str] = &[
    "嗯", "呃", "额", "呐", "唔", "um", "uh", "umm", "uhh", "erm",
];
fn sep(c: char) -> bool {
    c.is_whitespace() || "，、,。？！!?…；;：:.".contains(c)
}
fn latin(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '\'' || c == '’'
}
fn matches_at(text: &[char], at: usize, term: &[char]) -> bool {
    let end = at + term.len();
    end <= text.len()
        && !(at > 0 && latin(text[at]) && latin(text[at - 1]))
        && !(end < text.len() && latin(text[end - 1]) && latin(text[end]))
        && text[at..end]
            .iter()
            .zip(term)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

// Return the first copy, plus any separator between copies. Avoid lexical
// doubling such as 看看, digits and substrings of an English word.
fn repeat(text: &[char], at: usize) -> Option<usize> {
    let first = text[at];
    if !first.is_alphabetic() {
        return None;
    }
    for n in (2..=12.min((text.len() - at) / 2)).rev() {
        let part = &text[at..at + n];
        if !part.iter().all(|c| c.is_alphabetic()) || !matches_at(text, at, part) {
            continue;
        }
        let mut next = at + n;
        while next < text.len() && (text[next].is_whitespace() || "，、,".contains(text[next])) {
            next += 1;
        }
        if matches_at(text, next, part) {
            return Some(next);
        }
    }
    None
}

fn find(t: &Timeline, r: &Scan) -> Result<Vec<Match>> {
    let rows = t.transcript();
    ensure!(!rows.is_empty(), "请先识别语音或导入文字稿");
    ensure!(
        r.lines.len() <= 1500 && r.lines.iter().all(|&i| (1..=rows.len()).contains(&i)),
        "请检查勾选的句号"
    );
    ensure!(r.terms.len() <= 30, "最多查找 30 个词");
    let mut patterns = vec![];
    for term in &r.terms {
        let chars: Vec<_> = term.trim().chars().collect();
        ensure!(
            chars.len() <= 60 && chars.iter().any(|c| c.is_alphanumeric()),
            "每个词限 1–60 字，不能全是符号"
        );
        patterns.push((chars, "term"));
    }
    if r.fillers.unwrap_or(r.terms.is_empty()) {
        patterns.extend(FILLERS.iter().map(|s| (s.chars().collect(), "filler")));
    }
    let repeats = r.repeats.unwrap_or(r.terms.is_empty());
    ensure!(
        repeats || !patterns.is_empty(),
        "请选择查找类型或输入指定词"
    );
    patterns.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    let mut hits = vec![];
    for (i, row) in rows.iter().enumerate() {
        let line = i + 1;
        if !r.lines.is_empty() && !r.lines.contains(&line) {
            continue;
        }
        let text: Vec<_> = row.text.chars().collect();
        let mut from = 0;
        while from < text.len() {
            let found = patterns
                .iter()
                .find(|(p, k)| {
                    // 额 can be part of 余额, 金额 or 额外. Treat it as a
                    // hesitation only when it stands alone.
                    !(*k == "filler"
                        && text[from] == '额'
                        && (from > 0 && !sep(text[from - 1])
                            || from + 1 < text.len() && !sep(text[from + 1])))
                        && matches_at(&text, from, p)
                })
                .map(|(p, k)| (from + p.len(), *k))
                .or_else(|| {
                    if repeats {
                        repeat(&text, from).map(|end| (end, "repeat"))
                    } else {
                        None
                    }
                });
            let Some((mut to, kind)) = found else {
                from += 1;
                continue;
            };
            let whole = text[..from].iter().chain(&text[to..]).all(|&c| sep(c));
            if whole {
                from = 0;
                to = text.len();
            } else if from == 0 || sep(text[from - 1]) {
                while to < text.len() && (text[to].is_whitespace() || "，、,".contains(text[to]))
                {
                    to += 1;
                }
            }
            hits.push(Match {
                line,
                from,
                to,
                kind,
                text: text[from..to].iter().collect(),
                start: whole.then_some(row.start),
                end: whole.then_some(row.end),
                note: None,
            });
            ensure!(hits.len() <= 1500, "匹配超过 1500 处，请先勾选部分台词");
            from = to;
        }
    }
    Ok(hits)
}

async fn scan(s: &AppState, ed: &Editor, t: &Timeline, r: &Scan) -> Result<Vec<Match>> {
    let mut hits = find(t, r)?;
    if r.use_highlights {
        ensure!(!r.align, "请分别选择语音定位或使用已有高亮时间");
        let rows = t.transcript();
        for h in hits.iter_mut().filter(|m| m.start.is_none()) {
            let row = &rows[h.line - 1];
            if let Some((a, b)) = phrase::bounds(&row.words, row.text, h.from, h.to)
                && (a > row.start || b < row.end)
                && row
                    .words
                    .iter()
                    .filter(|w| a <= w.start && w.end <= b)
                    .all(|w| w.from >= h.from && w.to <= h.to)
            {
                h.start = Some(a);
                h.end = Some(b);
            } else {
                h.note = Some("高亮时间未单独覆盖这个词，请手动试听或使用本机定位".into());
            }
        }
    }
    if !r.align {
        return Ok(hits);
    }
    let lines = hits
        .chunk_by(|a, b| a.line == b.line)
        .filter(|v| v[0].start.is_none())
        .count();
    ensure!(
        lines <= 12,
        "一次最多定位 12 句，请传入 lines 分批处理，或在文字稿中选择「批量剪词」"
    );
    let rows = t.transcript();
    for group in hits.chunk_by_mut(|a, b| a.line == b.line) {
        if group[0].start.is_some() {
            continue;
        }
        let row = &rows[group[0].line - 1];
        let lang = r.language.unwrap_or_else(|| {
            if row.text.is_ascii() {
                speech::Language::En
            } else {
                speech::Language::Zh
            }
        });
        let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
        let words = phrase::locate(s, ed, t, row, lang).await;
        for h in group {
            match &words {
                Err(e) => h.note = Some(e.to_string()),
                Ok(ws) => match phrase::bounds(ws, row.text, h.from, h.to) {
                    Some((a, b)) if a > row.start || b < row.end => {
                        h.start = Some(a);
                        h.end = Some(b);
                    }
                    _ => h.note = Some("没有独立时间码，请试听并手动选择切点".into()),
                },
            }
        }
    }
    Ok(hits)
}

pub(super) async fn inspect(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Scan>,
) -> Answer {
    let p = load(&s, id, Some(r.revision)).await?;
    let hits = scan(&s, &ed, &p.timeline, &r).await?;
    let cuts: Vec<_> = hits.iter().filter_map(Match::cut).collect();
    let mut ops = vec![];
    let mut note = None;
    if !cuts.is_empty() {
        let op = Op::CutPhrases {
            cuts,
            ripple: r.ripple,
        };
        match p.timeline.apply(std::slice::from_ref(&op)) {
            Ok(t) if t.total() > 0 => ops.push(op),
            Ok(_) => note = Some("这组切点将清空主轨，请减少选区".to_owned()),
            Err(e) => note = Some(e.to_string()),
        }
    }
    load(&s, id, Some(r.revision)).await?;
    Ok(Json(
        json!({"project_id":id, "revision":r.revision,"matches":hits,
        "available":phrase::available(&s.config),"ops":ops,"note":note}),
    ))
}

pub(super) fn instruction(r: &assistant::Request) -> Result<Option<Scan>> {
    if r.model || r.broll.is_some() {
        return Ok(None);
    }
    let prompt = r.prompt.trim().trim_end_matches('。');
    let mut scan = Scan {
        align: true,
        ..Scan::default()
    };
    match prompt {
        "清理口头禅" | "批量剪词" => {}
        "清理重复词" => scan.fillers = Some(false),
        _ => {
            let Some(term) = prompt.strip_prefix("批量剪掉") else {
                return Ok(None);
            };
            let term = term
                .trim()
                .trim_matches(['「', '」', '“', '”', '"', '『', '』'])
                .trim();
            ensure!(!term.is_empty(), "请指定要查找的词");
            scan.terms.push(term.to_owned());
        }
    }
    Ok(Some(scan))
}

pub(super) async fn suggest(
    s: &AppState,
    ed: &Editor,
    t: &Timeline,
    r: Scan,
    ripple: bool,
) -> Result<(assistant::Proposal, Value)> {
    let hits = scan(s, ed, t, &r).await?;
    ensure!(!hits.is_empty(), "未找到匹配的字词，请检查文字稿");
    let cuts: Vec<_> = hits.iter().filter_map(Match::cut).collect();
    ensure!(
        !cuts.is_empty(),
        "找到 {} 处，缺少独立时间码。请在「文字稿 → 批量剪词」中试听并手动选择切点",
        hits.len()
    );
    ensure!(
        cuts.iter().map(|c| c.end - c.start).sum::<u32>() < t.total(),
        "这组切点将清空主轨，请在文字稿中选择部分台词"
    );
    let batch = json!({"results":hits,"available":phrase::available(&s.config),
        "params":{"terms":r.terms,"lines":[],"fillers":r.fillers.unwrap_or(r.terms.is_empty()),
        "repeats":r.repeats.unwrap_or(r.terms.is_empty())}});
    Ok((
        assistant::Proposal {
            summary: format!(
                "共找到 {} 处，可试剪 {} 处，跳过 {} 处未定位的字词。请逐处试听后再应用。",
                hits.len(),
                cuts.len(),
                hits.len() - cuts.len()
            ),
            ops: vec![Op::CutPhrases { cuts, ripple }],
        },
        batch,
    ))
}
