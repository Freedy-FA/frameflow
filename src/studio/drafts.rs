//! Drafts keep unfinished fields (even temporarily invalid time inputs).
//! Rendering still goes through normal Plan and material validation.
use super::*;
use axum::extract::Path;
use chrono::{DateTime, Utc};
use tokio::sync::Mutex;

static WRITES: Mutex<()> = Mutex::const_new(());

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/drafts", get(list).post(write))
        .route("/drafts/{id}", get(open).delete(remove))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    id: Uuid,
    group: Uuid,
    revision: Uuid,
    updated_at: DateTime<Utc>,
    name: String,
    data: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    id: Uuid,
    group: Uuid,
    revision: Option<Uuid>,
    #[serde(default)]
    name: String,
    data: Value,
}

fn path(s: &AppState, id: Uuid) -> std::path::PathBuf {
    s.config.data_dir.join("drafts").join(format!("{id}.json"))
}

fn card(d: &Draft) -> Value {
    json!({"id":d.id, "group":d.group, "name":d.name, "revision":d.revision,
        "updated_at":d.updated_at, "title":d.data["plan"]["title"],
        "aspect":d.data["aspect"], "topic":d.data["topic"],
        "count":d.data["plan"]["scenes"].as_array().map(Vec::len)})
}

async fn read(s: &AppState, id: Uuid) -> Result<Draft> {
    let row: Draft =
        serde_json::from_slice(&fs::read(path(s, id)).await.context("找不到分镜草稿")?)?;
    ensure!(row.id == id, "草稿编号不一致");
    Ok(row)
}

async fn open(State(s): State<AppState>, Path(id): Path<Uuid>) -> Answer<Draft> {
    Ok(Json(read(&s, id).await?))
}

async fn list(State(s): State<AppState>) -> Answer<Value> {
    let dir = s.config.data_dir.join("drafts");
    if !dir.exists() {
        return Ok(Json(json!([])));
    }
    let mut entries = fs::read_dir(dir).await.context("无法读取分镜目录")?;
    let mut rows = vec![];
    while let Some(entry) = entries.next_entry().await.context("无法读取分镜目录")? {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "json")
            && let Some(id) = p
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|v| v.parse().ok())
            && let Ok(d) = read(&s, id).await
        {
            rows.push((d.updated_at, card(&d)));
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    Ok(Json(Value::Array(rows.into_iter().map(|r| r.1).collect())))
}

async fn write(State(s): State<AppState>, Json(input): Json<Save>) -> Answer<Value> {
    let result: Result<_> = async {
        let name = input.name.trim();
        ensure!(
            name.chars().count() <= 60 && !name.chars().any(char::is_control),
            "版本名最多 60 字"
        );
        let data = &input.data;
        ensure!(
            data["plan"]["scenes"]
                .as_array()
                .is_some_and(|v| (1..=30).contains(&v.len()))
                && data["report"].is_object()
                && data["plan"]["title"].is_string()
                && data["plan"]["tags"].is_array()
                && data["references"].is_array(),
            "分镜草稿格式不正确"
        );
        crate::providers::ffmpeg::dimensions(data["aspect"].as_str().unwrap_or(""))?;
        let _guard = WRITES.lock().await;
        fs::create_dir_all(s.config.data_dir.join("drafts")).await?;
        let mut id = input.id;
        let mut forked = false;
        if path(&s, id).exists() {
            let previous = read(&s, id).await?;
            if previous.group == input.group
                && previous.name.is_empty()
                && name.is_empty()
                && previous.data == input.data
            {
                return Ok(card(&previous));
            }
            // A stale tab must never clobber another tab or a named cut.
            if !previous.name.is_empty()
                || !name.is_empty()
                || previous.group != input.group
                || Some(previous.revision) != input.revision
            {
                id = Uuid::new_v4();
                forked = true;
            }
        } else if input.revision.is_some() {
            id = Uuid::new_v4();
            forked = true;
        }
        let d = Draft {
            id,
            group: input.group,
            revision: Uuid::new_v4(),
            updated_at: Utc::now(),
            name: name.to_owned(),
            data: input.data,
        };
        let dst = path(&s, id);
        let tmp = dst.with_extension(format!("{}.tmp", d.revision));
        fs::write(&tmp, serde_json::to_vec(&d)?).await?;
        if let Err(e) = fs::rename(&tmp, dst).await {
            let _ = fs::remove_file(tmp).await;
            return Err(e.into());
        }
        let mut response = card(&d);
        response["forked"] = json!(forked);
        Ok(response)
    }
    .await;
    Ok(Json(result?))
}

#[derive(Deserialize)]
struct Remove {
    revision: Uuid,
}

async fn remove(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(r): Json<Remove>,
) -> Answer<Value> {
    let _guard = WRITES.lock().await;
    let current = read(&s, id).await?;
    if current.revision != r.revision {
        return Err(Error(anyhow::anyhow!("版本已变化，请刷新后核对")));
    }
    fs::remove_file(path(&s, id))
        .await
        .context("无法删除草稿")?;
    Ok(Json(json!({"removed":true})))
}
