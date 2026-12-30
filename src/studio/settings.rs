use anyhow::{Context, Result, ensure};
use reqwest::{Client, Url, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::{fs, io::AsyncWriteExt};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Settings {
    pub base_url: String,
    pub api_key: String,
    pub vision: String,
    pub text: String,
    pub reasoning_effort: String,
    pub asr: String,
    pub listening: String,
    pub speech: String,
    pub voice: String,
    pub image: String,
    pub video: String,
}

pub(super) fn http(local: bool) -> Result<Client> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .redirect(Policy::none());
    if local {
        builder = builder.no_proxy();
    }
    builder.build().context("无法创建 HTTP 客户端")
}

fn endpoint(value: &str) -> Result<String> {
    if value.trim().is_empty() {
        return Ok(String::new());
    }
    let url = Url::parse(value.trim()).context("接口地址无效")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    ensure!(
        url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.query().is_none()
            && (url.scheme() == "https" || (local && url.scheme() == "http")),
        "请填写 HTTPS 接口根地址，本机接口可用 HTTP，不要在地址内放密钥或查询参数"
    );
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

impl Settings {
    pub async fn load(root: &Path) -> Result<Self> {
        let path = root.join("studio.private.json");
        match fs::read(path).await {
            Ok(bytes) => serde_json::from_slice(&decode(&bytes)?)
                .context("本机配置无法读取，请检查 studio.private.json"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                voice: "alloy".into(),
                ..Self::default()
            }),
            Err(_) => anyhow::bail!("读取本机配置失败"),
        }
    }

    pub fn public(&self) -> Value {
        json!({"base_url":self.base_url,"vision":self.vision,"text":self.text,"reasoning_effort":self.reasoning_effort,
        "asr":self.asr,"listening":self.listening,"speech":self.speech,"voice":self.voice,"image":self.image,
        "video":self.video, "has_api_key":!self.api_key.is_empty()})
    }

    pub fn merge(mut self, previous: &Self, clear_api: bool) -> Result<Self> {
        self.base_url = endpoint(&self.base_url)?;
        ensure!(
            matches!(
                self.reasoning_effort.as_str(),
                "" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh"
            ),
            "无效的思考强度"
        );
        for name in [
            &mut self.vision,
            &mut self.text,
            &mut self.asr,
            &mut self.listening,
            &mut self.speech,
            &mut self.voice,
            &mut self.image,
            &mut self.video,
        ] {
            *name = name.trim().to_owned();
            ensure!(
                name.len() <= 180 && !name.contains(char::is_control),
                "请检查模型名或音色"
            );
        }
        ensure!(
            !self.base_url.ends_with("/chat/completions"),
            "请填接口根地址，例如 https://example.com/v1，去掉 /chat/completions"
        );
        self.api_key = self.api_key.trim().to_owned();
        if clear_api {
            self.api_key.clear();
        } else if self.api_key.is_empty() && self.base_url == previous.base_url {
            self.api_key.clone_from(&previous.api_key);
        }
        ensure!(
            self.api_key.len() <= 4096 && !self.api_key.contains(char::is_control),
            "密钥格式错误"
        );
        Ok(self)
    }

    pub async fn save(&self, root: &Path) -> Result<()> {
        let tmp = root.join(format!("studio-{}.private.tmp", uuid::Uuid::new_v4()));
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut f = options.open(&tmp).await?;
        let result = async {
            f.write_all(&encode(&serde_json::to_vec(self)?)?).await?;
            f.sync_all().await?;
            drop(f);
            fs::rename(&tmp, root.join("studio.private.json")).await?;
            Ok(())
        }
        .await;
        if result.is_err() {
            let _ = fs::remove_file(tmp).await;
        }
        result
    }
}

#[cfg(windows)]
fn protect(input: &[u8], seal: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let source = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: The input slice outlives the call. DPAPI allocates the output on
    // success. Copy it into an owned buffer and release it with LocalFree.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &source,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &source,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        ensure!(
            ok != 0 && !out.pbData.is_null(),
            "无法使用当前 Windows 账号保护或读取配置"
        );
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}

fn encode(bytes: &[u8]) -> Result<Vec<u8>> {
    #[cfg(windows)]
    {
        use base64::{Engine, engine::general_purpose::STANDARD};
        Ok(serde_json::to_vec(
            &json!({"dpapi":STANDARD.encode(protect(bytes,true)?)}),
        )?)
    }
    #[cfg(not(windows))]
    Ok(bytes.to_vec())
}
fn decode(bytes: &[u8]) -> Result<Vec<u8>> {
    let obj: Value = serde_json::from_slice(bytes).context("本机配置文件损坏")?;
    if obj.get("dpapi").is_some() {
        #[cfg(windows)]
        {
            use base64::{Engine, engine::general_purpose::STANDARD};
            return protect(
                &STANDARD.decode(obj["dpapi"].as_str().context("无效的配置格式")?)?,
                false,
            );
        }
        #[cfg(not(windows))]
        anyhow::bail!("请用保存配置的 Windows 用户运行工作台");
    }
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_round_trip() {
        let raw = br#"{"api_key":"dummy","reasoning_effort":"xhigh"}"#;
        let encoded = encode(raw).unwrap();
        if cfg!(windows) {
            assert!(!String::from_utf8_lossy(&encoded).contains("dummy"));
        }
        assert_eq!(decode(&encoded).unwrap(), raw);
    }
    #[test]
    fn changing_destinations_never_forwards_old_secrets() {
        let old = Settings {
            api_key: "never-print-this".into(),
            base_url: "https://one.example/v1".into(),
            ..Default::default()
        };
        assert!(!old.public().to_string().contains("never-print"));
        let update = Settings {
            base_url: "https://another.example/v1".into(),
            ..Default::default()
        };
        let new = update.merge(&old, false).unwrap();
        assert!(new.api_key.is_empty());
        let same = Settings {
            base_url: old.base_url.clone(),
            ..Default::default()
        };
        assert_eq!(
            same.clone().merge(&old, false).unwrap().api_key,
            old.api_key
        );
        assert!(same.merge(&old, true).unwrap().api_key.is_empty());
        assert!(endpoint("http://example.org").is_err());
    }
}
