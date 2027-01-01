//! Local downloads for the two clients. The final name appears only after the
//! response completes, even if two callers choose the same path.
use super::{ClientError, FrameflowClient};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Preview,
    Subtitles,
    Archive(usize),
    Project(Uuid, u64),
}

impl FrameflowClient {
    pub async fn pack_timeline(
        &self,
        id: Uuid,
        revision: u64,
        saved_revision: Option<u64>,
        dry_run: bool,
        output: Option<&Path>,
        rights_confirmed: bool,
    ) -> Result<Value> {
        let path = format!("/api/studio/timelines/{id}/pack");
        let mut args = json!({"revision":revision, "dry_run":dry_run});
        if let Some(saved) = saved_revision {
            args["saved_revision"] = json!(saved);
        }
        if dry_run {
            ensure!(output.is_none(), "omit output for a dry run");
            let reply = self.studio_post(&path, args).await?;
            let inventory = serde_json::from_value::<frameflow::PackInventory>(reply)
                .ok()
                .filter(|report| report.matches(id, revision, saved_revision))
                .ok_or(ClientError::InvalidResponse(
                    "the source inventory for the selected cut",
                ))?;
            return Ok(serde_json::to_value(inventory)?);
        }
        let output = std::path::absolute(output.context("choose a new .zip output")?)?;
        ensure!(
            rights_confirmed,
            "confirm permission to include complete source media"
        );
        ensure!(
            output
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
                && !output.try_exists()?,
            "choose a new .zip project output"
        );
        args["rights_confirmed"] = json!(true);
        let response = self
            .http
            .post(self.url(&path))
            .header("X-Frameflow", "studio")
            .json(&args)
            .send()
            .await?;
        let cut = saved_revision.unwrap_or(revision);
        let bytes = self
            .download(response, &output, Kind::Project(id, cut))
            .await?;
        Ok(
            json!({"id":id, "revision":revision, "saved_revision":saved_revision,
            "cut_revision":cut, "dry_run":false, "output_path":output, "bytes":bytes,
            "format":"frameflow.project.v1", "includes_sources":true}),
        )
    }

    pub async fn relink_timeline(
        &self,
        path: &Path,
        dry_run: bool,
        rights_confirmed: bool,
    ) -> Result<Value> {
        ensure!(
            dry_run || rights_confirmed,
            "confirm permission to import and edit complete source media"
        );
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("zip")),
            "choose a .zip project or source handoff"
        );
        let file = tokio::fs::File::open(path).await?;
        let meta = file.metadata().await?;
        ensure!(
            meta.is_file() && meta.len() > 0,
            "choose a nonempty ZIP file"
        );
        if dry_run {
            let file = file.into_std().await;
            let report =
                tokio::task::spawn_blocking(move || frameflow::inspect_project_archive(file))
                    .await??;
            return Ok(serde_json::to_value(report)?);
        }
        let response = self
            .http
            .post(self.url("/api/studio/edits/relink?rights_confirmed=true&summary=true"))
            .header("X-Frameflow", "studio")
            .header("Content-Type", "application/zip")
            .header("Content-Length", meta.len())
            .body(reqwest::Body::from(file))
            .send()
            .await?;
        let project = self.read_json(response).await?;
        let id = project["id"]
            .as_str()
            .and_then(|v| Uuid::parse_str(v).ok())
            .ok_or(ClientError::InvalidResponse("a new timeline ID"))?;
        super::checked_write_summary(project, id, 1, false)
    }

    pub async fn save_handoff(&self, tasks: &[Uuid], output: &Path) -> Result<Value> {
        ensure!(
            (1..=3).contains(&tasks.len())
                && tasks
                    .iter()
                    .enumerate()
                    .all(|(i, id)| !tasks[..i].contains(id)),
            "choose 1–3 distinct timeline export task IDs"
        );
        let output = std::path::absolute(output)?;
        ensure!(
            !output.try_exists()?,
            "handoff output already exists: {}",
            output.display()
        );
        let ext = output.extension().unwrap_or_default();
        let (request, format, kind) = if ext.eq_ignore_ascii_case("srt") {
            ensure!(tasks.len() == 1, "choose one export for an SRT");
            let path = format!("/api/studio/edits/{}/handoff/subtitles.srt", tasks[0]);
            (self.http.get(self.url(&path)), "srt", Kind::Subtitles)
        } else if ext.eq_ignore_ascii_case("zip") {
            // Never include original sources (which can contain removed footage).
            let request = self
                .http
                .post(self.url("/api/studio/edits/handoff.zip"))
                .json(&json!({"tasks":tasks, "include_sources":false}));
            (request, "zip", Kind::Archive(tasks.len()))
        } else {
            bail!("choose a new .zip handoff or .srt subtitle output")
        };
        let response = request.header("X-Frameflow", "studio").send().await?;
        let headers = response.headers();
        // Servers predating the selection headers omit both. A partial or
        // contradictory selection is never a usable response.
        if response.status().is_success()
            && (headers.contains_key("x-frameflow-handoff-tasks")
                || headers.contains_key("x-frameflow-include-sources"))
        {
            let ids = tasks
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(",");
            ensure!(
                headers
                    .get("x-frameflow-handoff-tasks")
                    .is_some_and(|v| v == ids.as_str())
                    && headers
                        .get("x-frameflow-include-sources")
                        .is_some_and(|v| v == "false"),
                ClientError::InvalidResponse("the requested handoff tasks without source files")
            );
        }
        let bytes = self.download(response, &output, kind).await?;
        Ok(json!({"tasks":tasks, "format":format, "output_path":output, "bytes":bytes}))
    }

    pub(super) async fn download(
        &self,
        response: reqwest::Response,
        output: &Path,
        kind: Kind,
    ) -> Result<u64> {
        let mut response = Self::checked(response).await?;
        let mime = match kind {
            Kind::Preview => "video/mp4",
            Kind::Subtitles => "application/x-subrip",
            Kind::Archive(_) | Kind::Project(..) => "application/zip",
        };
        ensure!(
            response.status() == reqwest::StatusCode::OK
                && response
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.split(';').next())
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case(mime)),
            ClientError::InvalidResponse(mime)
        );
        let parent = output.parent().context("choose a file name")?;
        let (file, temp) = tempfile::NamedTempFile::new_in(parent)
            .with_context(|| format!("create download in {}", parent.display()))?
            .into_parts();
        let mut file = tokio::fs::File::from_std(file);
        let mut bytes = 0u64;
        while let Some(chunk) = response.chunk().await? {
            file.write_all(&chunk).await?;
            bytes += chunk.len() as u64;
        }
        file.flush().await?;
        ensure!(bytes > 0, ClientError::InvalidResponse(mime));
        match kind {
            Kind::Archive(cuts) => {
                let file = file.into_std().await;
                tokio::task::spawn_blocking(move || validate_archive(file, cuts)).await??;
            }
            Kind::Project(id, revision) => {
                let file = file.into_std().await;
                let report =
                    tokio::task::spawn_blocking(move || frameflow::inspect_project_archive(file))
                        .await?
                        .map_err(|_| {
                            ClientError::InvalidResponse("a verified project ZIP for this cut")
                        })?;
                ensure!(
                    report.sha256_verified
                        && report.project_id == id
                        && report.cut_revision == revision,
                    ClientError::InvalidResponse("the selected cut with verified originals")
                );
            }
            _ => drop(file),
        }
        temp.persist_noclobber(output)
            .map_err(|e| e.error)
            .with_context(|| format!("save new file {}", output.display()))?;
        Ok(bytes)
    }
}

// Read through EOF to let the ZIP reader check each CRC. Stream the movie
// into a sink and deserialize only the cut identity, never the transcript.
fn validate_archive(file: std::fs::File, cuts: usize) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Snapshot {
        project_id: Uuid,
        revision: u64,
        timeline: Timeline,
    }
    #[derive(serde::Deserialize)]
    struct Timeline {
        aspect: String,
    }
    let invalid = || ClientError::InvalidResponse("a complete handoff ZIP without source files");
    let mut zip = zip::ZipArchive::new(file).map_err(|_| invalid())?;
    let mut aspects = std::collections::BTreeSet::new();
    let mut origin = None;
    let files = [
        "video.mp4",
        "project.json",
        "shots.tsv",
        "markers.tsv",
        "audio.tsv",
        "review.txt",
    ];
    ensure!(
        (files.len() * cuts..=(files.len() + 1) * cuts).contains(&zip.len()),
        invalid()
    );
    zip.validate_header_consistency().map_err(|_| invalid())?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|_| invalid())?;
        let name = entry.name().map_err(|_| invalid())?.into_owned();
        let (aspect, file) = name.split_once('/').ok_or_else(invalid)?;
        ensure!(
            matches!(aspect, "vertical" | "landscape" | "square")
                && (files.contains(&file) || file == "subtitles.srt")
                && entry.compression() == zip::CompressionMethod::Stored
                && entry.size() > 0
                && entry.size() == entry.compressed_size(),
            invalid()
        );
        if file == "project.json" {
            let snap: Snapshot =
                serde_json::from_reader(std::io::BufReader::new(entry)).map_err(|_| invalid())?;
            let cut = (snap.project_id, snap.revision);
            ensure!(
                snap.timeline.aspect == aspect
                    && snap.revision > 0
                    && *origin.get_or_insert(cut) == cut,
                invalid()
            );
        } else {
            let n = std::io::copy(&mut entry, &mut std::io::sink()).map_err(|_| invalid())?;
            ensure!(n == entry.size(), invalid());
        }
        aspects.insert(aspect.to_owned());
    }
    ensure!(aspects.len() == cuts, invalid());
    for aspect in aspects {
        ensure!(
            files
                .iter()
                .all(|name| zip.index_for_name(&format!("{aspect}/{name}")).is_some()),
            invalid()
        );
    }
    Ok(())
}
