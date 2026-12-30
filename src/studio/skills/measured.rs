//! Local timing-only drafts, shared by the browser and the CLI. A visual
//! boundary is a measurement. A timeline boundary is an editorial decision.
use super::*;
use crate::models::VideoTask;
use crate::studio::rhythm;

#[derive(Default, Copy, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Source {
    #[default]
    Auto,
    Visual,
    Timeline,
    Markers,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    references: Vec<String>,
    #[serde(default)]
    source: Source,
    #[serde(default)]
    choices: bool,
}

pub(super) async fn references(s: &AppState, ids: &[String]) -> Result<Vec<VideoTask>> {
    ensure!((1..=24).contains(&ids.len()), "请选择 1–24 条参考片");
    let mut tasks = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        ensure!(
            !ids[..i].contains(id) && Uuid::parse_str(id)?.to_string() == *id,
            "参考片重复或编号无效"
        );
        let t = s.store.get(id).await.context("找不到参考片")?;
        ensure!(
            t.stage != crate::models::Stage::Analyzing
                && t.file_path.is_some()
                && (t.edit.is_some() || t.analysis.as_ref().is_some_and(|a| !a.shots.is_empty())),
            "请先完成导出或本机拆镜"
        );
        tasks.push(t);
    }
    Ok(tasks)
}

fn visual(t: &VideoTask) -> Result<Vec<f64>> {
    let analysis = t
        .analysis
        .as_ref()
        .filter(|a| !a.shots.is_empty())
        .context("请先进行本机拆镜以查看画面切点")?;
    Ok(analysis.shots.iter().map(|s| s.duration_seconds).collect())
}

fn timeline(t: &VideoTask) -> Result<(Vec<f64>, Vec<Action>)> {
    let edit = t.edit.as_ref().context("该参考片没有原工程分段")?;
    edit.timeline.validate()?;
    ensure!(!edit.timeline.clips.is_empty(), "该工程没有主轨片段");
    let mut times = Vec::new();
    let mut markers = Vec::new();
    let (mut start, mut frame) = (0u32, 0u32);
    for (i, clip) in edit.timeline.clips.iter().enumerate() {
        frame += clip.frames;
        let end = (frame * 1000 + 15) / 30;
        times.push((end - start) as f64 / 1000.);
        start = end;
        markers.extend(clip.markers.iter().map(|m| Action {
            shot: i + 1,
            offset_frames: m.at,
            text: m.text.clone(),
        }));
    }
    Ok((times, markers))
}

fn aspect(t: &VideoTask) -> &str {
    if let Some(edit) = &t.edit {
        &edit.timeline.aspect
    } else if let Some(a) = &t.analysis {
        match a.width.cmp(&a.height) {
            std::cmp::Ordering::Greater => "landscape",
            std::cmp::Ordering::Equal => "square",
            std::cmp::Ordering::Less => "vertical",
        }
    } else {
        "vertical"
    }
}

fn draft(tasks: &[VideoTask], timing: &[f64], source: &str, markers: &[Action]) -> Value {
    let mut canvas = aspect(&tasks[0]);
    for task in tasks {
        let count = |a: &str| tasks.iter().filter(|t| aspect(t) == a).count();
        if count(aspect(task)) > count(canvas) {
            canvas = aspect(task);
        }
    }
    let orientation = match canvas {
        "square" => "方形",
        "landscape" => "横屏",
        _ => "竖屏",
    };
    let n = timing.len();
    let total = (timing.iter().sum::<f64>() * 1000.).round() / 1000.;
    let average = (total * 100. / n as f64).round() / 100.;
    let shortest = timing.iter().copied().fold(f64::INFINITY, f64::min);
    let longest = timing.iter().copied().fold(0., f64::max);
    let hold = timing.iter().position(|&s| s == longest).unwrap_or(0) + 1;
    let mut pulses = tasks
        .iter()
        .filter_map(|t| t.analysis.as_ref()?.audio.as_ref()?.pulse_bpm)
        .collect::<Vec<_>>();
    pulses.sort_unstable();
    let music = if let (Some(lo), Some(hi)) = (pulses.first(), pulses.last()) {
        let range = if lo == hi {
            lo.to_string()
        } else {
            format!("{lo}–{hi}")
        };
        format!("混音中检测到的脉冲约 {range} BPM，可能包含口播和音效。试听重拍与切点是否协调。")
    } else if tasks
        .iter()
        .all(|t| t.analysis.as_ref().is_some_and(|a| !a.has_audio))
    {
        "参考片没有音轨。靠画面变化形成节奏，配乐可留空。".into()
    } else {
        "优先保留自然声或留白。选择授权配乐时避免盖过人声。".into()
    };
    let rules = Rules {
        name: format!("{orientation} · {n} 镜 · 平均 {average:.2} 秒"),
        look: Look::Natural,
        summary: "用第一个画面点明主题，按时长安排信息密度，给重点动作留出时间。".into(),
        structure: if n == 1 {
            "在一个连续镜头内让主体的变化带动叙事。".into()
        } else {
            format!(
                "开场用 {} 秒交代主体，结尾留 {} 秒展示结果。",
                timing[0],
                timing[n - 1]
            )
        },
        visuals: format!("采用{orientation}构图，主体放在可见区域内，给字幕留出空间。"),
        rhythm: if shortest == longest {
            format!("{n} 镜共 {total} 秒，每镜停留 {shortest} 秒。")
        } else {
            format!(
                "{n} 镜共 {total} 秒。最短镜头 {shortest} 秒，第 {hold} 镜停留 {longest} 秒，可承载重点。"
            )
        },
        narration: "按完整句组织口播，字幕可分行显示。试听剪口，保留问题与回应。".into(),
        music,
    };
    json!({"rules":rules,"aspect":canvas,"timing":timing,"markers":markers,"source":source,"level":"timing","measured":true})
}

pub(super) async fn measure(State(s): State<AppState>, Json(r): Json<Request>) -> Answer<Value> {
    let tasks = references(&s, &r.references).await?;
    Ok(Json(build(&tasks, r)?))
}

fn build(tasks: &[VideoTask], r: Request) -> Result<Value> {
    ensure!(
        tasks.len() == 1 || r.source != Source::Markers,
        "动作标记只能来自一条参考片"
    );
    let mut choices = Vec::new();
    let mut sources = Vec::new();
    for (i, t) in tasks.iter().enumerate() {
        let use_edit = r.source != Source::Visual && (r.source != Source::Auto || t.edit.is_some());
        let mut add =
            |timing: &[f64], kind: &str, label: &str, detail: &str, markers: &[Action]| {
                let mut item = draft(std::slice::from_ref(t), timing, kind, markers);
                item["disabled"] = json!(!valid_timing(timing));
                item["name"] = json!(format!(
                    "第 {} 条 · {label} · {} · {} 镜{}",
                    i + 1,
                    t.title,
                    timing.len(),
                    if valid_timing(timing) {
                        ""
                    } else {
                        "（超出逐镜限制）"
                    }
                ));
                item["detail"] = json!(detail);
                choices.push(item);
            };
        if use_edit {
            let (times, markers) = timeline(t)?;
            if r.source != Source::Markers {
                add(
                    &times,
                    "timeline",
                    "原工程分段",
                    "按导出时的主轨分段保留时长，不附动作标签。",
                    &[],
                );
            }
            if r.source == Source::Markers || r.choices && !markers.is_empty() {
                ensure!(!markers.is_empty(), "这条工程没有动作标记");
                add(
                    &times,
                    "markers",
                    &format!("动作标记 · {} 个", markers.len()),
                    "沿用原工程分段，将标记和镜内帧偏移一起带入 Skill。",
                    &markers,
                );
            }
            sources.push(times);
        }
        if !use_edit || r.choices && t.analysis.as_ref().is_some_and(|a| !a.shots.is_empty()) {
            let times = visual(t)?;
            add(
                &times,
                "visual",
                "画面切点",
                "使用本机检测的画面变化，不推断镜头内的动作。",
                &[],
            );
            if !use_edit {
                sources.push(times);
            }
        }
    }
    if sources.len() > 1 || !valid_timing(&sources[0]) {
        ensure!(
            r.source != Source::Markers,
            "原工程时长超出逐镜限制，不能无损复用标记"
        );
        let times = rhythm::combine(&sources, None)?;
        let mut combined = draft(tasks, &times, "adapted", &[]);
        combined["name"] = json!(if tasks.len() > 1 {
            format!("综合 {} 条参考片", tasks.len())
        } else {
            "适配逐镜限制".into()
        });
        combined["detail"] = json!("按相对位置适配切点，最多 30 镜、180 秒，每镜 0.25–30 秒。");
        choices.insert(0, combined);
    }
    let mut result = choices[0].clone();
    result["references"] = json!(r.references);
    if r.choices && choices.len() > 1 {
        result["choices"] = json!(choices);
    }
    Ok(result)
}
