//! Inspect a single line without changing the project. The same dry main mix
//! used for transcription supplies both the waveform and the audition audio.
use super::captions::Word;
use super::*;
use crate::config::Config;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{io::SeekFrom, path::Path as FsPath};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    process::Command,
};

const STRIDE: usize = 48000 / FPS as usize * 4;

pub(super) async fn highlights(
    s: &AppState,
    ed: &Editor,
    t: &Timeline,
    prefix: &str,
) -> Result<assistant::Proposal> {
    let clear = prefix.ends_with("清除");
    let prefix = prefix.strip_suffix("清除").unwrap_or(prefix);
    let rows = t.transcript();
    ensure!(!rows.is_empty(), "请先识别语音或导入文字稿");
    let lines = if prefix.is_empty() || prefix == "全片" {
        (1..=rows.len()).collect::<Vec<_>>()
    } else {
        let numbers = prefix
            .strip_prefix('第')
            .and_then(|p| p.strip_suffix('句'))
            .context("请指定句号，例如「第1、3句逐词高亮」")?;
        let mut chosen = vec![];
        for number in numbers.split(['、', ',', '，']) {
            let line = number.trim().parse::<usize>().context("请用数字填写句号")?;
            idx(line, rows.len())?;
            if !chosen.contains(&line) {
                chosen.push(line);
            }
        }
        chosen
    };
    ensure!(
        lines.len() <= if clear { 120 } else { 12 },
        "请分批指定句号，或在「文字稿 → 字幕样式」中处理"
    );
    let mut ops = vec![];
    let mut skipped = vec![];
    for line in lines {
        let row = &rows[line - 1];
        let words = if clear {
            if row.words.is_empty() {
                continue;
            }
            vec![]
        } else {
            let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
            let lang = if row.text.is_ascii() {
                speech::Language::En
            } else {
                speech::Language::Zh
            };
            match locate(s, ed, t, row, lang).await {
                Ok(words) => words,
                Err(e) => {
                    skipped.push(e);
                    continue;
                }
            }
        };
        ops.push(Op::Highlights { line, words });
    }
    if ops.is_empty()
        && let Some(error) = skipped.pop()
    {
        return Err(error);
    }
    ensure!(!ops.is_empty(), "所选字幕还没有逐词高亮");
    let summary = if clear {
        format!("清除 {} 句高亮，保留字幕。", ops.len())
    } else {
        format!(
            "为 {} 句添加逐词高亮，跳过 {} 句未定位的字幕。",
            ops.len(),
            skipped.len()
        )
    };
    Ok(assistant::Proposal { summary, ops })
}

pub(super) fn instruction(r: &assistant::Request) -> Result<Option<(usize, &str)>> {
    if r.model || r.broll.is_some() {
        return Ok(None);
    }
    let Some((line, target)) = r
        .prompt
        .trim()
        .trim_end_matches('。')
        .strip_prefix("剪掉第")
        .and_then(|v| v.split_once("句里的"))
    else {
        return Ok(None);
    };
    let target = target.trim();
    let target = target
        .strip_prefix('「')
        .and_then(|s| s.strip_suffix('」'))
        .or_else(|| target.strip_prefix('『').and_then(|s| s.strip_suffix('』')))
        .or_else(|| target.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
        .or_else(|| target.strip_prefix('“').and_then(|s| s.strip_suffix('”')))
        .unwrap_or(target)
        .trim();
    ensure!(
        !target.is_empty() && target.chars().count() <= 240,
        "请指定要剪掉的字词"
    );
    Ok(Some((
        line.trim().parse().context("请用数字指定字幕，例如第2句")?,
        target,
    )))
}

pub(super) async fn suggest(
    s: &AppState,
    ed: &Editor,
    t: &Timeline,
    line: usize,
    target: &str,
    ripple: bool,
) -> Result<assistant::Proposal> {
    let rows = t.transcript();
    let row = &rows[idx(line, rows.len())?];
    let start = row
        .text
        .find(target)
        .context("这句中没有指定的字词，请核对文字稿")?;
    ensure!(
        row.text.rfind(target) == Some(start),
        "这句中有多处相同文字，请在「剪词」中选中要剪掉的一处"
    );
    ensure!(row.end - row.start <= 60 * FPS, "句子超过 60 秒，请先分句");
    let from = row.text[..start].chars().count();
    let to = from + target.chars().count();
    ensure!(target != row.text, "如需剪掉整句，请输入「剪掉第{line}句」");
    let language = if row
        .text
        .chars()
        .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
    {
        speech::Language::Zh
    } else {
        speech::Language::Auto
    };
    let words = locate(s, ed, t, row, language).await?;
    let (a, b) = bounds(&words, row.text, from, to)
        .context("没有可独立剪除的时间码，请在「文字稿 → 剪词」中手动选择切点")?;
    Ok(assistant::Proposal {
        summary: format!("试剪第 {line} 句中的「{target}」。切点来自本机语音识别，请先试听。"),
        ops: vec![Op::CutWords {
            line,
            from,
            to,
            start: a,
            end: b,
            ripple,
        }],
    })
}

pub(super) fn available(cfg: &Config) -> bool {
    cli().is_some() && cfg.data_dir.join("models/whisper.bin").is_file()
}

pub(super) async fn locate(
    s: &AppState,
    ed: &Editor,
    t: &Timeline,
    row: &captions::Line<'_>,
    language: speech::Language,
) -> Result<Vec<Word>> {
    ensure!(row.end - row.start <= 60 * FPS, "句子超过 60 秒，请先分句");
    ensure!(
        available(&s.config),
        "请先配置 whisper-cli 和本机语音模型，或手动选择切点"
    );
    let work = s
        .config
        .data_dir
        .join("renders")
        .join(format!("phrase-{}", Uuid::new_v4()));
    fs::create_dir(&work).await?;
    let _scratch = Scratch(work.clone());
    let pcm = excerpt(s, ed, t, row, &work).await?;
    ensure!(
        pcm.iter().any(|&x| x != 0),
        "这句主轨没有声音，请手动选择切点"
    );
    timing(&s.config, &work, &pcm, row, language).await
}

// Never split a multi-character token, bridge a missing timing, or
// interpolate a boundary from character counts.
pub(super) fn bounds(words: &[Word], text: &str, from: usize, to: usize) -> Option<(u32, u32)> {
    let mut hit = words.iter().filter(|w| w.from < to && w.to > from);
    let first = hit.next()?;
    let mut last = first;
    for next in hit {
        if next.from < last.to {
            return None;
        }
        last = next;
    }
    if first.from < from || last.to > to {
        return None;
    }
    text.chars()
        .enumerate()
        .take(to)
        .skip(from)
        .all(|(i, c)| !c.is_alphanumeric() || words.iter().any(|w| w.from <= i && i < w.to))
        .then_some((first.start, last.end))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    revision: u64,
    line: usize,
    #[serde(default)]
    audio: bool,
    #[serde(default)]
    align: bool,
    language: Option<speech::Language>,
}

pub(super) async fn inspect(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Request>,
) -> Answer {
    let p = load(&s, id, Some(r.revision)).await?;
    let t = &p.timeline;
    let rows = t.transcript();
    let row = &rows[idx(r.line, rows.len())?];
    if row.end - row.start > 60 * FPS {
        return Err(Error(anyhow::anyhow!(
            "句内精剪一次最多 60 秒，请先在播放头分句"
        )));
    }
    let _permit = ed.encoders.acquire().await.context("解码器已关闭")?;
    let work = s
        .config
        .data_dir
        .join("renders")
        .join(format!("phrase-{}", Uuid::new_v4()));
    fs::create_dir(&work).await.context("无法创建试听目录")?;
    let _scratch = Scratch(work.clone());
    let pcm = excerpt(&s, &ed, t, row, &work).await?;
    let levels = pcm
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .map(|block| {
            let peak = block
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| i16::from_le_bytes(*v).unsigned_abs())
                .max()
                .unwrap_or(0);
            (u32::from(peak) * 255).div_ceil(32768) as u8
        })
        .collect::<Vec<_>>();
    let mut result = json!({"revision":r.revision,"line":r.line,"start":row.start,
        "end":row.end,"text":row.text,"levels":levels,"words":[],"fps":FPS,
        "available": available(&s.config)});
    if r.align {
        let lang = r.language.unwrap_or(speech::Language::Zh);
        match timing(&s.config, &work, &pcm, row, lang).await {
            Ok(words) => result["words"] = json!(words),
            Err(e) => result["note"] = json!(e.to_string()),
        }
    }
    if r.audio {
        result["pcm"] = Value::String(STANDARD.encode(pcm));
    }
    load(&s, id, Some(r.revision)).await?;
    Ok(Json(result))
}

async fn excerpt(
    s: &AppState,
    ed: &Editor,
    t: &Timeline,
    row: &captions::Line<'_>,
    work: &FsPath,
) -> Result<Vec<u8>> {
    let mut pos = 0;
    let mut pcm = vec![0; (row.end - row.start) as usize * STRIDE];
    for c in &t.clips {
        let base = pos;
        pos += c.frames;
        if pos <= row.start {
            continue;
        }
        if base >= row.end {
            break;
        }
        let key = c.audio().0;
        let src = ed.cache.resolve(s, key).await?;
        if c.volume == 0 || !src.asset.has_audio {
            continue;
        }
        let catalog = Catalog::from([(key, src)]);
        let a = base.max(row.start);
        let b = pos.min(row.end);
        let dst = (a - row.start) as usize * STRIDE..(b - row.start) as usize * STRIDE;
        // At non-unit speed atempo needs the original preceding samples.
        // Decode a full shot in that case. A straight, unfaded source can
        // seek directly to the line without decoding a whole interview.
        let seek = c.speed == 100 && c.fade_in == 0 && c.fade_out == 0;
        let part = if seek {
            c.slice(a - base, b - base)?
        } else {
            c.clone()
        };
        let file = work.join("shot.pcm");
        let mut track = fs::File::options()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(file)
            .await?;
        render::audio(&s.config, &part, &catalog, work, &mut track, part.frames).await?;
        let offset = if seek { 0 } else { a - base };
        track
            .seek(SeekFrom::Start(u64::from(offset) * STRIDE as u64))
            .await?;
        track.read_exact(&mut pcm[dst]).await?;
    }
    Ok(pcm)
}

fn cli() -> Option<PathBuf> {
    let program = std::env::var_os("FRAMEFLOW_WHISPER_CLI")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                std::env::current_exe()
                    .ok()?
                    .with_file_name(format!("whisper-cli{}", std::env::consts::EXE_SUFFIX)),
            )
        })?;
    program
        .is_file()
        .then(|| program.canonicalize().ok())
        .flatten()
}

async fn timing(
    cfg: &Config,
    work: &FsPath,
    pcm: &[u8],
    row: &captions::Line<'_>,
    language: speech::Language,
) -> Result<Vec<Word>> {
    let cli = cli().context("未安装本机字词识别工具，可手动选择切点")?;
    ensure!(
        cfg.data_dir.join("models/whisper.bin").is_file(),
        "未安装离线语音模型，可手动选择切点"
    );
    let lang = match language {
        speech::Language::Zh => "zh",
        speech::Language::En => "en",
        speech::Language::Auto => "auto",
    };
    fs::write(work.join("line.pcm"), pcm).await?;
    crate::montage::execute(Command::new(&cfg.ffmpeg_command).current_dir(work).args([
        "-nostdin", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "line.pcm",
        "-ar", "16000", "-ac", "1", "line.wav",
    ]))
    .await
    .context("无法准备本机识别音频")?;
    let mut cmd = Command::new(cli);
    cmd.current_dir(work).kill_on_drop(true).args([
        "-m",
        "../../models/whisper.bin",
        "-l",
        lang,
        "-f",
        "line.wav",
        "-of",
        "words",
        "-ng",
        "-np",
        "-t",
        "4",
        "-ml",
        "1",
    ]);
    // DTW alignment heads must match the model architecture. Unknown models
    // still get the ordinary native token timestamps.
    let mut header = [0; 40];
    fs::File::open(cfg.data_dir.join("models/whisper.bin"))
        .await?
        .read_exact(&mut header)
        .await?;
    let fields = header.as_chunks::<4>().0;
    let preset = match (
        u32::from_le_bytes(fields[0]),
        u32::from_le_bytes(fields[1]),
        u32::from_le_bytes(fields[5]),
        u32::from_le_bytes(fields[9]),
    ) {
        (0x67676d6c, 51865, 4, 4) => Some("tiny"),
        (0x67676d6c, 51865, 6, 6) => Some("base"),
        (0x67676d6c, 51865, 12, 12) => Some("small"),
        _ => None,
    };
    if let Some(name) = preset {
        cmd.args(["-ojf", "-dtw", name, "-nfa"]);
    } else {
        cmd.arg("-oj");
    }
    let result = tokio::time::timeout(std::time::Duration::from_secs(120), cmd.output())
        .await
        .context("本机识别超时，可手动选择切点")?
        .context("本机字词识别工具启动失败")?;
    ensure!(
        result.status.success(),
        "本机字词识别未完成，请核对模型和 whisper-cli"
    );
    let data = fs::read(work.join("words.json"))
        .await
        .context("识别未返回时间码")?;
    match_words(&data, row, language, pcm)
}

#[derive(Deserialize)]
struct Output {
    transcription: Vec<Piece>,
}
#[derive(Deserialize)]
struct Piece {
    text: String,
    offsets: Offsets,
    #[serde(default)]
    tokens: Vec<Token>,
}
#[derive(Deserialize)]
struct Token {
    t_dtw: Option<i32>,
}
#[derive(Deserialize)]
struct Offsets {
    from: u32,
    to: u32,
}

// Model attention anchors are in centiseconds. Locate each join in a quiet
// window between anchors. Never distribute the text uniformly over a line.
fn refine(pieces: &mut [Piece], pcm: &[u8]) {
    let mut spoken = pieces
        .iter_mut()
        .filter(|p| p.text.chars().any(char::is_alphanumeric));
    let Some(mut prev) = spoken.next() else {
        return;
    };
    let anchor = |p: &Piece| {
        p.tokens
            .iter()
            .filter_map(|t| t.t_dtw)
            .find(|&t| (0..=6000).contains(&t))
            .map(|t| t as u32 * 10)
    };
    for next in spoken {
        if let (Some(a), Some(b)) = (anchor(prev), anchor(next))
            && b > a + 60
            && b as usize * 192 <= pcm.len()
        {
            let mid = (a + b) / 2;
            let radius = 100.min((b - a) / 2 - 30);
            let at = (mid - radius..=mid + radius)
                .step_by(5)
                .min_by_key(|&ms| {
                    let center = ms as usize * 192;
                    let window = &pcm[center - 1920..center + 1920];
                    let energy = window
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|v| u32::from(i16::from_le_bytes(*v).unsigned_abs()))
                        .sum::<u32>()
                        / 1920;
                    energy + ms.abs_diff(mid) * 2
                })
                .unwrap_or(mid);
            prev.offsets.to = at;
            next.offsets.from = at;
        }
        prev = next;
    }
}

fn match_words(
    data: &[u8],
    row: &captions::Line<'_>,
    lang: speech::Language,
    pcm: &[u8],
) -> Result<Vec<Word>> {
    let mut output: Output = serde_json::from_slice(data).context("无法读取字词时间码")?;
    refine(&mut output.transcription, pcm);
    let letters = |s: &str| {
        s.chars()
            .enumerate()
            .filter_map(|(i, c)| c.is_alphanumeric().then_some((i, c.to_ascii_lowercase())))
            .collect::<Vec<_>>()
    };
    let source = letters(row.text);
    let mut matched = 0;
    let mut words = vec![];
    let mut prev = row.start;
    let frame = |ms: u32| row.start + (ms.min(60000) * FPS + 500) / 1000;
    for piece in output.transcription {
        let text = match lang {
            speech::Language::Zh => speech::simplified(piece.text),
            _ => piece.text,
        };
        let part = letters(&text);
        if part.is_empty() {
            continue;
        }
        let next = matched + part.len();
        ensure!(
            next <= source.len()
                && source[matched..next]
                    .iter()
                    .map(|x| x.1)
                    .eq(part.iter().map(|x| x.1)),
            "识别内容与字幕不一致，请听原声选择切点"
        );
        let start = frame(piece.offsets.from).max(prev);
        let end = frame(piece.offsets.to).min(row.end);
        if start < end {
            words.push(Word {
                from: source[matched].0,
                to: source[next - 1].0 + 1,
                start,
                end,
            });
            prev = end;
        }
        matched = next;
    }
    ensure!(
        matched == source.len() && words.len() > 1,
        "未找到足够的字词时间码，请手动选择切点"
    );
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn use_observed_times_and_original_text_offsets_only() {
        let mut c = Clip::new(Media::Material(Uuid::new_v4()), 120);
        c.caption = "海🌊风，LIGHT!".into();
        let t = Timeline {
            title: "test".into(),
            description: String::new(),
            tags: vec![],
            aspect: "vertical".into(),
            clips: vec![c],
            layers: vec![],
            caption_style: Default::default(),
            terms: vec![],
        };
        let mut row = t.transcript().remove(0);
        row.start = 30;
        let aligned = br#"{"transcription":[
            {"text":"A","offsets":{"from":0,"to":900},"tokens":[{"t_dtw":16}]},
            {"text":"B","offsets":{"from":900,"to":1000},"tokens":[{"t_dtw":64}]}
        ]}"#;
        row.text = "AB";
        let mut pcm = vec![40; 192000];
        pcm[192 * 420..192 * 440].fill(0);
        let refined = match_words(aligned, &row, speech::Language::Auto, &pcm).unwrap();
        assert_eq!(refined[0].end, 43);
        assert_eq!(refined[1].start, 43);
        row.text = "海🌊风，LIGHT!";
        let data = |last| {
            serde_json::to_vec(&json!({"transcription":[
                {"text":"海","offsets":{"from":0,"to":550}},
                {"text":"风","offsets":{"from":520,"to":900}},
                {"text":",","offsets":{"from":900,"to":950}},
                {"text":last,"offsets":{"from":1020,"to":5500}}
            ]}))
            .unwrap()
        };
        let words = match_words(&data(" light"), &row, speech::Language::Auto, &[]).unwrap();
        assert_eq!(
            words,
            vec![
                Word {
                    from: 0,
                    to: 1,
                    start: 30,
                    end: 47
                },
                Word {
                    from: 2,
                    to: 3,
                    start: 47,
                    end: 57
                },
                Word {
                    from: 4,
                    to: 9,
                    start: 61,
                    end: 120
                },
            ]
        );
        for bad in ["", "lie", "light light"] {
            assert!(match_words(&data(bad), &row, speech::Language::Auto, &[]).is_err());
        }
    }
}
