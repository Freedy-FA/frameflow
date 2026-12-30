//! A study is saved explicitly and independently of the reusable style rules.
//! Keep only the review text and task identifiers, never a copy of the media.
use super::{Answer, AppState, ai};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::fs;
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/studies", get(list).post(save))
        .route("/studies/{id}", get(fetch).delete(remove))
}

#[derive(Deserialize)]
struct Input {
    references: Vec<String>,
    report: ai::Report,
}

#[derive(Serialize, Deserialize)]
struct Study {
    id: Uuid,
    saved_at: DateTime<Utc>,
    references: Vec<String>,
    titles: Vec<String>,
    report: ai::Report,
}

impl Study {
    fn card(&self) -> Value {
        json!({
            "id": self.id,
            "saved_at": self.saved_at,
            "titles": self.titles,
            "name": self.report.rules.as_ref().map(|r| &r.name),
            "summary": self.report.summary,
        })
    }
}

fn folder(state: &AppState) -> PathBuf {
    state.config.data_dir.join("studies")
}

fn file(state: &AppState, id: Uuid) -> PathBuf {
    folder(state).join(format!("{id}.json"))
}

async fn read(state: &AppState, id: Uuid) -> Result<Study> {
    let bytes = fs::read(file(state, id))
        .await
        .context("找不到这次复述，请刷新列表")?;
    let study: Study = serde_json::from_slice(&bytes).context("无法读取这次复述")?;
    ensure!(study.id == id, "复述记录编号不匹配");
    Ok(study)
}

async fn list(State(s): State<AppState>) -> Answer<Vec<Value>> {
    let mut entries = match fs::read_dir(folder(&s)).await {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Json(vec![])),
        Err(e) => return Err(anyhow::Error::from(e).into()),
    };
    let mut cards = vec![];
    while let Some(entry) = entries.next_entry().await.context("无法列出复述记录")? {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Some(id) = path
                .file_stem()
                .and_then(|v| v.to_str()?.parse::<Uuid>().ok())
        {
            match read(&s, id).await {
                Ok(study) => cards.push((study.saved_at, study.card())),
                Err(e) => tracing::warn!(%id, %e, "skipped unavailable study"),
            }
        }
    }
    cards.sort_by_key(|(saved_at, _)| std::cmp::Reverse(*saved_at));
    Ok(Json(cards.into_iter().map(|(_, card)| card).collect()))
}

async fn save(State(s): State<AppState>, Json(input): Json<Input>) -> Answer<Value> {
    let tasks = ai::references(&s, &input.references).await?;
    input.report.validate_review(&tasks)?;
    let study = Study {
        id: Uuid::new_v4(),
        saved_at: Utc::now(),
        references: input.references,
        titles: tasks.into_iter().map(|task| task.title).collect(),
        report: input.report,
    };
    let path = file(&s, study.id);
    let tmp = path.with_extension("tmp");
    let bytes = serde_json::to_vec_pretty(&study).context("无法生成复述记录")?;
    fs::create_dir_all(folder(&s))
        .await
        .context("无法创建复述目录")?;
    let result = async {
        fs::write(&tmp, bytes).await?;
        fs::rename(&tmp, path).await
    }
    .await;
    if let Err(error) = result {
        let _ = fs::remove_file(tmp).await;
        return Err(anyhow::Error::from(error).context("保存复述失败").into());
    }
    Ok(Json(study.card()))
}

async fn fetch(State(s): State<AppState>, Path(id): Path<Uuid>) -> Answer<Study> {
    Ok(Json(read(&s, id).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> Answer<Value> {
    fs::remove_file(file(&s, id))
        .await
        .context("复述记录已删除或无法访问")?;
    Ok(Json(json!({"ok":true})))
}
