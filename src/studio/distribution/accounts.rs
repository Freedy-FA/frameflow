use super::{Answer, AppState, browser};
use anyhow::{Context, Result, ensure};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use tokio::{fs, io::AsyncWriteExt, sync::Mutex};
use uuid::Uuid;

/// Serialize work within each browser profile. Other accounts can still be managed
/// while a large video uploads. Browser handles never go to the task file.
#[derive(Default)]
pub(crate) struct Publisher {
    roster: Mutex<()>,
    browsers: Mutex<HashMap<Uuid, Arc<Mutex<browser::Browser>>>>,
    pub(super) cancelled: tokio::sync::Notify,
    #[cfg(test)]
    pub(super) fixture: std::sync::OnceLock<&'static str>,
}

impl Publisher {
    pub(super) fn creator(&self, platform: &str) -> Result<super::sites::Site> {
        let site = super::site(platform)?;
        #[cfg(test)]
        if let Some(url) = self.fixture.get() {
            return Ok(super::sites::Site {
                upload: url,
                ..site
            });
        }
        Ok(site)
    }

    pub(super) async fn handle(&self, id: Uuid) -> Arc<Mutex<browser::Browser>> {
        self.browsers.lock().await.entry(id).or_default().clone()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Account {
    pub id: Uuid,
    pub platform: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct New {
    platform: String,
    label: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    label: String,
    enabled: bool,
}

fn path(s: &AppState) -> PathBuf {
    s.config.data_dir.join("publish-accounts.json")
}
pub(super) fn profile(s: &AppState, id: Uuid) -> PathBuf {
    s.config
        .data_dir
        .join("publish-profiles")
        .join(id.to_string())
}

async fn read(s: &AppState) -> Result<Vec<Account>> {
    match fs::read(path(s)).await {
        Ok(bytes) => serde_json::from_slice(&bytes).context("分发账号文件损坏，未覆盖已有文件"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e).context("读取分发账号失败"),
    }
}

async fn write(s: &AppState, rows: &[Account]) -> Result<()> {
    let tmp = path(s).with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut f = options.open(&tmp).await?;
    let result = async {
        f.write_all(&serde_json::to_vec_pretty(rows)?).await?;
        f.sync_all().await?;
        drop(f);
        fs::rename(&tmp, path(s)).await.context("保存分发账号失败")
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(tmp).await;
    }
    result
}

pub(super) async fn active(s: &AppState, id: Uuid) -> Result<Account> {
    let a = read(s)
        .await?
        .into_iter()
        .find(|a| a.id == id)
        .context("找不到分发账号，请刷新列表")?;
    ensure!(a.enabled, "账号已停用，请重新选择");
    Ok(a)
}

fn validate_label(rows: &[Account], a: &Account) -> Result<()> {
    ensure!(
        !a.label.is_empty() && a.label.chars().count() <= 40 && !a.label.contains(char::is_control),
        "请填写 1–40 字的账号备注"
    );
    ensure!(
        !rows.iter().any(|b| b.id != a.id
            && b.platform == a.platform
            && b.label.to_lowercase() == a.label.to_lowercase()),
        "同一平台已有此备注，请用不同的名字区分账号"
    );
    Ok(())
}

pub(super) async fn list(State(s): State<AppState>) -> Answer<Value> {
    let rows = read(&s).await?;
    let platforms = crate::publish::PLATFORMS.map(|(code, name)| json!({"code":code,"name":name}));
    Ok(Json(
        json!({"accounts":rows,"platforms":platforms,"browser_available":browser::executable().is_some()}),
    ))
}

pub(super) async fn add(State(s): State<AppState>, Json(n): Json<New>) -> Answer<Account> {
    super::site(&n.platform)?;
    let _guard = s.publisher.roster.lock().await;
    let mut rows = read(&s).await?;
    let account = Account {
        id: Uuid::new_v4(),
        platform: n.platform,
        label: n.label.trim().to_owned(),
        enabled: true,
    };
    validate_label(&rows, &account)?;
    rows.push(account.clone());
    write(&s, &rows).await?;
    Ok(Json(account))
}

async fn idle(s: &AppState, id: Uuid) -> Result<()> {
    ensure!(
        !s.store.list().await.iter().any(|t| t.deliveries.iter().any(
            |d| d.account_id == Some(id) && matches!(d.status.as_str(), "waiting" | "sending")
        )),
        "此账号还有进行中的分发任务"
    );
    Ok(())
}

pub(super) async fn edit(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(n): Json<Edit>,
) -> Answer<Account> {
    let _guard = s.publisher.roster.lock().await;
    idle(&s, id).await?;
    let mut rows = read(&s).await?;
    let row = rows.iter_mut().find(|a| a.id == id).context("账号不存在")?;
    row.enabled = n.enabled;
    row.label = n.label.trim().to_owned();
    let account = row.clone();
    validate_label(&rows, &account)?;
    write(&s, &rows).await?;
    Ok(Json(account))
}

pub(super) async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> Answer<Value> {
    let _guard = s.publisher.roster.lock().await;
    idle(&s, id).await?;
    let mut rows = read(&s).await?;
    let i = rows.iter().position(|r| r.id == id).context("账号不存在")?;
    let handle = s.publisher.handle(id).await;
    let mut browser = handle.try_lock().context("该账号正在操作，请稍后再试")?;
    if browser.running()? {
        return Err(anyhow::anyhow!("请先关闭该账号的独立浏览器窗口").into());
    }
    // Removal detaches a profile. Never recursively delete a user's browser files.
    rows.remove(i);
    write(&s, &rows).await?;
    Ok(Json(json!({"removed":id})))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Page {
    Login,
    Check,
    Manage,
}

pub(super) async fn open(
    State(s): State<AppState>,
    Path((id, page)): Path<(Uuid, Page)>,
) -> Answer<Value> {
    active(&s, id).await?;
    let handle = s.publisher.handle(id).await;
    let mut browser = handle.try_lock().context("此账号正在分发，请稍后再试")?;
    let account = active(&s, id).await?;
    let site = super::site(&account.platform)?;
    let url = match page {
        Page::Login => site.home,
        Page::Manage => site.manage,
        Page::Check => {
            let mut tab = browser
                .new_page(&profile(&s, id), site.upload, None)
                .await?;
            super::driver::check_upload_page(&mut tab, &site, &account.platform).await?;
            return Ok(Json(json!({"opened":true,"upload_available":true})));
        }
    };
    browser.open(&profile(&s, id), url).await?;
    Ok(Json(json!({"opened":true})))
}
