//! Bridge existing workbench tasks and pre-render studio storyboards into
//! independent timelines. Reference media is never substituted for a scene.
use super::{
    super::{ai::Plan, skills::Look},
    AppState,
    media::Cache,
    timeline::*,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Seed {
    Blank {
        title: String,
        aspect: String,
    },
    Task {
        id: Uuid,
        #[serde(default)]
        original: bool,
    },
    Branch {
        id: Uuid,
        revision: u64,
        saved_revision: u64,
        title: Option<String>,
    },
    Storyboard {
        plan: Plan,
        aspect: String,
        subtitles: bool,
        #[serde(default)]
        original_audio: bool,
        music: Option<Uuid>,
        #[serde(default)]
        markers: Vec<super::super::skills::Action>,
        #[serde(default)]
        look: Look,
    },
    Import {
        timeline: Timeline,
    },
}

pub(super) fn blank(title: String, aspect: String) -> Timeline {
    Timeline {
        title,
        aspect,
        description: String::new(),
        tags: vec![],
        clips: vec![],
        layers: vec![],
        caption_style: CaptionStyle::default(),
        terms: vec![],
    }
}

impl Seed {
    pub async fn build(self, s: &AppState, cache: &Cache) -> Result<Project> {
        let timeline = match self {
            Self::Blank { title, aspect } => blank(title, aspect),
            Self::Import { timeline } => timeline,
            Self::Branch {
                id,
                revision,
                saved_revision,
                title,
            } => {
                let source = super::load(s, id, Some(revision)).await?;
                return source.branch(saved_revision, title);
            }
            Self::Storyboard {
                plan,
                aspect,
                subtitles,
                original_audio,
                music,
                markers,
                look,
            } => {
                plan.validate()?;
                let mut t = blank(plan.title, aspect);
                t.description = plan.description;
                t.tags = plan.tags;
                let mut end = 0.;
                for (i, scene) in plan.scenes.into_iter().enumerate() {
                    let start = frame(end);
                    end += scene.seconds;
                    let id = scene
                        .material_id
                        .with_context(|| format!("请先为第 {} 镜选择素材", i + 1))?;
                    let mut c = Clip::new(Media::Material(id), frame(end) - start);
                    c.in_frame = frame(scene.start);
                    c.volume = if original_audio { 100 } else { 0 };
                    c.look = look;
                    if subtitles {
                        c.caption = scene.line;
                    }
                    t.clips.push(c);
                }
                for m in markers {
                    let n = idx(m.shot, t.clips.len())?;
                    t.clips[n].markers.push(Marker {
                        at: m.offset_frames,
                        text: m.text,
                    });
                }
                if let Some(id) = music {
                    t.layers.push(Layer {
                        animation: None,
                        hidden: false,
                        locked: false,
                        start: 0,
                        frames: t.total(),
                        content: Content::Sound {
                            media: Media::Music(id),
                            in_frame: 0,
                            volume: 35,
                            audio_role: "配乐".into(),
                            repeat: true,
                            fade: 0,
                            fade_out: None,
                            duck: false,
                            voice: false,
                        },
                    });
                }
                t
            }
            Self::Task { id, original } => {
                let task = s
                    .store
                    .get(&id.to_string())
                    .await
                    .context("找不到来源任务")?;
                if !original && let Some(edit) = task.edit {
                    return Ok(Project::new(edit.timeline));
                }
                let m = Media::Task(id);
                let src = cache.resolve(s, m).await?.asset;
                let n = src.frames.context("来源任务时长无效")?;
                let ratio = src.width as f64 / src.height as f64;
                let aspect = if ratio > 1.25 {
                    "landscape"
                } else if ratio < 0.8 {
                    "vertical"
                } else {
                    "square"
                };
                let title = if task.title.trim().is_empty() {
                    "未命名剪辑".into()
                } else {
                    task.title.chars().take(120).collect()
                };
                let mut t = blank(title, aspect.to_owned());
                t.description = task.description;
                t.tags = task.tags;
                if !original && let Some(cut) = task.montage {
                    t.aspect = cut.aspect;
                    for (i, item) in cut.clips.iter().enumerate() {
                        let start = frame(item.start_seconds);
                        let len = frame(item.end_seconds)
                            .checked_sub(start)
                            .context("镜头边界无效")?;
                        let mut c = Clip::new(Media::Material(item.material_id), len);
                        c.in_frame = frame(item.in_seconds);
                        c.volume = 0;
                        if let Some(p) = &task.production {
                            if let Some(r) = &p.report.rules {
                                c.look = r.look;
                            }
                            if p.subtitles
                                && let Some(scene) = p.plan.scenes.get(i)
                            {
                                c.caption = scene.line.clone();
                            }
                            if src.has_audio {
                                c.mix = Some(Mix::Task {
                                    task: id,
                                    in_frame: start,
                                });
                                c.volume = 100;
                            }
                        }
                        t.clips.push(c);
                    }
                } else {
                    let mut start = 0;
                    if !original
                        && let Some(a) = task.analysis
                        && a.shots.len() <= MAX_CLIPS
                    {
                        for shot in a.shots.iter().skip(1) {
                            let end = frame(shot.start_seconds).min(n);
                            if end > start && end < n {
                                let mut c = Clip::new(m, end - start);
                                c.in_frame = start;
                                t.clips.push(c);
                                start = end;
                            }
                        }
                    }
                    ensure!(
                        n <= LIMIT,
                        "来源视频超过 30 分钟，请新建空白工程并手动选取所需片段"
                    );
                    let mut c = Clip::new(m, n - start);
                    c.in_frame = start;
                    t.clips.push(c);
                }
                t
            }
        };
        Ok(Project::new(timeline))
    }
}
