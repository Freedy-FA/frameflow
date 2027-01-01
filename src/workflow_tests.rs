use crate::{
    AppState, api,
    config::Config,
    models::{Stage, VideoTask},
    store::TaskStore,
};
use reqwest::{
    Client, StatusCode,
    multipart::{Form, Part},
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
use tokio::net::TcpListener;

struct TestRoot(PathBuf);
impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn export_registration_is_atomic_and_preserves_failed_attempts() -> anyhow::Result<()> {
    let root = TestRoot(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    tokio::fs::create_dir(&root.0).await?;
    let path = root.0.join("tasks.json");
    let store = TaskStore::load(path.clone()).await?;
    let key = uuid::Uuid::new_v4();
    let retry = || {
        let mut task = VideoTask::new(Stage::Rendering, "retry".into());
        task.request_id = Some(key);
        task
    };
    let (a, b) = tokio::try_join!(
        store.register_export(retry()),
        store.register_export(retry())
    )?;
    assert_ne!(a.1, b.1, "only the winner starts a worker");
    assert_eq!(a.0.id, b.0.id);
    assert_eq!(a.0.updated_at, b.0.updated_at);
    let mut failed = a.0;
    failed.stage = Stage::Failed;
    failed.last_error = Some("interrupted".into());
    let failed = store.save(failed).await?;
    let reopened = TaskStore::load(path).await?;
    let (prior, created) = reopened.register_export(retry()).await?;
    assert!(!created);
    assert_eq!(prior.id, failed.id);
    assert_eq!(prior.updated_at, failed.updated_at);
    assert_eq!(prior.last_error, failed.last_error);
    // Unkeyed submissions retain the original independent-export behavior.
    for _ in 0..2 {
        let task = VideoTask::new(Stage::Rendering, "another copy".into());
        let (_, created) = reopened.register_export(task).await?;
        assert!(created);
    }
    assert_eq!(reopened.list().await.len(), 3);
    Ok(())
}

#[tokio::test]
async fn status_waits_only_for_its_task_and_does_not_return_an_old_render() -> anyhow::Result<()> {
    use tokio::time::{Duration, timeout};

    let root = TestRoot(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    tokio::fs::create_dir(&root.0).await?;
    let store = TaskStore::load(root.0.join("tasks.json")).await?;
    let mut task = VideoTask::new(Stage::Rendering, "new cut".into());
    task.rendered_path = Some("renders/old.mp4".into());
    let task = store.save(task).await?;
    let id = &task.id;
    let busy = store
        .status(id, Duration::from_millis(5), false)
        .await
        .unwrap();
    assert!(busy.busy && busy.output_path.is_none());
    assert_eq!(busy.updated_at, task.updated_at);
    let wait = store.status(id, Duration::from_secs(30), false);
    tokio::pin!(wait);
    assert!(timeout(Duration::from_millis(10), &mut wait).await.is_err());
    store
        .save(VideoTask::new(Stage::Ready, "other".into()))
        .await?;
    assert!(timeout(Duration::from_millis(10), &mut wait).await.is_err());
    store
        .update(id, |t| {
            t.stage = Stage::Ready;
            t.rendered_path = Some("renders/new.mp4".into());
            Ok(true)
        })
        .await?;
    let done = timeout(Duration::from_secs(2), wait).await?.unwrap();
    assert!(!done.busy && done.updated_at > busy.updated_at);
    let output = done.output_path.unwrap();
    assert!(output.is_absolute() && output.ends_with("renders/new.mp4"));
    store
        .update(id, |t| {
            t.last_error = Some("interrupted".into());
            Ok(true)
        })
        .await?;
    assert!(
        store
            .status(id, Duration::ZERO, false)
            .await
            .unwrap()
            .output_path
            .is_none()
    );
    Ok(())
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(w, h)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

#[tokio::test]
async fn batch_reuses_selected_douyin_work_before_downloading() -> anyhow::Result<()> {
    let root = TestRoot(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    let config = Config {
        data_dir: root.0.clone(),
        ffmpeg_command: String::new(),
        ffprobe_command: String::new(),
        upload_max_bytes: 1024 * 1024,
    };
    config.prepare().await?;
    let store = TaskStore::load(root.0.join("tasks.json")).await?;
    let mut task = VideoTask::new(Stage::Imported, "本机已选".to_owned());
    let src = root.0.join("media/test.mp4");
    tokio::fs::write(&src, b"test").await?;
    task.file_path = Some(src.display().to_string());
    task.douyin = Some(crate::models::DouyinSource {
        video_id: "1234567890123456789".to_owned(),
        music_label: None,
        duration_seconds: 1.,
        width: 30,
        height: 30,
        size: 4,
    });
    let task = store.save(task).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/api/resolve", listener.local_addr()?);
    let app = api::router(AppState {
        publisher: Default::default(),
        config: Arc::new(config),
        store: store.clone(),
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = Client::builder().no_proxy().build()?;
    let mut request = json!({"link":"https://www.douyin.com/?modal_id=1234567890123456789","rights_confirmed":false,"selected":[task.id]});
    assert_eq!(
        http.post(&url).json(&request).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    request["rights_confirmed"] = json!(true);
    let imported = http
        .post(&url)
        .json(&request)
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(imported.id, task.id);
    assert_eq!(imported.updated_at, task.updated_at);
    assert_eq!(store.list().await.len(), 1);
    server.abort();
    Ok(())
}

#[tokio::test]
async fn covers_and_latest_copy_survive_local_export() -> anyhow::Result<()> {
    let root = TestRoot(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    let config = Config {
        data_dir: root.0.clone(),
        ffmpeg_command: String::new(),
        ffprobe_command: String::new(),
        upload_max_bytes: 1024 * 1024,
    };
    config.prepare().await?;
    let path = root.0.join("tasks.json");
    let store = TaskStore::load(path.clone()).await?;
    let mut task = VideoTask::new(Stage::Imported, "旧标题".to_owned());
    let src = root.0.join("media/video.mp4");
    tokio::fs::write(&src, b"local video bytes").await?;
    task.file_path = Some(src.display().to_string());
    let task = store.save(task).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/api/tasks/{}", listener.local_addr()?, task.id);
    let app = api::router(AppState {
        publisher: Default::default(),
        config: Arc::new(config),
        store: store.clone(),
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = Client::builder().no_proxy().build()?;
    let covers = format!("{url}/covers");
    let upload = |wide| {
        Form::new()
            .part("3x4", Part::bytes(png(30, 40)))
            .part("4x3", Part::bytes(wide))
    };
    let invalid = http
        .post(&covers)
        .multipart(upload(png(30, 40)))
        .send()
        .await?;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    assert!(store.get(&task.id).await.unwrap().covers.is_empty());
    let saved = http
        .post(&covers)
        .multipart(upload(png(40, 30)))
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(saved.covers.len(), 2);
    assert!(store.save(task.clone()).await.is_err());
    let endpoint = format!("{url}/publish");
    let mut params = json!({"rights_confirmed":false,"platforms":["douyin"],"creative_statement":"none","metadata":{"title":" 新标题 ","description":"正文\n出处","tags":["#校园 #校徽","校园"]}});
    assert_eq!(
        http.post(&endpoint).json(&params).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    params["rights_confirmed"] = json!(true);
    params["expected_updated_at"] = json!(task.updated_at);
    assert_eq!(
        http.post(&endpoint).json(&params).send().await?.status(),
        StatusCode::CONFLICT
    );
    params["expected_updated_at"] = json!(saved.updated_at);
    let result = http
        .post(&endpoint)
        .json(&params)
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(result.stage, Stage::Packaged);
    let manifest = result.publish_manifest.unwrap();
    assert_eq!(manifest.covers.len(), 2);
    assert_eq!(manifest.creative_statement, "none");
    assert_eq!(manifest.tags, ["校园", "校徽"]);
    let pkg = format!("{url}/package");
    assert_eq!(
        http.get(format!("{pkg}/caption.txt"))
            .send()
            .await?
            .text()
            .await?,
        "新标题\n正文\n出处\n#校园 #校徽"
    );
    assert_eq!(
        http.get(format!("{pkg}/cover-4x3.png"))
            .send()
            .await?
            .bytes()
            .await?,
        png(40, 30)
    );
    let partial = http
        .get(format!("{pkg}/video.mp4"))
        .header("Range", "bytes=0-4")
        .send()
        .await?;
    assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(partial.bytes().await?, "local");
    assert_eq!(
        http.get(format!("{pkg}/other.png")).send().await?.status(),
        StatusCode::NOT_FOUND
    );
    let meta = format!("{url}/metadata");
    let same = http
        .post(&meta)
        .json(&params["metadata"])
        .send()
        .await?
        .json::<VideoTask>()
        .await?;
    assert_eq!(same.stage, Stage::Packaged);
    params["metadata"]["title"] = json!("再次修改");
    let changed = http
        .post(&meta)
        .json(&params["metadata"])
        .send()
        .await?
        .json::<VideoTask>()
        .await?;
    assert!(changed.publish_manifest.is_none());
    assert_eq!(
        http.get(format!("{pkg}/manifest.json"))
            .send()
            .await?
            .status(),
        StatusCode::NOT_FOUND
    );
    let reloaded = TaskStore::load(path).await?.get(&task.id).await.unwrap();
    assert_eq!(reloaded.covers, saved.covers);
    assert_eq!(reloaded.title, "再次修改");
    assert!(
        PathBuf::from(result.package_dir.unwrap())
            .join("manifest.json")
            .is_file()
    );
    server.abort();
    Ok(())
}

#[test]
fn legacy_records_with_no_covers_are_still_readable() {
    let task = VideoTask::new(Stage::Packaged, "旧任务".into());
    let mut old = serde_json::to_value(&task).unwrap();
    old.as_object_mut().unwrap().remove("covers");
    old["publish_manifest"] = json!({
        "schema":"frameflow.publish-package.v1","task_id":task.id,"created_at":task.created_at,
        "video_file":"video.mp4","video_bytes":1024,"platforms":["douyin"],"title":"旧任务",
        "description":"","tags":[],"creative_statement":"none","rights_confirmed":true
    });
    let restored = serde_json::from_value::<VideoTask>(old).unwrap();
    assert!(restored.covers.is_empty());
    let manifest = restored.publish_manifest.unwrap();
    assert!(
        manifest.revision.is_none()
            && manifest.covers.is_empty()
            && manifest.caption_file.is_none()
    );
}

// Opt in on machines with FFmpeg, FFprobe and libx264. Only generated
// fixtures are used. CI can run the other workflow tests without codecs.
#[tokio::test]
#[ignore = "requires FFmpeg, FFprobe and libx264"]
async fn shot_plan_exports_a_separate_silent_cut() -> anyhow::Result<()> {
    use crate::models::{Shot, VideoAnalysis};
    let root = TestRoot(
        std::env::current_dir()?
            .join("target")
            .join(uuid::Uuid::new_v4().to_string()),
    );
    let mut cfg = Config::from_env()?;
    cfg.data_dir = root.0.clone();
    cfg.prepare().await?;
    let path = root.0.join("tasks.json");
    let store = TaskStore::load(path.clone()).await?;
    let mut task = VideoTask::new(Stage::Analyzed, "参考".to_owned());
    // The reference itself is deliberately absent. No frames or audio from it
    // are needed to render a complete plan.
    task.analysis = Some(VideoAnalysis {
        schema: "frameflow.analysis.v1".into(),
        source_file: "reference.mp4".into(),
        duration_seconds: 1.1,
        width: 640,
        height: 360,
        frame_rate: Some(30.),
        video_codec: None,
        has_audio: true,
        audio: None,
        scene_threshold: 0.24,
        min_shot_seconds: 0.45,
        shots: vec![
            Shot {
                index: 1,
                start_seconds: 0.,
                end_seconds: 0.55,
                duration_seconds: 0.55,
                keyframe_file: "shot-0001.jpg".into(),
            },
            Shot {
                index: 2,
                start_seconds: 0.55,
                end_seconds: 1.1,
                duration_seconds: 0.55,
                keyframe_file: "shot-0002.jpg".into(),
            },
        ],
    });
    let task = store.save(task).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}/api", listener.local_addr()?);
    let api = format!("{base}/tasks/{}", task.id);
    let app = api::router(AppState {
        publisher: Default::default(),
        config: Arc::new(cfg.clone()),
        store: store.clone(),
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = Client::builder().no_proxy().build()?;
    let upload = |confirmed: bool| {
        http.post(format!("{base}/materials")).multipart(
            Form::new()
                .text("rights_confirmed", confirmed.to_string())
                .text("credit", "synthetic")
                .part("file", Part::bytes(png(36, 48)).file_name("sky.png")),
        )
    };
    assert_eq!(
        upload(false).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    assert!(
        std::fs::read_dir(root.0.join("materials"))?
            .next()
            .is_none()
    );
    let item = upload(true)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    let id = item["id"].as_str().unwrap();
    let url = format!("{api}/shot-plan");
    let mut plan = json!({"expected_updated_at":task.updated_at,
        "choices":[{"index":1,"material_id":id},{"index":2,"material_id":null}]});
    let partial = http
        .post(&url)
        .json(&plan)
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(
        http.post(&url).json(&plan).send().await?.status(),
        StatusCode::CONFLICT
    );
    let cut = |t: &VideoTask, rights: bool| {
        http.post(format!("{api}/montage")).json(&json!({
        "aspect":"square","rights_confirmed":rights,"expected_updated_at":t.updated_at}))
    };
    assert_eq!(
        cut(&partial, true).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    plan["expected_updated_at"] = json!(partial.updated_at);
    plan["choices"][1]["material_id"] = json!(id);
    let full = http
        .post(&url)
        .json(&plan)
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(
        cut(&full, false).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    let child = cut(&full, true)
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_ne!(child.id, task.id);
    let mut done = child;
    for _ in 0..300 {
        if done.stage != Stage::Rendering {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        done = store.get(&done.id).await.unwrap();
    }
    assert_eq!(done.stage, Stage::Ready, "{:?}", done.last_error);
    let output = tokio::process::Command::new(&cfg.ffprobe_command)
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=codec_type,nb_read_frames,width",
            "-of",
            "json",
        ])
        .arg(done.file_path.as_ref().unwrap())
        .output()
        .await?;
    let probe: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(probe["streams"].as_array().unwrap().len(), 1);
    assert_eq!(probe["streams"][0]["nb_read_frames"], "33");
    assert_eq!(probe["streams"][0]["width"], 1080);
    let exported = http
        .post(format!("{base}/tasks/{}/publish", done.id))
        .json(&json!({"platforms":["douyin"],"rights_confirmed":true}))
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(
        exported.publish_manifest.unwrap().montage.unwrap().clips[0].credit,
        "synthetic"
    );
    let restored = TaskStore::load(path).await?.get(&task.id).await.unwrap();
    assert_eq!(restored.shot_plan.len(), 2);
    assert!(restored.publish_manifest.is_none() && restored.rendered_path.is_none());
    server.abort();
    Ok(())
}
