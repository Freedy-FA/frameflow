use super::{ApiError, bad, check_revision, editable_task, save_task};
use crate::{
    AppState,
    materials::{self, Material, Pending},
    models::{ShotChoice, Stage, VideoTask},
    montage,
    providers::stock,
};
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

pub fn routes(upload_limit: usize) -> Router<AppState> {
    Router::new()
        .route(
            "/assets/materials.js",
            get(|| async {
                (
                    [("content-type", "text/javascript; charset=utf-8")],
                    include_str!("../../web/materials.js"),
                )
            }),
        )
        .route(
            "/api/materials",
            get(library)
                .post(upload)
                .layer(DefaultBodyLimit::max(upload_limit + 16384)),
        )
        .route("/api/materials/summary", get(summaries))
        .route("/api/materials/{id}/{file}", get(file))
        .route("/api/stock/search", post(search))
        .route("/api/stock/import", post(import_stock))
        .route("/api/tasks/{id}/shot-plan", post(save))
        .route("/api/tasks/{id}/match-materials", post(suggest))
        .route("/api/tasks/{id}/montage", post(create))
        .layer(Extension(stock::Results::default()))
}

async fn items(state: &AppState) -> Result<materials::Library, ApiError> {
    materials::list(&state.config.data_dir)
        .await
        .map_err(|_| ApiError::internal("读取素材库失败"))
}

async fn library(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let mut list: Vec<_> = items(&state).await?.into_values().collect();
    list.sort_by_key(|item| std::cmp::Reverse(item.created_at));
    Ok(Json(
        json!({"items":list, "pexels":stock::pexels_key().is_some()}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryQuery {
    query: Option<String>,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}

async fn summaries(
    State(state): State<AppState>,
    Query(q): Query<LibraryQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let limit = q.limit.unwrap_or(20);
    if !(1..=100).contains(&limit) {
        return Err(bad("limit must be between 1 and 100"));
    }
    let query = q.query.unwrap_or_default().trim().to_lowercase();
    let mut list: Vec<_> = items(&state)
        .await?
        .into_values()
        .filter(|m| {
            query.is_empty()
                || m.name.to_lowercase().contains(&query)
                || m.credit.to_lowercase().contains(&query)
        })
        .collect();
    list.sort_unstable_by_key(|m| (std::cmp::Reverse(m.created_at), m.id));
    let total = list.len();
    let items: Vec<_> = list
        .into_iter()
        .skip(q.offset)
        .take(limit)
        .map(|m| {
            json!({
                "id":m.id, "name":m.name, "credit":m.credit, "source_url":m.source_url,
                "width":m.width, "height":m.height, "duration_seconds":m.duration_seconds
            })
        })
        .collect();
    let end = q.offset + items.len();
    Ok(Json(json!({
        "items":items, "total":total, "offset":q.offset, "next_offset":(end < total).then_some(end)
    })))
}

async fn file(
    State(state): State<AppState>,
    Path((id, file)): Path<(Uuid, String)>,
    request: Request,
) -> Result<Response, ApiError> {
    let root = &state.config.data_dir;
    let item = Material::load(root, id)
        .await
        .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "素材不存在"))?;
    let path = match file.as_str() {
        "thumb" => item.thumb(root),
        "preview" => item.path(root),
        _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "素材文件不存在")),
    };
    let mut response = ServeFile::new(path)
        .try_call(request)
        .await
        .map_err(|_| ApiError::internal("读取素材失败"))?
        .into_response();
    response
        .headers_mut()
        .insert("x-content-type-options", "nosniff".parse().unwrap());
    Ok(response)
}

fn rights(confirmed: bool) -> Result<(), ApiError> {
    confirmed
        .then_some(())
        .ok_or_else(|| bad("请先核对来源和许可，确认有权使用这些素材"))
}

async fn upload(
    State(state): State<AppState>,
    mut form: Multipart,
) -> Result<Json<Material>, ApiError> {
    let mut confirmed = false;
    let mut credit = String::new();
    let mut upload = None;
    let cfg = &state.config;
    while let Some(mut field) = form
        .next_field()
        .await
        .map_err(|_| bad("请检查文件大小和格式"))?
    {
        match field.name().unwrap_or_default() {
            "rights_confirmed" => confirmed = field.text().await.unwrap_or_default() == "true",
            "credit" => {
                credit = field
                    .text()
                    .await
                    .map_err(|_| bad("无法读取来源说明"))?
                    .trim()
                    .to_owned();
                if credit.chars().count() > 500 {
                    return Err(bad("来源说明最多 500 个字符"));
                }
            }
            "file" if upload.is_none() => {
                let name = field
                    .file_name()
                    .unwrap_or_default()
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let pending = Pending::create(&cfg.data_dir, &name)
                    .await
                    .map_err(|e| bad(e.to_string()))?;
                let mut file = tokio::fs::File::create(pending.path())
                    .await
                    .map_err(|_| ApiError::internal("无法创建素材文件"))?;
                let mut size = 0;
                while let Some(chunk) = field
                    .chunk()
                    .await
                    .map_err(|_| bad("读取素材失败，请检查文件大小"))?
                {
                    size += chunk.len();
                    if size > cfg.upload_max_bytes {
                        return Err(ApiError::new(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "文件超过导入上限",
                        ));
                    }
                    file.write_all(&chunk)
                        .await
                        .map_err(|_| ApiError::internal("无法写入素材"))?;
                }
                file.flush()
                    .await
                    .map_err(|_| ApiError::internal("无法保存素材"))?;
                upload = Some((pending, name));
            }
            _ => return Err(bad("每次请求仅支持一个素材文件")),
        }
    }
    rights(confirmed)?;
    let (pending, name) = upload.ok_or_else(|| bad("请选择素材"))?;
    pending
        .finish(cfg, name, credit, None)
        .await
        .map(Json)
        .map_err(|e| bad(e.to_string()))
}

#[derive(Deserialize)]
struct Search {
    source: stock::Source,
    query: String,
}

async fn search(
    Extension(cache): Extension<stock::Results>,
    Json(input): Json<Search>,
) -> Result<Json<Vec<stock::Candidate>>, ApiError> {
    let query = input.query.trim();
    if query.is_empty() || query.chars().count() > 100 || query.contains(char::is_control) {
        return Err(bad("请填写 1 至 100 个字符的检索词"));
    }
    let candidates = stock::search(input.source, query)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
    cache.remember(&candidates).await;
    Ok(Json(candidates))
}

#[derive(Deserialize)]
struct ImportStock {
    id: Uuid,
    rights_confirmed: bool,
}

async fn import_stock(
    State(state): State<AppState>,
    Extension(cache): Extension<stock::Results>,
    Json(input): Json<ImportStock>,
) -> Result<Json<Material>, ApiError> {
    rights(input.rights_confirmed)?;
    let hit = cache
        .lookup(input.id)
        .await
        .ok_or_else(|| bad("搜索结果已失效，请重新搜索"))?;
    stock::download(&state.config, hit)
        .await
        .map(Json)
        .map_err(|e| bad(e.to_string()))
}

#[derive(Deserialize)]
struct PlanRequest {
    expected_updated_at: chrono::DateTime<chrono::Utc>,
    choices: Vec<ShotChoice>,
}

async fn plan(
    state: &AppState,
    id: &str,
    mut input: PlanRequest,
) -> Result<(VideoTask, materials::Library), ApiError> {
    let mut task = editable_task(state, id).await?;
    check_revision(&task, Some(input.expected_updated_at))?;
    let analysis = task.analysis.as_ref().ok_or_else(|| bad("请先分析镜头"))?;
    let library = items(state).await?;
    materials::validate(analysis, &mut input.choices, &library).map_err(|e| bad(e.to_string()))?;
    task.shot_plan = input.choices;
    Ok((task, library))
}

async fn save(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<PlanRequest>,
) -> Result<Json<VideoTask>, ApiError> {
    let (task, _) = plan(&state, &id, input).await?;
    save_task(&state, task).await.map(Json)
}

async fn suggest(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<PlanRequest>,
) -> Result<Json<Vec<ShotChoice>>, ApiError> {
    let (mut task, library) = plan(&state, &id, input).await?;
    let dir = state.config.data_dir.join("analysis").join(
        Uuid::parse_str(&task.id)
            .map_err(|_| bad("无效任务"))?
            .to_string(),
    );
    tokio::task::spawn_blocking(move || {
        materials::fill(
            &dir,
            task.analysis.as_ref().unwrap(),
            &mut task.shot_plan,
            &library,
        );
        Json(task.shot_plan)
    })
    .await
    .map_err(|_| ApiError::internal("匹配素材失败"))
}

#[derive(Deserialize)]
struct Create {
    expected_updated_at: chrono::DateTime<chrono::Utc>,
    aspect: String,
    rights_confirmed: bool,
}

async fn create(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<Create>,
) -> Result<Json<VideoTask>, ApiError> {
    rights(input.rights_confirmed)?;
    let task = editable_task(&state, &id).await?;
    check_revision(&task, Some(input.expected_updated_at))?;
    let mut library = items(&state).await?;
    let cut = montage::snapshot(&task, input.aspect, &library).map_err(|e| bad(e.to_string()))?;
    let used: std::collections::HashSet<_> = cut.clips.iter().map(|c| c.material_id).collect();
    library.retain(|id, _| used.contains(id));
    let title = format!("粗剪 · {}", task.title).chars().take(120).collect();
    let mut child = VideoTask::new(Stage::Rendering, title);
    child.montage = Some(cut);
    let child = save_task(&state, child).await?;
    tokio::spawn(montage::run(state, child.clone(), library));
    Ok(Json(child))
}
