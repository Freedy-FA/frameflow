//! A shortcut to an immutable cut and its reuse options. Never persist new
//! inputs, rights confirmation or an instruction to reuse old sound here.
use super::*;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/episode-starts", get(list).post(create))
        .route("/episode-starts/{id}", axum::routing::delete(remove))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    name: String,
    source: Origin,
    aspect: String,
    pacing: Pacing,
    intro: usize,
    outro: usize,
    guide_overlays: bool,
    reset_style: bool,
    reset_terms: bool,
}

#[derive(Serialize, Deserialize)]
struct Start {
    id: Uuid,
    setup: Setup,
}

fn file(s: &AppState) -> PathBuf {
    s.config.data_dir.join("episode-starts.json")
}

async fn read(s: &AppState) -> Result<Vec<Start>> {
    match fs::read(file(s)).await {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).context("常用起点记录损坏，未覆盖原记录")?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}

async fn write(s: &AppState, starts: &[Start]) -> Result<()> {
    let dest = file(s);
    let temp = dest.with_extension(format!("{}.tmp", Uuid::new_v4()));
    fs::write(&temp, serde_json::to_vec(starts)?).await?;
    if let Err(e) = fs::rename(&temp, dest).await {
        let _ = fs::remove_file(temp).await;
        return Err(e.into());
    }
    Ok(())
}

async fn list(State(s): State<AppState>) -> Answer<Vec<Start>> {
    Ok(Json(read(&s).await?))
}

async fn create(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Json(mut setup): Json<Setup>,
) -> Answer<Vec<Start>> {
    let result: Result<_> = async {
        setup.name = setup.name.trim().to_owned();
        ensure!(
            !setup.name.is_empty()
                && setup.name.chars().count() <= 60
                && !setup.name.chars().any(char::is_control),
            "请为常用起点填写 1–60 字的名称"
        );
        ensure!(
            setup.source.version.is_some() || setup.source.export.is_some(),
            "请先选择命名版本或成片，以免下次取错版本"
        );
        crate::providers::ffmpeg::dimensions(&setup.aspect)?;
        let _guard = ed.writes.lock().await;
        let previous = source_cut(&s, &setup.source).await?;
        let count = previous.clips.len();
        ensure!(
            setup.intro <= count && setup.outro <= count - setup.intro,
            "片头和片尾不能重叠或超出上期主轨"
        );
        let mut starts = read(&s).await?;
        ensure!(
            !starts.iter().any(|item| item.setup.name == setup.name),
            "常用起点已存在，请换一个名称"
        );
        starts.insert(
            0,
            Start {
                id: Uuid::new_v4(),
                setup,
            },
        );
        write(&s, &starts).await?;
        Ok(starts)
    }
    .await;
    Ok(Json(result?))
}

async fn remove(
    State(s): State<AppState>,
    Extension(ed): Extension<Editor>,
    Path(id): Path<Uuid>,
) -> Answer<Vec<Start>> {
    let _guard = ed.writes.lock().await;
    let mut starts = read(&s).await?;
    starts.retain(|item| item.id != id);
    write(&s, &starts).await?;
    Ok(Json(starts))
}
