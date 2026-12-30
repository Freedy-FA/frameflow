//! Explicitly saved assistant proposals live outside the edit/undo history.
//! A trial keeps its original input so a later edit cannot silently redirect
//! clip or line numbers. Only replayed operations determine the preview.
use super::*;
use chrono::{DateTime, Utc};
mod comparison;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/timelines/{id}/trials", get(list).post(create))
        .route("/timelines/{id}/trials/{trial}", get(open).delete(remove))
        .route(
            "/timelines/{id}/trials/{a}/compare/{b}",
            get(comparison::compare),
        )
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Round {
    end: usize,
    prompt: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    name: String,
    revision: u64,
    ops: Vec<Op>,
    rounds: Vec<Round>,
}

#[derive(Serialize, Deserialize)]
struct Trial {
    id: Uuid,
    name: String,
    revision: u64,
    created_at: DateTime<Utc>,
    base: Timeline,
    ops: Vec<Op>,
    rounds: Vec<Round>,
    frames: u32,
}

impl Trial {
    fn summary(&self, p: &Project) -> Value {
        json!({"id":self.id,"name":self.name,"revision":self.revision,
            "created_at":self.created_at,"frames":self.frames,"rounds":self.rounds.len(),
            "operations":self.ops.len(),"compatible":self.base==p.timeline})
    }
}

fn path(s: &AppState, id: Uuid) -> PathBuf {
    s.config
        .data_dir
        .join("timelines")
        .join("trials")
        .join(format!("{id}.json"))
}

async fn read(s: &AppState, id: Uuid) -> Result<Vec<Trial>> {
    match fs::read(path(s, id)).await {
        Ok(data) => serde_json::from_slice(&data).context("试剪方案文件损坏，未覆盖原文件"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub(super) async fn references(
    s: &AppState,
    id: Uuid,
    matches: impl Fn(&Timeline) -> bool,
) -> Result<bool> {
    for trial in read(s, id).await? {
        trial.base.validate()?;
        if matches(&trial.base.apply(&trial.ops)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn write(s: &AppState, id: Uuid, items: &[Trial]) -> Result<()> {
    let dst = path(s, id);
    fs::create_dir_all(s.config.data_dir.join("timelines").join("trials")).await?;
    let data = serde_json::to_vec(items)?;
    ensure!(
        data.len() <= 16 * 1024 * 1024,
        "试剪方案合计超过 16 MiB，请先移除不再使用的方案"
    );
    let tmp = dst.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let result = async {
        fs::write(&tmp, data).await?;
        fs::rename(&tmp, &dst).await
    }
    .await;
    if let Err(e) = result {
        let _ = fs::remove_file(tmp).await;
        return Err(e.into());
    }
    Ok(())
}

async fn list(State(s): State<AppState>, Path(id): Path<Uuid>) -> Answer {
    let p = load(&s, id, None).await?;
    let rows = read(&s, id).await?;
    Ok(Json(
        json!({"revision":p.revision,"items":rows.iter().rev().map(|t|t.summary(&p)).collect::<Vec<_>>()}),
    ))
}

fn simulate(t: &Timeline, ops: &[Op], rounds: &[Round]) -> Result<Timeline> {
    replay(t, ops, rounds, |_, _| {})
}

fn replay(
    t: &Timeline,
    ops: &[Op],
    rounds: &[Round],
    mut observe: impl FnMut(&Op, &Timeline),
) -> Result<Timeline> {
    ensure!(
        (1..=120).contains(&ops.len()) && !rounds.is_empty() && rounds.len() <= ops.len(),
        "请提供 1–120 项操作及对应的对话轮次"
    );
    let mut start = 0;
    let mut result = t.clone();
    for round in rounds {
        ensure!(
            round.end > start && round.end <= ops.len(),
            "对话轮次和操作不对应"
        );
        ensure!(
            round.prompt.chars().count() <= 1000 && !round.prompt.trim().is_empty(),
            "每轮要求限 1–1000 字"
        );
        result = result.apply_observed(&ops[start..round.end], &mut observe)?;
        ensure!(&result != t, "试剪结果与原工程相同");
        start = round.end;
    }
    ensure!(start == ops.len(), "有未归入对话的操作");
    Ok(result)
}

async fn create(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Input>,
) -> Answer {
    let name = r.name.trim();
    ensure_trial_name(name)?;
    let p = load(&s, id, Some(r.revision)).await?;
    let result = simulate(&p.timeline, &r.ops, &r.rounds)?;
    ed.cache.catalog(&s, &result).await?;
    let trial = Trial {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        revision: r.revision,
        created_at: Utc::now(),
        frames: result.total(),
        ops: r.ops,
        rounds: r.rounds,
        base: p.timeline,
    };
    let _lock = ed.writes.lock().await;
    let current = load(&s, id, Some(r.revision)).await?;
    let mut rows = read(&s, id).await?;
    if rows.len() >= 12 {
        return Err(Error(anyhow::anyhow!("每个工程最多保留 12 份试剪方案")));
    }
    if rows.iter().any(|t| t.name == name) {
        return Err(Error(anyhow::anyhow!("已有同名试剪方案，请换一个名称")));
    }
    let summary = trial.summary(&current);
    rows.push(trial);
    write(&s, id, &rows).await?;
    Ok(Json(summary))
}

fn ensure_trial_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && name.chars().count() <= 60 && !name.chars().any(char::is_control),
        "试剪方案名需为 1–60 字"
    );
    Ok(())
}

async fn open(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path((id, trial)): Path<(Uuid, Uuid)>,
) -> Answer {
    let p = load(&s, id, None).await?;
    let saved = read(&s, id)
        .await?
        .into_iter()
        .find(|t| t.id == trial)
        .context("找不到试剪方案，请刷新列表")?;
    saved.base.validate()?;
    let next = simulate(&saved.base, &saved.ops, &saved.rounds)?;
    let catalog = ed.cache.catalog(&s, &next).await?;
    load(&s, id, Some(p.revision)).await?;
    Ok(Json(
        json!({"project_id":id,"revision":p.revision,"trial":saved.summary(&p),
        "rounds":saved.rounds,"ops":(saved.base==p.timeline).then_some(&saved.ops),"before":saved.base.total(),"after":next.total(),
        "count":next.clips.len(),"preview":{"timeline":next,"frames":next.total(),
        "assets":media::assets(&catalog),"transcript":next.transcript()}}),
    ))
}

async fn remove(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path((id, trial)): Path<(Uuid, Uuid)>,
) -> Answer {
    let _lock = ed.writes.lock().await;
    load(&s, id, None).await?;
    let mut rows = read(&s, id).await?;
    let i = rows
        .iter()
        .position(|t| t.id == trial)
        .context("该试剪方案已移除")?;
    rows.remove(i);
    write(&s, id, &rows).await?;
    Ok(Json(json!({"removed":trial})))
}
