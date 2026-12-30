//! Reusable time codes refer to the original take, never to the current cut.
use super::*;
use axum::extract::Query;
use chrono::{DateTime, Utc};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/excerpts", get(list).post(update))
        .route("/excerpts/{id}", axum::routing::delete(remove))
}

#[derive(Clone, Serialize, Deserialize)]
struct Excerpt {
    id: Uuid,
    revision: Uuid,
    media: Media,
    name: String,
    start: u32,
    end: u32,
    note: String,
    updated_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    id: Option<Uuid>,
    revision: Option<Uuid>,
    media: Media,
    start: u32,
    end: u32,
    note: String,
}

async fn read(s: &AppState) -> Result<Vec<Excerpt>> {
    let path = s.config.data_dir.join("excerpts.json");
    match fs::read(path).await {
        Ok(b) => Ok(serde_json::from_slice(&b).context("片段记录损坏，未覆盖原记录")?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}

async fn write(s: &AppState, rows: &[Excerpt]) -> Result<()> {
    let path = s.config.data_dir.join("excerpts.json");
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, serde_json::to_vec(rows)?).await?;
    if let Err(e) = fs::rename(&tmp, path).await {
        let _ = fs::remove_file(tmp).await;
        return Err(e.into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Search {
    q: Option<String>,
}

fn candidates(rows: &[Excerpt], text: &str) -> Vec<Value> {
    let tokens = broll::tokens(text);
    let mut ranked = rows
        .iter()
        .filter_map(|row| {
            let label = broll::tokens(&row.note);
            let mut common = label.intersection(&tokens).collect::<Vec<_>>();
            common.sort();
            let exact = text.to_lowercase().contains(&row.note.to_lowercase());
            (exact || !common.is_empty()).then(|| {
                (
                    (exact, common.len()),
                    json!({
                        "excerpt":row,"matches": if exact {vec![&row.note]} else {common}
                    }),
                )
            })
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
    ranked.into_iter().take(3).map(|v| v.1).collect()
}

async fn list(State(s): State<AppState>, Query(search): Query<Search>) -> Answer {
    let rows = read(&s).await?;
    Ok(Json(match search.q {
        Some(q) => json!(candidates(&rows, &q)),
        None => json!(rows),
    }))
}

fn index(rows: &[Excerpt], id: Uuid, revision: Option<Uuid>) -> Result<usize> {
    let i = rows
        .iter()
        .position(|r| r.id == id)
        .context("该片段已被移除")?;
    ensure!(
        Some(rows[i].revision) == revision,
        "此片段已更新，请重新打开后核对"
    );
    Ok(i)
}

async fn update(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(r): Json<Input>,
) -> Answer<Excerpt> {
    let result: Result<_> = async {
        let asset = ed.cache.resolve(&s, r.media).await?.asset;
        ensure!(
            asset.width > 0
                && asset
                    .frames
                    .is_some_and(|n| r.start < r.end && r.end <= n && r.end - r.start <= LIMIT),
            "请选择视频内不超过 30 分钟的有效区间"
        );
        let note = r.note.trim();
        ensure!(
            !note.is_empty() && note.chars().count() <= 120 && !note.chars().any(char::is_control),
            "请用 1–120 字描述动作或使用理由"
        );
        let _guard = ed.writes.lock().await;
        let mut rows = read(&s).await?;
        if let Some(id) = r.id {
            let i = index(&rows, id, r.revision)?;
            ensure!(rows[i].media == r.media, "不能更换已标记片段的来源");
            rows.remove(i);
        }
        ensure!(rows.len() < 3000, "最多保存 3000 段，请先移除不用的记录");
        ensure!(
            !rows.iter().any(|x| x.media == r.media
                && x.start == r.start
                && x.end == r.end
                && x.note == note),
            "该片段已经标记"
        );
        let item = Excerpt {
            id: r.id.unwrap_or_else(Uuid::new_v4),
            revision: Uuid::new_v4(),
            name: asset.name,
            media: r.media,
            start: r.start,
            end: r.end,
            note: note.into(),
            updated_at: Utc::now(),
        };
        rows.insert(0, item.clone());
        write(&s, &rows).await?;
        Ok(item)
    }
    .await;
    Ok(Json(result?))
}

#[derive(Deserialize)]
struct Delete {
    revision: Uuid,
}
async fn remove(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
    Json(r): Json<Delete>,
) -> Answer {
    let _guard = ed.writes.lock().await;
    let mut rows = read(&s).await?;
    let i = index(&rows, id, Some(r.revision))?;
    rows.remove(i);
    write(&s, &rows).await?;
    Ok(Json(json!({"removed":true})))
}
