use super::*;
use crate::{config::Config, store::TaskStore};
use axum::response::Html;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use tokio::{fs, net::TcpListener};

fn example(mode: Mode, platform: &str) -> Delivery {
    Delivery {
        account_id: Some(Uuid::new_v4()),
        label: "测试".into(),
        platform: platform.into(),
        mode,
        creative_statement: Statement::AiGenerated,
        status: "waiting".into(),
        message: String::new(),
        title: Some("本机试片".into()),
        description: None,
        tags: None,
        job_id: Some(Uuid::new_v4().to_string()),
        work_url: None,
        draft: None,
        created_at: None,
        updated_at: None,
    }
}

async fn state() -> Result<(PathBuf, AppState)> {
    let root = std::env::temp_dir().join(format!("ff-publication-{}", Uuid::new_v4()));
    let config = Config {
        data_dir: root.clone(),
        ffmpeg_command: String::new(),
        ffprobe_command: String::new(),
        upload_max_bytes: 32,
    };
    config.prepare().await?;
    Ok((
        root.clone(),
        AppState {
            config: Arc::new(config),
            store: TaskStore::load(root.join("tasks.json")).await?,
            publisher: Default::default(),
        },
    ))
}

#[test]
fn interrupted_render_releases_queued_accounts() {
    let mut task = VideoTask::new(Stage::Rendering, "测试成片".into());
    task.deliveries.push(example(Mode::Publish, "douyin"));
    assert!(has_unfinished_deliveries(&task));
    interrupt(&mut task);
    assert_eq!(task.stage, Stage::Failed);
    assert_eq!(task.deliveries[0].status, "failed");
    assert!(!has_unfinished_deliveries(&task));
}

#[test]
fn legacy_history_survives_and_interrupted_sends_do_not_replay() {
    let mut task = VideoTask::new(Stage::Distributing, "旧任务".into());
    task.deliveries.push(
        serde_json::from_value(
            json!({"platform":"douyin","phone":"旧备注","status":"success",
        "message":"此前已提交","draft":false,"job_id":"foreign"}),
        )
        .unwrap(),
    );
    let mut sending = example(Mode::Publish, "douyin");
    sending.status = "sending".into();
    task.deliveries.push(sending);
    task.deliveries.push(example(Mode::Draft, "kuaishou"));
    interrupt(&mut task);
    let task: VideoTask = serde_json::from_slice(&serde_json::to_vec(&task).unwrap()).unwrap();
    assert_eq!(task.deliveries[0].label, "旧备注");
    assert!(task.deliveries[0].account_id.is_none());
    assert_eq!(task.deliveries[0].status, "success");
    assert_eq!(task.deliveries[1].status, "unknown");
    assert!(task.deliveries[1].pending());
    assert_eq!(task.deliveries[2].status, "failed");
}

#[tokio::test]
async fn account_registry_and_resolution_guards() -> Result<()> {
    let (root, s) = state().await?;
    let app = crate::api::router(s.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/api/studio", listener.local_addr()?);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build()?;
    let post = |path: &str, data: Value| {
        client
            .post(format!("{url}/{path}"))
            .header("X-Frameflow", "studio")
            .json(&data)
            .send()
    };
    let addr = format!("{url}/accounts");
    assert_eq!(client.get(&addr).send().await?.status(), 403);
    let bad = json!({"platform":"douyin","label":"测试","url":"http://127.0.0.1:8080"});
    assert!(post("accounts", bad).await?.status().is_client_error());
    let one = json!({"platform":"douyin","label":"测试"});
    let a: Value = post("accounts", one.clone())
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert!(post("accounts", one).await?.status().is_client_error());
    let other: Value = post("accounts", json!({"platform":"douyin","label":"副号"}))
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_ne!(a["id"], other["id"]);
    let registry = fs::read_to_string(root.join("publish-accounts.json")).await?;
    assert!(!registry.contains("token") && !registry.contains("cookie"));
    let target = json!({"platform":"douyin","label":"测试","account_id":a["id"]});
    let body = json!({"targets":[target],"rights_confirmed":true,"confirm_publish":true});
    let ok: Submit = serde_json::from_value(body.clone())?;
    let mut task = VideoTask::new(Stage::Imported, "标题".into());
    let mut rows = ok.validate(&s, &task).await?;
    assert_eq!(rows[0].mode, Mode::Assist);
    for status in [
        "waiting",
        "sending",
        "unknown",
        "review",
        "success",
        "submitted",
        "draft",
    ] {
        rows[0].status = status.into();
        task.deliveries.clone_from(&rows);
        assert!(ok.validate(&s, &task).await.is_err());
    }
    task.deliveries.clear();
    let mut invalid = body.clone();
    invalid["targets"] = json!([target, target]);
    let invalid: Submit = serde_json::from_value(invalid)?;
    assert!(invalid.validate(&s, &task).await.is_err());
    // Preview and validate the copy for each destination independently.
    let mut long = task.clone();
    long.title = "长".repeat(40);
    long.description = "通用简介".into();
    long.tags = vec!["通用".into()];
    assert!(ok.validate(&s, &long).await.is_err());
    let mut custom = body.clone();
    custom["targets"][0]["title"] = json!("单独的标题");
    custom["targets"][0]["tags"] = json!([]);
    let changed: Submit = serde_json::from_value(custom)?;
    let copy = changed.validate(&s, &long).await?.remove(0);
    assert_eq!(copy.title.as_deref(), Some("单独的标题"));
    assert_eq!(copy.description.as_deref(), Some("通用简介"));
    assert_eq!(copy.tags, Some(vec![]));
    assert_eq!(long.title.chars().count(), 40);
    assert_eq!(long.tags, ["通用"]);
    task.file_path = Some("test.mp4".into());
    rows[0].status = "unknown".into();
    task.deliveries = rows;
    let task = s.store.save(task).await?;
    let route = format!("{}/receipts/{}", task.id, task.deliveries[0].job()?);
    let mut req =
        json!({"result":"success","verified":false,"expected_updated_at":task.updated_at});
    assert_eq!(post(&route, req.clone()).await?.status(), 400);
    req["verified"] = json!(true);
    req["work_url"] = json!("https://www.bilibili.com/video/test");
    assert_eq!(post(&route, req.clone()).await?.status(), 400);
    req["work_url"] = json!("https://www.douyin.com/video/123?private=123");
    let done: VideoTask = post(&route, req.clone())
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(
        done.deliveries[0].work_url.as_deref(),
        Some("https://www.douyin.com/video/123")
    );
    assert_eq!(post(&route, req).await?.status(), 400);
    let again: Value = client
        .get(&addr)
        .header("X-Frameflow", "studio")
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(again["accounts"].as_array().unwrap().len(), 2);
    // Hold the sole browser slot, enqueue two jobs, and cancel both while the
    // first is waiting for the slot. No browser or network access is possible.
    let first = Uuid::parse_str(a["id"].as_str().unwrap())?;
    let second = Uuid::parse_str(other["id"].as_str().unwrap())?;
    let first_browser = s.publisher.handle(first).await;
    let second_browser = s.publisher.handle(second).await;
    let _locked = first_browser.lock().await;
    let _locked2 = second_browser.lock().await;
    let mut queued = VideoTask::new(Stage::Imported, "本地视频".into());
    let file = root.join("media/queued.mp4");
    fs::write(&file, b"fixture").await?;
    queued.file_path = Some(file.display().to_string());
    let queued = s.store.save(queued).await?;
    let mut request = body.clone();
    request["expected_updated_at"] = json!(queued.updated_at);
    request["targets"][0]["description"] = json!("账号 1");
    request["targets"].as_array_mut().unwrap().push(json!({
        "account_id":second,"platform":"douyin","label":"副号","title":"账号 2 的标题"
    }));
    let dispatch_url = format!("{}/dispatch", queued.id);
    let submitted: VideoTask = post(&dispatch_url, request.clone())
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(post(&dispatch_url, request).await?.status(), 400);
    assert_eq!(
        submitted.deliveries[0].description.as_deref(),
        Some("账号 1")
    );
    assert_eq!(
        submitted.deliveries[1].title.as_deref(),
        Some("账号 2 的标题")
    );
    assert!(submitted.description.is_empty());
    let filtered: Value = client
        .get(format!("{url}/deliveries?account_id={second}"))
        .header("X-Frameflow", "studio")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(filtered.as_array().unwrap().len(), 1);
    assert_eq!(filtered[0]["deliveries"].as_array().unwrap().len(), 1);
    assert!(filtered[0].get("file_path").is_none());
    for row in submitted.deliveries.iter().rev() {
        let cancel_url = format!("{}/deliveries/{}/cancel", queued.id, row.job()?);
        post(&cancel_url, json!({})).await?.error_for_status()?;
        assert_eq!(post(&cancel_url, json!({})).await?.status(), 400);
    }
    let finished = tokio::time::timeout(std::time::Duration::from_secs(4), async {
        loop {
            let t = s.store.get(&queued.id).await.unwrap();
            if t.stage != Stage::Distributing {
                break t;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await?;
    assert!(finished.deliveries.iter().all(|d| d.status == "cancelled"));
    assert!(ok.validate(&s, &finished).await.is_ok());
    assert!(!root.join("publish-profiles").exists());
    drop((_locked, _locked2));
    let path = format!("{addr}/{}", a["id"].as_str().unwrap());
    client
        .put(&path)
        .header("X-Frameflow", "studio")
        .json(&json!({"label":"改名","enabled":false}))
        .send()
        .await?
        .error_for_status()?;
    let fresh = VideoTask::new(Stage::Imported, "标题".into());
    assert!(ok.validate(&s, &fresh).await.is_err());
    client
        .delete(&path)
        .header("X-Frameflow", "studio")
        .send()
        .await?
        .error_for_status()?;
    server.abort();
    fs::remove_dir_all(root).await?;
    Ok(())
}

#[tokio::test]
async fn media_selection_prefers_render_and_stays_in_workspace() -> Result<()> {
    let (root, s) = state().await?;
    let mut task = VideoTask::new(Stage::Imported, "本机试片".into());
    task.file_path = Some(root.join("media/missing.mp4").display().to_string());
    let output = root.join("renders/render.mp4");
    fs::write(&output, b"test").await?;
    task.rendered_path = Some(output.display().to_string());
    driver::Media::load(&s, &task).await?;
    task.rendered_path = Some(
        root.join("media/../renders/render.mp4")
            .display()
            .to_string(),
    );
    assert!(driver::Media::load(&s, &task).await.is_err());
    fs::remove_dir_all(root).await?;
    Ok(())
}

// A real Chromium process, but only a local synthetic creator form. Neither
// the fixture URL nor headless operation is configurable in production.
#[tokio::test]
#[ignore = "requires an installed Chrome or Edge"]
async fn isolated_browser_uploads_and_verifies_receipts() -> Result<()> {
    let (root, s) = state().await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let router = Router::new().route(
        "/{case}",
        get(|| async { Html(include_str!("../../../tests/creator_fixture.html")) }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let file = root.join("media/demo.mp4");
    fs::write(&file, b"offline test video").await?;
    let mut task = VideoTask::new(Stage::Imported, "本机试片".into());
    task.file_path = Some(file.display().to_string());
    task.description = "本机测试\n含引号\"".into();
    task.tags = vec!["山海".into(), "远方".into()];
    for ratio in ["3x4", "4x3"] {
        let cover = crate::models::Cover {
            file: format!("{}.png", Uuid::new_v4()),
            ratio: ratio.into(),
            width: 3,
            height: 4,
        };
        let path = crate::covers::path(&root, &task.id, &cover)?;
        fs::create_dir_all(path.parent().unwrap()).await?;
        fs::write(path, b"fixture").await?;
        task.covers.push(cover);
    }
    let media = driver::Media::load(&s, &task).await?;
    let mut b = browser::Browser::default();
    b.headless = true;
    let profile = root.join("profiles").join(Uuid::new_v4().to_string());
    let mut tests = vec![
        ("assist", "douyin", Mode::Assist, "review"),
        ("draft", "douyin", Mode::Draft, "draft"),
        ("login", "bilibili", Mode::Publish, "failed"),
        ("wrong_title", "douyin", Mode::Publish, "review"),
        ("missing_statement", "douyin", Mode::Publish, "review"),
        ("duplicate_buttons", "douyin", Mode::Publish, "review"),
        ("pending", "douyin", Mode::Publish, "submitted"),
        ("no_draft", "douyin", Mode::Draft, "review"),
        ("old_notice", "douyin", Mode::Publish, "review"),
        ("swap_video", "douyin", Mode::Publish, "review"),
        ("swap_cover", "douyin", Mode::Publish, "review"),
        ("late_error", "douyin", Mode::Publish, "review"),
        ("no_label", "douyin", Mode::Publish, "success"),
        ("ai_selected", "douyin", Mode::Publish, "review"),
        ("user_copy", "douyin", Mode::Publish, "success"),
    ];
    tests.extend(
        crate::publish::PLATFORMS
            .iter()
            .map(|(code, _)| (*code, *code, Mode::Publish, "success")),
    );
    for (case, platform, mode, expected) in tests {
        let mut d = example(mode, platform);
        if matches!(case, "no_label" | "ai_selected") {
            d.creative_statement = Statement::None;
        }
        if case == "user_copy" {
            d.title = Some("视频处理中".into());
            d.description = Some("扫码登录和上传中".into());
            d.tags = Some(vec![]);
        }
        let site = sites::Site {
            upload: Box::leak(format!("{url}/{case}").into_boxed_str()),
            ..site(platform)?
        };
        let mut tab = b.new_page(&profile, site.upload, Some(d.job()?)).await?;
        if case == "assist" {
            driver::check_upload_page(&mut tab, &site, platform).await?;
            assert_eq!(tab.fixture().await?["file"], Value::Null);
        }
        let mut touched = false;
        let result = driver::deliver(&mut tab, &site, &media, &mut d, &mut touched).await;
        if case == "login" {
            assert!(!touched);
            assert!(result.unwrap_err().to_string().contains("登录"));
            continue;
        }
        result?;
        assert!(touched);
        assert_eq!(d.status, expected, "{case}: {}", d.message);
        let mut live = b.resume(d.job()?).await?;
        let observed = live.fixture().await?;
        assert_eq!(
            observed["clicks"],
            if expected == "review" { 0 } else { 1 },
            "{case}: {observed}"
        );
        assert_eq!(observed["file"], "demo.mp4");
        assert_eq!(observed["ok"], true, "{case}: {observed}");
        if matches!(case, "assist" | "old_notice" | "swap_video" | "late_error") {
            assert!(!driver::check_result(&mut live, &site, &mut d).await?);
        }
        println!("PASS {case} {}", d.status);
    }
    b.close().await;
    queued_browser_flow(&s, task, &url).await?;
    server.abort();
    fs::remove_dir_all(root).await?;
    Ok(())
}

// Use the actual HTTP dispatcher and queue against a loopback creator page.
// The profile for the second account must never be opened, even briefly.
async fn queued_browser_flow(s: &AppState, task: VideoTask, fixture: &str) -> Result<()> {
    use tokio::time::{Duration, sleep, timeout};
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/api/studio", listener.local_addr()?);
    s.publisher
        .fixture
        .set(Box::leak(format!("{fixture}/douyin").into_boxed_str()))
        .unwrap();
    let app = crate::api::router(s.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build()?;
    let post = |path: &str, data: Value| {
        client
            .post(format!("{url}/{path}"))
            .header("X-Frameflow", "studio")
            .json(&data)
            .send()
    };
    let mut targets = vec![];
    for label in ["主号", "副号"] {
        let account: Value = post("accounts", json!({"platform":"douyin","label":label}))
            .await?
            .error_for_status()?
            .json()
            .await?;
        let id = Uuid::parse_str(account["id"].as_str().unwrap())?;
        s.publisher.handle(id).await.lock().await.headless = true;
        targets.push(json!({"account_id":id,"platform":"douyin","label":label}));
    }
    let mut task = task;
    task.title = "通用标题".into();
    targets[0]["title"] = json!("本机试片");
    let task = s.store.save(task).await?;
    let id = &task.id;
    let req = json!({"mode":"assist","targets":targets,"confirm_publish":true,
        "rights_confirmed":true,"expected_updated_at":task.updated_at});
    let queued: VideoTask = post(&format!("{id}/dispatch"), req.clone())
        .await?
        .error_for_status()?
        .json()
        .await?;
    let wait = |status: &'static str| async move {
        timeout(Duration::from_secs(40), async {
            loop {
                let t = s.store.get(id).await.unwrap();
                if t.deliveries[0].status == status
                    && (status == "sending" || t.stage != Stage::Distributing)
                {
                    break t;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
    };
    wait("sending").await?;
    let job = queued.deliveries[0].job()?;
    let later = queued.deliveries[1].job()?;
    assert_eq!(
        post(&format!("{id}/deliveries/{job}/cancel"), json!({}))
            .await?
            .status(),
        400
    );
    post(&format!("{id}/deliveries/{later}/cancel"), json!({}))
        .await?
        .error_for_status()?;
    let reviewed = wait("review").await?;
    assert_eq!(reviewed.deliveries[1].status, "cancelled");
    assert!(!accounts::profile(s, queued.deliveries[1].account_id.unwrap()).exists());
    let handle = s
        .publisher
        .handle(queued.deliveries[0].account_id.unwrap())
        .await;
    let mut tab = handle.lock().await.resume(job).await?;
    let observed = tab.fixture().await?;
    assert_eq!(observed["ok"], true);
    assert_eq!(observed["clicks"], 0);
    tab.submit_fixture().await?;
    let resolved: VideoTask = post(&format!("{id}/receipts"), json!({}))
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(resolved.deliveries[0].status, "success");
    assert_eq!(resolved.deliveries[1].status, "cancelled");
    assert_eq!(resolved.title, "通用标题");
    let mut duplicate = req;
    duplicate["expected_updated_at"] = json!(resolved.updated_at);
    assert_eq!(
        post(&format!("{id}/dispatch"), duplicate).await?.status(),
        400
    );
    assert_eq!(tab.fixture().await?["clicks"], 1);
    let reloaded = TaskStore::load(s.config.data_dir.join("tasks.json"))
        .await?
        .get(id)
        .await
        .unwrap();
    assert_eq!(reloaded.deliveries[0].status, "success");
    assert_eq!(reloaded.deliveries[1].status, "cancelled");
    handle.lock().await.close().await;
    server.abort();
    println!(
        "PASS two-account HTTP dispatch, cancel while sending, manual submission, refresh, no replay"
    );
    Ok(())
}
