use std::path::Path;

use anyhow::{Context, Result, bail};
use reqwest::{Client, multipart};
use serde_json::{Value, json};
use tokio::fs;

#[derive(Clone)]
pub struct FrameflowClient {
    http: Client,
    base_url: String,
}

impl FrameflowClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        let http = Client::builder().build().context("build HTTP client")?;
        Ok(Self { http, base_url })
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        let response = self.http.get(self.url(path)).send().await?;
        self.read_json(response).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        let response = self.http.post(self.url(path)).json(&body).send().await?;
        self.read_json(response).await
    }

    pub async fn video_skills(&self) -> Result<Value> {
        self.studio_get("/api/studio/skills").await
    }

    pub async fn accounts(&self) -> Result<Value> {
        self.studio_get("/api/studio/accounts").await
    }

    pub async fn deliveries(&self, account: Option<uuid::Uuid>) -> Result<Value> {
        let query = account
            .map(|id| format!("?account_id={id}"))
            .unwrap_or_default();
        self.studio_get(&format!("/api/studio/deliveries{query}"))
            .await
    }

    pub async fn cancel_delivery(&self, id: uuid::Uuid, job: uuid::Uuid) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/{id}/deliveries/{job}/cancel"),
            json!({}),
        )
        .await
    }

    pub async fn receipts(&self, id: uuid::Uuid) -> Result<Value> {
        self.studio_post(&format!("/api/studio/{id}/receipts"), json!({}))
            .await
    }

    pub async fn dispatch(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        if request["rights_confirmed"] != true || request["confirm_publish"] != true {
            bail!("rights_confirmed and confirm_publish must both be true to upload this video");
        }
        let ids = request["accounts"]
            .as_array()
            .context("expected account IDs")?;
        if !(1..=16).contains(&ids.len()) {
            bail!("select 1 to 16 distribution accounts");
        }
        if !matches!(
            request["mode"].as_str(),
            Some("assist" | "draft" | "publish")
        ) || !matches!(
            request["creative_statement"].as_str(),
            Some("ai_generated" | "none")
        ) {
            bail!("choose an explicit mode and creative_statement");
        }
        let mut copies = match request.get("copies") {
            None | Some(Value::Null) => Default::default(),
            Some(v) => v
                .as_object()
                .context("expected copies keyed by selected account ID")?
                .clone(),
        };
        let registry = self.accounts().await?;
        let rows = registry["accounts"]
            .as_array()
            .context("invalid account registry")?;
        let mut targets = Vec::new();
        for key in ids {
            let row = rows
                .iter()
                .find(|row| row["id"] == *key && row["enabled"] == true)
                .context("unknown or disabled account, refresh the account list")?;
            let mut target =
                json!({"account_id":key,"platform":row["platform"],"label":row["label"]});
            if let Some(copy) = copies.remove(key.as_str().context("expected account UUID")?) {
                for (field, value) in copy.as_object().context("expected a copy object")? {
                    if !matches!(field.as_str(), "title" | "description" | "tags")
                        || value.is_null()
                    {
                        bail!("only title, description and tags can be customized");
                    }
                    target[field] = value.clone();
                }
            }
            targets.push(target);
        }
        if !copies.is_empty() {
            bail!("copies must only reference selected accounts");
        }
        self.studio_post(
            &format!("/api/studio/{id}/dispatch"),
            json!({
                "expected_updated_at":request["expected_updated_at"], "targets":targets,
                "mode":request["mode"], "creative_statement":request["creative_statement"],
                "rights_confirmed":true, "confirm_publish":true
            }),
        )
        .await
    }

    async fn studio_get(&self, path: &str) -> Result<Value> {
        let response = self
            .http
            .get(self.url(path))
            .header("X-Frameflow", "studio")
            .send()
            .await?;
        self.read_json(response).await
    }

    async fn studio_post(&self, path: &str, body: Value) -> Result<Value> {
        let response = self
            .http
            .post(self.url(path))
            .header("X-Frameflow", "studio")
            .json(&body)
            .send()
            .await?;
        self.read_json(response).await
    }

    pub async fn timelines(&self, id: Option<uuid::Uuid>) -> Result<Value> {
        let path = id.map_or_else(
            || "/api/studio/timelines".to_owned(),
            |id| format!("/api/studio/timelines/{id}"),
        );
        self.studio_get(&path).await
    }

    pub async fn new_timeline(&self, task: uuid::Uuid, original: bool) -> Result<Value> {
        self.studio_post(
            "/api/studio/timelines",
            json!({"kind":"task","id":task,"original":original}),
        )
        .await
    }

    pub async fn edit_timeline(&self, id: uuid::Uuid, changes: Value) -> Result<Value> {
        self.studio_post(&format!("/api/studio/timelines/{id}"), changes)
            .await
    }

    pub async fn suggest_edit(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        self.studio_post(&format!("/api/studio/timelines/{id}/suggest"), request)
            .await
    }

    pub async fn trials(&self, id: uuid::Uuid, trial: Option<uuid::Uuid>) -> Result<Value> {
        let mut path = format!("/api/studio/timelines/{id}/trials");
        if let Some(trial) = trial {
            path.push_str(&format!("/{trial}"));
        }
        self.studio_get(&path).await
    }

    pub async fn compare_trials(
        &self,
        id: uuid::Uuid,
        a: uuid::Uuid,
        b: uuid::Uuid,
    ) -> Result<Value> {
        self.studio_get(&format!(
            "/api/studio/timelines/{id}/trials/{a}/compare/{b}"
        ))
        .await
    }

    pub async fn save_trial(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        self.studio_post(&format!("/api/studio/timelines/{id}/trials"), request)
            .await
    }

    pub async fn inspect_cleanup(&self, id: uuid::Uuid, request: Value) -> Result<Value> {
        self.studio_post(&format!("/api/studio/timelines/{id}/cleanup"), request)
            .await
    }

    pub async fn phrase_timing(
        &self,
        id: uuid::Uuid,
        revision: u64,
        line: u64,
        language: &str,
    ) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/timelines/{id}/phrase"),
            json!({"revision":revision, "line":line, "language":language, "align":true}),
        )
        .await
    }

    pub async fn transcribe_timeline(
        &self,
        id: uuid::Uuid,
        revision: u64,
        language: &str,
    ) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/timelines/{id}/transcribe"),
            json!({"revision":revision,"language":language}),
        )
        .await
    }

    pub async fn export_timeline(&self, id: uuid::Uuid, revision: u64) -> Result<Value> {
        self.studio_post(
            &format!("/api/studio/timelines/{id}/export"),
            json!({"revision":revision,"rights_confirmed":true}),
        )
        .await
    }

    pub async fn measure_videos(&self, references: &[String], source: &str) -> Result<Value> {
        self.studio_post(
            "/api/studio/skills/measure",
            json!({"references":references,"source":source}),
        )
        .await
    }

    pub async fn study_videos(
        &self,
        references: &[String],
        consent: bool,
        transcribe: bool,
        listen: bool,
    ) -> Result<Value> {
        if !consent {
            bail!("model_consent must be true to send reference samples to the configured model");
        }
        self.studio_post(
            "/api/studio/style",
            json!({ "references": references,
            "consent": true, "transcribe": transcribe, "listen": listen }),
        )
        .await
    }

    pub async fn save_video_skill(
        &self,
        references: &[String],
        draft: &Value,
        level: &str,
        aspect: &str,
    ) -> Result<Value> {
        self.studio_post(
            "/api/studio/skills",
            json!({ "references": references,
            "rules": draft["rules"], "timing":draft.get("timing"), "markers":draft.get("markers"),
            "level": level, "aspect": aspect }),
        )
        .await
    }

    pub async fn plan_with_skill(
        &self,
        id: &str,
        topic: &str,
        notes: &str,
        consent: bool,
    ) -> Result<Value> {
        if !consent {
            bail!("model_consent must be true to send the skill and topic to the configured model");
        }
        let entries = self.video_skills().await?;
        let entry = entries
            .as_array()
            .and_then(|a| a.iter().find(|e| e["id"] == id))
            .context("unknown video skill")?;
        self.studio_post(
            "/api/studio/plan",
            json!({ "skill":{"id":id,"revision":entry["revision"]},
            "topic":topic, "notes":notes, "level":entry["level"], "aspect":entry["aspect"] }),
        )
        .await
    }

    pub async fn import_video(
        &self,
        file: &Path,
        title: Option<&str>,
        description: &str,
        tags: &[String],
    ) -> Result<Value> {
        let bytes = fs::read(file)
            .await
            .with_context(|| format!("read video file {}", file.display()))?;
        let file_name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("video.mp4")
            .to_owned();
        let part = multipart::Part::bytes(bytes).file_name(file_name);
        let mut form = multipart::Form::new()
            .text("rights_confirmed", "true")
            .part("file", part);
        if let Some(title) = title {
            form = form.text("title", title.to_owned());
        }
        if !description.is_empty() {
            form = form.text("description", description.to_owned());
        }
        if !tags.is_empty() {
            form = form.text("tags", tags.join(","));
        }
        let response = self
            .http
            .post(self.url("/api/import"))
            .multipart(form)
            .send()
            .await?;
        self.read_json(response).await
    }

    pub async fn set_covers(
        &self,
        id: &str,
        portrait: Option<&Path>,
        landscape: Option<&Path>,
    ) -> Result<Value> {
        uuid::Uuid::parse_str(id).context("expected a task UUID")?;
        if portrait.is_none() && landscape.is_none() {
            bail!("choose at least one cover");
        }
        let mut form = multipart::Form::new();
        for (key, file) in [("3x4", portrait), ("4x3", landscape)] {
            if let Some(file) = file {
                if fs::metadata(file).await?.len() > 10 * 1024 * 1024 {
                    bail!("cover is larger than 10 MiB");
                }
                let data = fs::read(file)
                    .await
                    .with_context(|| format!("read cover {}", file.display()))?;
                form = form.part(key, multipart::Part::bytes(data).file_name("cover"));
            }
        }
        let response = self
            .http
            .post(self.url(&format!("/api/tasks/{id}/covers")))
            .multipart(form)
            .send()
            .await?;
        self.read_json(response).await
    }

    async fn read_json(&self, response: reqwest::Response) -> Result<Value> {
        let status = response.status();
        let body = response.text().await.context("read Frameflow response")?;
        let value = serde_json::from_str::<Value>(&body)
            .unwrap_or_else(|_| json!({ "error": body.trim() }));
        if !status.is_success() {
            let message = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Frameflow request failed");
            bail!("HTTP {}: {message}", status.as_u16());
        }
        Ok(value)
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_owned()
        } else {
            format!("{}{}", self.base_url, path)
        }
    }
}
