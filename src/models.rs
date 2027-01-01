use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Resolved,
    Imported,
    Analyzing,
    Analyzed,
    Rendering,
    Ready,
    Packaging,
    Distributing,
    Packaged,
    // Read legacy task records without treating an old external submission as a current feature.
    #[serde(alias = "publishing")]
    LegacyPublishing,
    #[serde(alias = "submitted")]
    LegacySubmitted,
    Failed,
}

impl Stage {
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Analyzing | Self::Rendering | Self::Packaging | Self::Distributing
        )
    }
}

/// A status read must not copy the timeline, analysis frames or publish manifest.
#[derive(Debug, Serialize, Deserialize)]
pub struct TaskSummary {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<uuid::Uuid>,
    pub title: String,
    pub updated_at: DateTime<Utc>,
    pub stage: Stage,
    pub busy: bool,
    pub last_error: Option<String>,
    pub output_path: Option<std::path::PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render_id: Option<uuid::Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shot_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<uuid::Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
}

#[derive(Serialize, Deserialize)]
pub struct TaskPage {
    pub items: Vec<TaskSummary>,
    pub total: usize,
    pub offset: usize,
    pub next_offset: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoTask {
    pub id: String,
    /// Optional caller-supplied ID for a single timeline export. Kept with
    /// the task so a lost response can be recovered after a server restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<uuid::Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub stage: Stage,
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub douyin: Option<DouyinSource>,
    pub file_path: Option<String>,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub analysis_dir: Option<String>,
    #[serde(default)]
    pub analysis: Option<VideoAnalysis>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shot_plan: Vec<ShotChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub montage: Option<Montage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<crate::studio::editor::Snapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production: Option<crate::studio::Production>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliveries: Vec<crate::studio::Delivery>,
    pub rendered_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendered_aspect: Option<String>,
    #[serde(default)]
    pub covers: Vec<Cover>,
    #[serde(default)]
    pub package_dir: Option<String>,
    #[serde(default)]
    pub publish_manifest: Option<PublishManifest>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_log: Option<String>,
}

impl VideoTask {
    pub fn summary(&self) -> TaskSummary {
        self.output_summary(false)
    }

    // start_render already gives each successful transcode its own
    // <task>-<uuid>.mp4. Metadata edits do not change that identity.
    pub(crate) fn render_id(&self) -> Option<uuid::Uuid> {
        std::path::Path::new(self.rendered_path.as_ref()?)
            .file_stem()?
            .to_str()?
            .strip_prefix(&self.id)?
            .strip_prefix('-')?
            .parse()
            .ok()
    }

    pub(crate) fn output_summary(&self, latest_render: bool) -> TaskSummary {
        // A request ID identifies one accepted timeline cut. Never pair that
        // cut's canvas or preview with a later transcode of the same task.
        let pinned = self.request_id.is_some() && self.edit.is_some();
        let render = latest_render || (!pinned && self.rendered_path.is_some());
        let (path, aspect, kind) = if render {
            (&self.rendered_path, self.rendered_aspect.as_ref(), "render")
        } else {
            (
                &self.file_path,
                self.edit.as_ref().map(|e| &e.timeline.aspect),
                if self.edit.is_some() {
                    "timeline_export"
                } else {
                    "media"
                },
            )
        };
        // During a retry even a nonempty rendered_path can be an older cut.
        let output_path = path
            .as_ref()
            .filter(|_| {
                matches!(self.stage, Stage::Ready | Stage::Packaged) && self.last_error.is_none()
            })
            .and_then(|p| std::path::absolute(p).ok());
        TaskSummary {
            id: self.id.clone(),
            request_id: self.request_id,
            title: self.title.clone(),
            updated_at: self.updated_at,
            stage: self.stage.clone(),
            busy: self.stage.busy(),
            last_error: self.last_error.clone(),
            aspect: output_path.as_ref().and(aspect).cloned(),
            output_kind: output_path.as_ref().map(|_| kind.to_owned()),
            render_id: if render && output_path.is_some() {
                self.render_id()
            } else {
                None
            },
            output_path,
            output_error: None,
            shot_count: self.analysis.as_ref().map(|a| a.shots.len()),
            project_id: self.edit.as_ref().map(|e| e.project_id),
            revision: self.edit.as_ref().map(|e| e.revision),
        }
    }

    pub fn new(stage: Stage, title: String) -> Self {
        let now = Utc::now();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            request_id: None,
            created_at: now,
            updated_at: now,
            stage,
            source_url: None,
            douyin: None,
            file_path: None,
            title,
            description: String::new(),
            tags: Vec::new(),
            analysis_dir: None,
            analysis: None,
            shot_plan: Vec::new(),
            montage: None,
            edit: None,
            production: None,
            deliveries: Vec::new(),
            rendered_path: None,
            rendered_aspect: None,
            covers: Vec::new(),
            package_dir: None,
            publish_manifest: None,
            last_error: None,
            last_log: None,
        }
    }

    pub fn invalidate_package(&mut self) {
        self.package_dir = None;
        self.publish_manifest = None;
        if self.stage == Stage::Packaged {
            self.stage = self.resting_stage();
        }
    }

    pub fn resting_stage(&self) -> Stage {
        if self.publish_manifest.is_some() {
            Stage::Packaged
        } else if self.rendered_path.is_some()
            || ((self.montage.is_some() || self.edit.is_some()) && self.file_path.is_some())
        {
            Stage::Ready
        } else if self.analysis.is_some() {
            Stage::Analyzed
        } else {
            Stage::Imported
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cover {
    pub ratio: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DouyinSource {
    pub video_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_label: Option<String>,
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoAnalysis {
    pub schema: String,
    pub source_file: String,
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f64>,
    pub video_codec: Option<String>,
    pub has_audio: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<crate::audio::Profile>,
    pub scene_threshold: f64,
    #[serde(default = "legacy_minimum")]
    pub min_shot_seconds: f64,
    pub shots: Vec<Shot>,
}

fn legacy_minimum() -> f64 {
    0.8
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shot {
    pub index: usize,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub duration_seconds: f64,
    pub keyframe_file: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ShotChoice {
    pub index: usize,
    #[serde(default)]
    pub keyword: String,
    pub material_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub in_seconds: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Montage {
    pub reference_id: String,
    pub aspect: String,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub index: usize,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub material_id: uuid::Uuid,
    pub name: String,
    pub credit: String,
    pub source_url: Option<String>,
    pub in_seconds: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublishManifest {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edit_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<crate::studio::editor::Snapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub montage: Option<Montage>,
    #[serde(default)]
    pub revision: Option<uuid::Uuid>,
    pub schema: String,
    pub task_id: String,
    pub created_at: DateTime<Utc>,
    pub video_file: String,
    pub video_bytes: u64,
    #[serde(default)]
    pub covers: Vec<Cover>,
    #[serde(default)]
    pub caption_file: Option<String>,
    pub platforms: Vec<String>,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub creative_statement: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights_confirmed: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct ResolveRequest {
    pub link: String,
    #[serde(default)]
    pub selected: Vec<uuid::Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct RenderRequest {
    pub aspect: String,
}

#[derive(Debug, Deserialize)]
pub struct AnalyzeRequest {
    pub expected_updated_at: Option<DateTime<Utc>>,
    pub scene_threshold: Option<f64>,
    pub min_shot_seconds: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct MetadataRequest {
    pub expected_updated_at: Option<DateTime<Utc>>,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct PublishRequest {
    pub platforms: Vec<String>,
    pub creative_statement: Option<String>,
    pub metadata: Option<MetadataRequest>,
    pub expected_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub data_dir: String,
    pub data_dir_absolute: Option<std::path::PathBuf>,
    pub upload_max_mib: usize,
}
