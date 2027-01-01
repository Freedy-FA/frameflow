//! Minimal Chromium client for dedicated frameflow windows and isolated drawing stages.
//! We only connect to the child we launched. Never attach to a user's open
//! default browser or read/export site credentials.
use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs,
    net::TcpStream,
    process::{Child, Command},
    time::{sleep, timeout},
};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};
use uuid::Uuid;

pub(super) fn executable() -> Option<PathBuf> {
    if let Some(file) = env::var_os("FRAMEFLOW_PUBLISH_BROWSER").filter(|v| !v.is_empty()) {
        let file = PathBuf::from(file);
        return (file.is_absolute() && file.is_file()).then_some(file);
    }
    #[cfg(windows)]
    {
        for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(root) = env::var_os(key) {
                for rel in [
                    r"Google\Chrome\Application\chrome.exe",
                    r"Microsoft\Edge\Application\msedge.exe",
                    r"Chromium\Application\chrome.exe",
                ] {
                    let file = PathBuf::from(&root).join(rel);
                    if file.is_file() {
                        return Some(file);
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/google-chrome",
        "/usr/bin/microsoft-edge",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/snap/bin/chromium",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

#[derive(Default)]
pub(super) struct Browser {
    child: Option<Child>,
    endpoint: Option<(u16, String)>,
    tabs: HashMap<Uuid, String>,
    pub headless: bool,
}

fn port_file(text: &str) -> Option<(u16, String)> {
    let mut lines = text.lines();
    let port = lines.next()?.parse::<u16>().ok()?;
    let path = lines.next()?;
    Uuid::parse_str(path.strip_prefix("/devtools/browser/")?).ok()?;
    Some((port, path.to_owned()))
}

pub(super) fn native(path: &Path) -> Result<&str> {
    let s = path.to_str().context("文件路径无法编码")?;
    Ok(s.strip_prefix(r"\\?\").unwrap_or(s))
}

impl Browser {
    pub fn running(&mut self) -> Result<bool> {
        if let Some(child) = &mut self.child
            && child.try_wait()?.is_none()
        {
            return Ok(true);
        }
        self.child = None;
        self.endpoint = None;
        self.tabs.clear();
        Ok(false)
    }

    async fn launch(&mut self, profile: &Path) -> Result<()> {
        if self.running()? {
            ensure!(
                self.endpoint.is_some(),
                "请关闭此账号的独立浏览器窗口再重试"
            );
            return Ok(());
        }
        let executable = executable()
            .context("未找到 Chrome 或 Edge，请安装浏览器或指定 FRAMEFLOW_PUBLISH_BROWSER")?;
        let mut options = fs::DirBuilder::new();
        options.recursive(true);
        #[cfg(unix)]
        options.mode(0o700);
        options
            .create(profile)
            .await
            .context("无法创建独立浏览器目录")?;
        let path = profile.canonicalize()?;
        ensure!(
            path.parent()
                == Some(
                    profile
                        .parent()
                        .context("账号目录无效")?
                        .canonicalize()?
                        .as_path()
                )
                && path.file_name() == profile.file_name(),
            "账号目录无效"
        );
        let port_path = path.join("DevToolsActivePort");
        let previous = fs::read_to_string(&port_path).await.ok();
        let mut cmd = Command::new(executable);
        cmd.arg(format!("--user-data-dir={}", native(&path)?))
            .args([
                "--remote-debugging-address=127.0.0.1",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-mode",
                "--disable-sync",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if self.headless {
            cmd.args([
                "--headless=new",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-gpu",
                "--no-proxy-server",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
            ])
            .kill_on_drop(true);
        }
        let mut child = cmd
            .arg("about:blank")
            .spawn()
            .context("无法启动独立浏览器")?;
        for _ in 0..200 {
            if child.try_wait()?.is_some() {
                bail!("无法打开独立窗口，请关闭此账号上次打开的窗口后重试");
            }
            if let Ok(bytes) = fs::read_to_string(&port_path).await
                && Some(&bytes) != previous.as_ref()
                && let Some(endpoint) = port_file(&bytes)
            {
                self.endpoint = Some(endpoint);
                self.child = Some(child);
                return Ok(());
            }
            sleep(Duration::from_millis(80)).await;
        }
        self.child = Some(child);
        bail!("独立浏览器连接超时，请关闭该账号窗口并检查浏览器设置")
    }

    async fn connect(&mut self) -> Result<Tab> {
        ensure!(self.running()?, "该账号窗口已关闭");
        let (port, path) = self.endpoint.as_ref().context("独立窗口不可用")?;
        let future = async {
            let socket = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, *port)).await?;
            let (ws, _) = client_async(format!("ws://127.0.0.1:{port}{path}"), socket).await?;
            Ok::<_, anyhow::Error>(Tab {
                ws,
                seq: 0,
                session: None,
            })
        };
        timeout(Duration::from_secs(5), future)
            .await
            .context("浏览器未响应")?
            .map_err(|_| anyhow::anyhow!("无法连接本次启动的独立窗口"))
    }

    pub async fn open(&mut self, profile: &Path, url: &str) -> Result<()> {
        self.launch(profile).await?;
        self.connect()
            .await?
            .call("Target.createTarget", json!({"url":url}))
            .await?;
        Ok(())
    }

    pub async fn new_page(&mut self, profile: &Path, url: &str, job: Option<Uuid>) -> Result<Tab> {
        self.launch(profile).await?;
        let mut tab = self.connect().await?;
        let id = tab
            .call("Target.createTarget", json!({"url":"about:blank"}))
            .await?["targetId"]
            .as_str()
            .context("创建发布页失败")?
            .to_owned();
        if let Some(job) = job {
            self.tabs.insert(job, id.clone());
        }
        tab.attach(&id).await?;
        let nav = tab.call("Page.navigate", json!({"url":url})).await?;
        ensure!(nav["errorText"].is_null(), "无法加载创作者平台，请检查网络");
        Ok(tab)
    }

    pub async fn resume(&mut self, job: Uuid) -> Result<Tab> {
        let mut tab = self.connect().await?;
        let id = self.tabs.get(&job).context("发布页已不可用")?;
        tab.attach(id).await?;
        Ok(tab)
    }

    pub async fn close(&mut self) {
        if let Ok(mut tab) = self.connect().await {
            let _ = tab.call("Browser.close", json!({})).await;
        }
        if let Some(mut child) = self.child.take() {
            let _ = timeout(Duration::from_secs(5), child.wait()).await;
        }
    }
}

pub(super) struct Tab {
    ws: WebSocketStream<TcpStream>,
    seq: u64,
    session: Option<String>,
}

/// A separate, ephemeral offline renderer. Never receives a publication profile,
/// a remote URL, a script from the caller or a handle to an existing browser.
pub(in crate::studio) struct DrawingStage {
    browser: Browser,
    tab: Tab,
    _temp: tempfile::TempDir,
}

impl DrawingStage {
    pub async fn open() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let mut browser = Browser {
            headless: true,
            ..Default::default()
        };
        let mut tab = browser
            .new_page(&temp.path().join("stage"), "about:blank", None)
            .await?;
        let init = tab
            .call(
                "Runtime.evaluate",
                json!({
                    "expression":include_str!("../../../web/director/paint.js")
                }),
            )
            .await?;
        ensure!(init.get("exceptionDetails").is_none(), "动画画布初始化失败");
        Ok(Self {
            browser,
            tab,
            _temp: temp,
        })
    }

    pub async fn frames(&mut self, batch: Value) -> Result<Vec<String>> {
        let reply = self
            .tab
            .call(
                "Runtime.evaluate",
                json!({
                    "expression":format!("FrameflowInk.frames({batch})"),
                    "returnByValue":true
                }),
            )
            .await?;
        ensure!(
            reply.get("exceptionDetails").is_none(),
            "画布绘制失败，请检查镜头数据"
        );
        Ok(serde_json::from_value(reply["result"]["value"].clone())?)
    }

    pub async fn close(&mut self) {
        self.browser.close().await;
    }
}

impl Tab {
    #[cfg(test)]
    pub async fn submit_fixture(&mut self) -> Result<()> {
        self.call(
            "Runtime.evaluate",
            json!({"expression":"window.submitFixture()", "returnByValue":true}),
        )
        .await?;
        Ok(())
    }

    #[cfg(test)]
    pub async fn fixture(&mut self) -> Result<Value> {
        let data = self
            .call(
                "Runtime.evaluate",
                json!({"expression":"window.observed()", "returnByValue":true}),
            )
            .await?;
        Ok(data["result"]["value"].clone())
    }
    async fn attach(&mut self, id: &str) -> Result<()> {
        let response = self
            .call(
                "Target.attachToTarget",
                json!({"targetId":id,"flatten":true}),
            )
            .await?;
        self.session = Some(
            response["sessionId"]
                .as_str()
                .context("发布页已关闭")?
                .to_owned(),
        );
        Ok(())
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.seq += 1;
        let mut request = json!({"id":self.seq,"method":method,"params":params});
        if let Some(id) = &self.session {
            request["sessionId"] = json!(id);
        }
        let future = async {
            self.ws
                .send(Message::Text(request.to_string().into()))
                .await?;
            while let Some(message) = self.ws.next().await {
                if let Message::Text(text) = message? {
                    let response: Value = serde_json::from_str(&text)?;
                    if response["id"] == self.seq {
                        ensure!(response.get("error").is_none(), "浏览器未完成操作");
                        return Ok(response["result"].clone());
                    }
                }
            }
            bail!("浏览器窗口已关闭")
        };
        timeout(Duration::from_secs(12), future)
            .await
            .context("浏览器操作超时")?
            .map_err(|_| anyhow::anyhow!("独立发布页不可用，请核对浏览器窗口"))
    }

    async fn evaluate(&mut self, action: &str, args: &Value, by_value: bool) -> Result<Value> {
        // The adapter is compiled into the binary. User data is encoded as JSON,
        // never as executable expressions or CSS.
        let js = format!("({})({},{})", include_str!("form.js"), json!(action), args);
        let response = self
            .call(
                "Runtime.evaluate",
                json!({"expression":js,"returnByValue":by_value,"awaitPromise":true}),
            )
            .await?;
        ensure!(
            response.get("exceptionDetails").is_none(),
            "创作页结构已变化，请人工核对"
        );
        Ok(response["result"].clone())
    }

    pub async fn form(&mut self, action: &str, args: &Value) -> Result<Value> {
        let result = self.evaluate(action, args, true).await?;
        Ok(result["value"].clone())
    }

    pub async fn file(&mut self, slot: &str, args: &Value, path: &Path) -> Result<bool> {
        let input = self.evaluate(slot, args, false).await?;
        let Some(object) = input["objectId"].as_str() else {
            return Ok(false);
        };
        ensure!(input["subtype"] == "node", "找不到上传控件");
        self.call(
            "DOM.setFileInputFiles",
            json!({"objectId":object,"files":[native(path)?]}),
        )
        .await?;
        Ok(true)
    }
}
