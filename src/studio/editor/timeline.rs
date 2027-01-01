//! Non-destructive timeline. Positions and lengths are in output frames (30 fps).
//! Numbered operations are 1-based and execute in order on a private copy.
use super::super::skills::Look;
use super::captions::Cue;
pub(super) use super::motion::{Animation, Plate, TitlePreset};
pub(super) use super::precision::{CaptionStyle, Grade, Interval, Keyframe, Marker};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const FPS: u32 = 30;
pub const LIMIT: u32 = 30 * 60 * FPS;
pub const MAX_CLIPS: usize = 120;
pub const MAX_LAYERS: usize = 100;
pub const HISTORY: usize = 30;

pub fn frame(seconds: f64) -> u32 {
    (seconds * FPS as f64).round() as u32
}
pub fn seconds(n: u32) -> f64 {
    n as f64 / FPS as f64
}
pub(super) fn srt_time(n: u32) -> String {
    let ms = (n * 1000 + FPS / 2) / FPS;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
fn hundred() -> u32 {
    100
}
fn center() -> u32 {
    50
}

// Paths, filters and command lines never cross the API boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    Task(Uuid),
    Material(Uuid),
    Music(Uuid),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transition {
    #[default]
    Cut,
    Dissolve,
    Wipe,
    Slide,
    FadeBlack,
    FadeWhite,
    Circle,
    Pixelize,
    SmoothUp,
}
impl Transition {
    pub fn filter(self) -> Option<&'static str> {
        match self {
            Self::Cut => None,
            Self::Dissolve => Some("fade"),
            Self::Wipe => Some("wipeleft"),
            Self::Slide => Some("slideleft"),
            Self::FadeBlack => Some("fadeblack"),
            Self::FadeWhite => Some("fadewhite"),
            Self::Circle => Some("circleopen"),
            Self::Pixelize => Some("pixelize"),
            Self::SmoothUp => Some("smoothup"),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    #[default]
    Cover,
    Contain,
    Blur,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bookend {
    Intro,
    Outro,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub media: Media,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bookend: Option<Bookend>,
    #[serde(default)]
    pub in_frame: u32,
    pub frames: u32,
    #[serde(default = "hundred")]
    pub speed: u32,
    #[serde(default = "hundred")]
    pub volume: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub audio_role: String,
    #[serde(default)]
    pub look: Look,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default)]
    pub mirror: bool,
    #[serde(default)]
    pub transition: Transition,
    #[serde(default = "default_transition")]
    pub transition_frames: u32,
    #[serde(default)]
    pub grade: Grade,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Keyframe>,
    #[serde(default = "hundred")]
    pub zoom: u32,
    #[serde(default = "center")]
    pub x: u32,
    #[serde(default = "center")]
    pub y: u32,
    /// Optional final framing. The ordinary zoom/x/y are the first frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<Camera>,
    #[serde(default)]
    pub fade_in: u32,
    #[serde(default)]
    pub fade_out: u32,
    #[serde(default)]
    pub caption: String,
    /// Timed captions in clip-local output frames, exclusive of the end.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cues: Vec<Cue>,
    // When reconstructing a finished studio video, keep the existing voice
    // and music mix attached to the scene while editing its original visuals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<Mix>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub zoom: u32,
    pub x: u32,
    pub y: u32,
}
impl Camera {
    pub(super) fn valid(self) -> bool {
        (100..=300).contains(&self.zoom) && self.x <= 100 && self.y <= 100
    }
}
fn default_transition() -> u32 {
    12
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(untagged)]
pub enum Mix {
    Task { task: Uuid, in_frame: u32 },
    Source { source: Media, in_frame: u32 },
}
impl Mix {
    pub(super) fn audio(&self) -> (Media, u32) {
        match *self {
            Self::Task { task, in_frame } => (Media::Task(task), in_frame),
            Self::Source { source, in_frame } => (source, in_frame),
        }
    }
    fn advance(&mut self, n: u32) -> Result<()> {
        let (Self::Task { in_frame, .. } | Self::Source { in_frame, .. }) = self;
        *in_frame = in_frame.checked_add(n).context("音频入点过大")?;
        Ok(())
    }
}

impl Clip {
    pub fn new(media: Media, frames: u32) -> Self {
        Self {
            media,
            bookend: None,
            frames,
            in_frame: 0,
            speed: 100,
            volume: 100,
            audio_role: String::new(),
            look: Look::Natural,
            fit: Fit::Cover,
            mirror: false,
            transition: Transition::Cut,
            transition_frames: default_transition(),
            grade: Grade::default(),
            markers: vec![],
            keys: vec![],
            zoom: 100,
            x: 50,
            y: 50,
            motion: None,
            fade_in: 0,
            fade_out: 0,
            caption: String::new(),
            cues: vec![],
            mix: None,
        }
    }
    pub fn source_span(&self, frames: u32) -> u32 {
        (frames * self.speed + 50) / 100
    }
    // The incoming shot borrows the previous shot's last frame. Inspection
    // and rendering must agree on how far into a short shot that lasts.
    pub(super) fn incoming_transition(&self, index: usize) -> Option<(&'static str, u32)> {
        let frames = (self.frames / 2).min(self.transition_frames);
        self.transition
            .filter()
            .filter(|_| index > 0 && frames > 0)
            .map(|name| (name, frames))
    }
    pub fn audio(&self) -> (Media, u32) {
        self.mix
            .as_ref()
            .map_or((self.media, self.in_frame), Mix::audio)
    }
    pub fn camera(&self) -> Camera {
        Camera {
            zoom: self.zoom,
            x: self.x,
            y: self.y,
        }
    }
    // Preserve the part of the camera move visible inside the retained
    // interval. Merely shortening the shot would restart the entire move.
    fn retain_motion(&mut self, first: u32, last: u32) {
        self.markers.retain_mut(|m| {
            if !(first..=last).contains(&m.at) {
                return false;
            }
            m.at -= first;
            true
        });
        if self.motion.is_none() && self.keys.is_empty() {
            return;
        }
        let a = self.camera_at(first);
        let b = self.camera_at(last);
        self.keys.retain_mut(|k| {
            if k.at <= first || k.at >= last {
                return false;
            }
            k.at -= first;
            true
        });
        self.zoom = a.zoom;
        self.x = a.x;
        self.y = a.y;
        self.motion = (a != b || !self.keys.is_empty()).then_some(b);
    }
    fn advance(&mut self, frames: u32) -> Result<()> {
        // At half speed two output frames share a source frame. Do not
        // round a split between them past the last decodable frame.
        let n = frames * self.speed / 100;
        self.in_frame = self.in_frame.checked_add(n).context("入点过大")?;
        if let Some(m) = &mut self.mix {
            m.advance(n)?;
        }
        Ok(())
    }
    fn bound_fades(&mut self) {
        self.fade_in = self.fade_in.min(self.frames / 2);
        self.fade_out = self.fade_out.min(self.frames / 2);
    }
    pub(super) fn slice(&self, start: u32, end: u32) -> Result<Self> {
        let mut part = self.clone();
        part.advance(start)?;
        part.retain_motion(start, end - 1);
        part.retain_cues(start, end);
        part.frames = end - start;
        if start > 0 {
            part.fade_in = 0;
            part.transition = Transition::Cut;
        }
        if end < self.frames {
            part.fade_out = 0;
        }
        part.bound_fades();
        Ok(part)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub start: u32,
    pub frames: u32,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<Animation>,
    pub content: Content,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Content {
    Text {
        text: String,
        x: u32,
        y: u32,
        size: u32,
        #[serde(default)]
        yellow: bool,
        #[serde(default, skip_serializing_if = "Plate::is_plain")]
        plate: Plate,
    },
    Overlay {
        media: Media,
        #[serde(default)]
        in_frame: u32,
        x: u32,
        y: u32,
        width: u32,
        #[serde(default = "hundred")]
        opacity: u32,
        /// Crop to the canvas while leaving the primary audio untouched.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cover: bool,
    },
    Sound {
        media: Media,
        #[serde(default)]
        in_frame: u32,
        volume: u32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        audio_role: String,
        #[serde(default)]
        fade: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fade_out: Option<u32>,
        #[serde(default)]
        duck: bool,
        #[serde(default)]
        voice: bool,
        #[serde(default)]
        repeat: bool,
    },
}
impl Content {
    pub fn media(&self) -> Option<Media> {
        match self {
            Self::Overlay { media, .. } | Self::Sound { media, .. } => Some(*media),
            Self::Text { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub aspect: String,
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub caption_style: CaptionStyle,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<super::episode::Term>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Glossary {
        terms: Vec<super::episode::Term>,
    },
    Copywriting {
        description: String,
        tags: Vec<String>,
    },
    ImportSrt {
        srt: String,
    },
    EditLine {
        line: Option<usize>,
        text: String,
        start: Option<u32>,
        end: Option<u32>,
    },
    SplitLine {
        line: usize,
        at: u32,
        offset: usize,
    },
    MergeLines {
        line: usize,
    },
    CutPhrases {
        cuts: Vec<super::cleanup::Cut>,
        #[serde(default)]
        ripple: bool,
    },
    Highlights {
        line: usize,
        words: Vec<super::captions::Word>,
    },
    CutWords {
        line: usize,
        from: usize,
        to: usize,
        start: u32,
        end: u32,
        #[serde(default)]
        ripple: bool,
    },
    Assemble {
        lines: Vec<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speech: Option<super::grouping::SpeechCut>,
        #[serde(default)]
        padding: u32,
        #[serde(default)]
        ripple: bool,
    },
    MoveLine {
        line: usize,
        to_end: bool,
        #[serde(default)]
        ripple: bool,
    },
    CutRange {
        start: u32,
        end: u32,
    },
    Excise {
        ranges: Vec<Interval>,
        #[serde(default)]
        ripple: bool,
    },
    Mark {
        clip: usize,
        at: u32,
        text: String,
    },
    Keyframe {
        clip: usize,
        at: u32,
        camera: Option<Camera>,
    },
    PasteKeys {
        clip: usize,
        at: u32,
        keys: Vec<Keyframe>,
        #[serde(default)]
        fit: bool,
    },
    CaptionStyle {
        style: CaptionStyle,
    },
    Title {
        preset: TitlePreset,
        start: u32,
        frames: u32,
        text: String,
    },
    LayerControl {
        index: usize,
        locked: Option<bool>,
        hidden: Option<bool>,
    },
    LayerTrim {
        index: usize,
        left: u32,
        right: u32,
    },
    LayerSplit {
        index: usize,
        at: u32,
    },
    LayerOrder {
        index: usize,
        to: usize,
    },
    Canvas {
        title: Option<String>,
        aspect: Option<String>,
    },
    Insert {
        at: usize,
        item: Clip,
    },
    Split {
        clip: usize,
        at: u32,
    },
    SliceAt {
        clip: usize,
        points: Vec<u32>,
    },
    Trim {
        clip: usize,
        left: u32,
        right: u32,
    },
    Move {
        clip: usize,
        to: usize,
    },
    Remove {
        clip: usize,
    },
    Duplicate {
        clip: usize,
    },
    Set {
        clip: usize,
        media: Option<Media>,
        in_frame: Option<u32>,
        frames: Option<u32>,
        speed: Option<u32>,
        volume: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        audio_role: Option<String>,
        look: Option<Look>,
        fit: Option<Fit>,
        mirror: Option<bool>,
        transition: Option<Transition>,
        transition_frames: Option<u32>,
        grade: Option<Grade>,
        caption: Option<String>,
        zoom: Option<u32>,
        x: Option<u32>,
        y: Option<u32>,
        motion: Option<Camera>,
        clear_motion: Option<bool>,
        fade_in: Option<u32>,
        fade_out: Option<u32>,
        detach_mix: Option<bool>,
    },
    Layer {
        index: Option<usize>,
        item: Layer,
    },
    Erase {
        index: usize,
    },
}

pub(super) fn idx(n: usize, len: usize) -> Result<usize> {
    ensure!(n >= 1 && n <= len, "第 {n} 项不存在，请检查时间线");
    Ok(n - 1)
}

fn validate_audio_role(role: &str) -> Result<()> {
    ensure!(
        role.chars().count() <= 32
            && !role.chars().any(char::is_control)
            && !role.contains(['/', '\\']),
        "声音角色最多 32 字，不能含路径或换行"
    );
    Ok(())
}

impl Timeline {
    pub fn total(&self) -> u32 {
        self.clips.iter().map(|c| c.frames).sum()
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.title.trim().is_empty() && self.title.chars().count() <= 120,
            "标题需为 1–120 字"
        );
        ensure!(
            self.description.chars().count() <= 3000
                && self.tags.len() <= 30
                && self.tags.iter().all(|t| t.chars().count() <= 60),
            "简介或话题过长"
        );
        crate::providers::ffmpeg::dimensions(&self.aspect)?;
        ensure!(self.clips.len() <= MAX_CLIPS, "主轨最多 {MAX_CLIPS} 段");
        super::episode::validate_terms(&self.terms)?;
        ensure!(self.caption_style.valid(), "字幕字号或位置超出范围");
        for (i, c) in self.clips.iter().enumerate() {
            ensure!(
                (1..=LIMIT).contains(&c.frames)
                    && (50..=200).contains(&c.speed)
                    && c.volume <= 200
                    && c.camera().valid()
                    && c.motion.is_none_or(Camera::valid)
                    && (1..=60).contains(&c.transition_frames)
                    && c.grade.valid()
                    && c.fade_in <= (c.frames / 2).min(90)
                    && c.fade_out <= (c.frames / 2).min(90)
                    && c.caption.chars().count() <= 240
                    && !matches!(c.media, Media::Music(_)),
                "第 {} 段参数无效，请检查时长、变速、音量、起止取景、淡入淡出和字幕",
                i + 1
            );
            validate_audio_role(&c.audio_role)?;
            c.validate_points()
                .with_context(|| format!("第 {} 段", i + 1))?;
        }
        ensure!(
            self.clips.iter().map(|c| c.markers.len()).sum::<usize>() <= 500,
            "工程最多 500 个标记"
        );
        ensure!(self.total() <= LIMIT, "时间线最长 30 分钟");
        self.validate_captions()?;
        ensure!(
            self.layers.len() <= MAX_LAYERS,
            "附加片段最多 {MAX_LAYERS} 个"
        );
        let mut inputs = 0;
        for (i, layer) in self.layers.iter().enumerate() {
            ensure!(
                layer.start < LIMIT
                    && (1..=LIMIT).contains(&layer.frames)
                    && layer.start + layer.frames <= LIMIT,
                "第 {} 个附加片段时间无效",
                i + 1
            );
            if let Some(anim) = layer.animation {
                ensure!(
                    !matches!(layer.content, Content::Sound { .. }) && anim.valid(layer.frames),
                    "第 {} 个附加片段动效无效，请检查画面类型、帧数和裁剪范围",
                    i + 1
                );
            }
            let valid = match &layer.content {
                Content::Text {
                    text, x, y, size, ..
                } => {
                    !text.trim().is_empty()
                        && text.chars().count() <= 120
                        && *x <= 100
                        && *y <= 100
                        && (20..=160).contains(size)
                }
                Content::Overlay {
                    media,
                    x,
                    y,
                    width,
                    opacity,
                    ..
                } => {
                    inputs += 1;
                    *x <= 100
                        && *y <= 100
                        && (5..=100).contains(width)
                        && *opacity <= 100
                        && !matches!(media, Media::Music(_))
                }
                Content::Sound {
                    audio_role,
                    volume,
                    fade,
                    fade_out,
                    repeat,
                    in_frame,
                    duck,
                    voice,
                    ..
                } => {
                    inputs += 1;
                    validate_audio_role(audio_role)?;
                    *volume <= 200
                        && !(*voice && *duck)
                        && *fade <= (layer.frames / 2).min(300)
                        && fade_out.is_none_or(|v| v <= (layer.frames / 2).min(300))
                        && (!repeat || *in_frame <= LIMIT)
                }
            };
            ensure!(valid, "第 {} 个附加片段参数无效", i + 1);
        }
        ensure!(
            inputs <= 32,
            "画中画和音频片段合计最多 32 个，请合并部分片段"
        );
        Ok(())
    }

    pub fn apply(&self, ops: &[Op]) -> Result<Self> {
        self.apply_observed(ops, |_, _| {})
    }

    pub(super) fn apply_observed(
        &self,
        ops: &[Op],
        mut observe: impl FnMut(&Op, &Self),
    ) -> Result<Self> {
        ensure!((1..=120).contains(&ops.len()), "每次请提交 1–120 项编辑");
        let mut t = self.clone();
        for (i, op) in ops.iter().enumerate() {
            t.change(op)
                .and_then(|_| t.validate())
                .with_context(|| format!("操作 {}", i + 1))?;
            observe(op, &t);
        }
        ensure!(&t != self, "时间线没有变化");
        Ok(t)
    }

    pub(super) fn change(&mut self, op: &Op) -> Result<()> {
        let n = self.clips.len();
        match op {
            Op::ImportSrt { srt } => self.import_srt(srt)?,
            Op::EditLine {
                line,
                text,
                start,
                end,
            } => self.edit_line(*line, text, *start, *end)?,
            Op::SplitLine { line, at, offset } => self.split_line(*line, *at, *offset)?,
            Op::MergeLines { line } => self.merge_lines(*line)?,
            Op::CutPhrases { cuts, ripple } => self.cut_phrases(cuts, *ripple)?,
            Op::Highlights { line, words } => self.highlights(*line, words)?,
            Op::CutWords {
                line,
                from,
                to,
                start,
                end,
                ripple,
            } => self.cut_phrases(
                &[super::cleanup::Cut {
                    line: *line,
                    from: *from,
                    to: *to,
                    start: *start,
                    end: *end,
                }],
                *ripple,
            )?,
            Op::Assemble {
                lines,
                padding,
                ripple,
                speech,
            } => self.assemble(lines, *padding, *ripple, speech.as_ref())?,
            Op::MoveLine {
                line,
                to_end,
                ripple,
            } => self.move_line(*line, *to_end, *ripple)?,
            Op::CutRange { start, end } => self.excise(
                &[Interval {
                    start: *start,
                    end: *end,
                }],
                false,
            )?,
            Op::Excise { ranges, ripple } => self.excise(ranges, *ripple)?,
            Op::CaptionStyle { style } => self.caption_style = *style,
            Op::Title {
                preset,
                start,
                frames,
                text,
            } => {
                ensure!(*start < self.total(), "请在主轨内添加标题");
                self.layers.push(preset.layer(*start, *frames, text));
            }
            Op::Mark { clip, at, text } => self.clips[idx(*clip, n)?].mark(*at, text)?,
            Op::Keyframe { clip, at, camera } => {
                self.clips[idx(*clip, n)?].keyframe(*at, *camera)?
            }
            Op::PasteKeys {
                clip,
                at,
                keys,
                fit,
            } => self.clips[idx(*clip, n)?].paste_keys(*at, keys, *fit)?,
            Op::LayerControl {
                index,
                locked,
                hidden,
            } => {
                let i = idx(*index, self.layers.len())?;
                let l = &mut self.layers[i];
                if let Some(v) = locked {
                    l.locked = *v;
                }
                if let Some(v) = hidden {
                    l.hidden = *v;
                }
            }
            Op::LayerTrim { index, left, right } => {
                let i = self.unlocked(*index)?;
                let l = &self.layers[i];
                ensure!(
                    left.saturating_add(*right) < l.frames,
                    "裁剪后需保留至少 1 帧"
                );
                self.layers[i] = l.slice(*left, l.frames - right)?;
            }
            Op::LayerSplit { index, at } => {
                let i = self.unlocked(*index)?;
                let l = &self.layers[i];
                ensure!(*at > 0 && *at < l.frames, "请把播放头移到附加片段内部");
                let b = l.slice(*at, l.frames)?;
                self.layers[i] = l.slice(0, *at)?;
                self.layers.insert(i + 1, b);
            }
            Op::LayerOrder { index, to } => {
                let i = self.unlocked(*index)?;
                let j = idx(*to, self.layers.len())?;
                let l = self.layers.remove(i);
                self.layers.insert(j, l);
            }
            Op::Glossary { terms } => self.terms.clone_from(terms),
            Op::Copywriting { description, tags } => {
                self.description = description.trim().to_owned();
                self.tags.clone_from(tags);
            }
            Op::Canvas { title, aspect } => {
                if let Some(v) = title {
                    self.title = v.trim().to_owned()
                }
                if let Some(v) = aspect {
                    self.aspect = v.clone()
                }
            }
            Op::Insert { at, item } => self.clips.insert(idx(*at, n + 1)?, item.clone()),
            Op::Remove { clip } => {
                self.clips.remove(idx(*clip, n)?);
            }
            Op::Duplicate { clip } => {
                let mut c = self.clips[idx(*clip, n)?].clone();
                // A repeated shot has its own dialogue, even at a boundary
                // where the text happens to be identical to the original.
                for (cue, group) in c.cues.iter_mut().zip(self.free_caption_groups()) {
                    cue.group = group;
                }
                self.clips.insert(*clip, c);
            }
            Op::Move { clip, to } => {
                let dest = idx(*to, n)?;
                let c = self.clips.remove(idx(*clip, n)?);
                self.clips.insert(dest, c);
            }
            Op::Split { clip, at } => {
                let c = &mut self.clips[idx(*clip, n)?];
                ensure!(*at > 0 && *at < c.frames, "请把播放头移到片段内部");
                let b = c.slice(*at, c.frames)?;
                *c = c.slice(0, *at)?;
                self.clips.insert(*clip, b);
            }
            Op::SliceAt { clip, points } => {
                let i = idx(*clip, n)?;
                let c = &self.clips[i];
                ensure!(
                    !points.is_empty() && points.len() <= MAX_CLIPS - n,
                    "切点为空或分割后超过 {MAX_CLIPS} 段"
                );
                let mut parts = Vec::with_capacity(points.len() + 1);
                let mut pos = 0;
                for &at in points {
                    ensure!(at > pos && at < c.frames, "切点需在片段内部且按时间递增");
                    parts.push(c.slice(pos, at)?);
                    pos = at;
                }
                parts.push(c.slice(pos, c.frames)?);
                self.clips.splice(i..=i, parts);
            }
            Op::Trim { clip, left, right } => {
                let c = &mut self.clips[idx(*clip, n)?];
                ensure!(
                    left.saturating_add(*right) < c.frames,
                    "裁剪后需保留至少 1 帧"
                );
                c.advance(*left)?;
                c.retain_motion(*left, c.frames - *right - 1);
                c.retain_cues(*left, c.frames - *right);
                c.frames -= left + right;
                c.bound_fades();
            }
            Op::Set {
                clip,
                media,
                in_frame,
                frames,
                speed,
                volume,
                audio_role,
                look,
                fit,
                mirror,
                transition,
                transition_frames,
                grade,
                caption,
                zoom,
                x,
                y,
                motion,
                clear_motion,
                fade_in,
                fade_out,
                detach_mix,
            } => {
                let c = &mut self.clips[idx(*clip, n)?];
                if (*detach_mix == Some(true) && c.mix.is_some())
                    || (c.mix.is_none()
                        && (media.is_some_and(|m| m != c.media)
                            || in_frame.is_some_and(|at| at != c.in_frame)))
                {
                    for cue in &mut c.cues {
                        cue.words.clear();
                    }
                }
                if let Some(m) = media {
                    c.media = *m;
                    c.bookend = None;
                    c.in_frame = 0;
                }
                if *detach_mix == Some(true) {
                    c.mix = None;
                    c.audio_role.clear();
                } else if let Some(role) = audio_role {
                    c.audio_role = role.trim().to_owned();
                }
                let prior_length = c.frames;
                let prior_speed = c.speed;
                if let Some(v) = speed {
                    ensure!((50..=200).contains(v), "速度范围 0.5–2 倍");
                    c.frames = ((c.frames * c.speed + v / 2) / v).max(1);
                    c.retime_cues(*v)?;
                    c.speed = *v;
                }
                if let Some(v) = frames {
                    ensure!((1..=LIMIT).contains(v), "片段时长无效");
                    c.retain_cues(0, *v);
                    c.frames = *v
                }
                c.retime_points(prior_length, speed.map(|_| prior_speed))?;
                c.bound_fades();
                if let Some(v) = in_frame {
                    c.in_frame = *v
                }
                if let Some(v) = volume {
                    c.volume = *v
                }
                if let Some(v) = caption {
                    ensure!(
                        c.cues.is_empty(),
                        "此段包含分句字幕，请在「文字稿」中逐句修改"
                    );
                    c.caption = v.trim().to_owned()
                }
                if let Some(v) = look {
                    c.look = *v
                }
                if let Some(v) = fit {
                    c.fit = *v
                }
                if let Some(v) = mirror {
                    c.mirror = *v
                }
                if let Some(v) = transition {
                    c.transition = *v
                }
                if let Some(v) = transition_frames {
                    c.transition_frames = *v
                }
                if let Some(v) = grade {
                    c.grade = *v
                }
                if let Some(v) = zoom {
                    c.zoom = *v
                }
                if let Some(v) = x {
                    c.x = *v
                }
                if let Some(v) = y {
                    c.y = *v
                }
                if *clear_motion == Some(true) {
                    ensure!(motion.is_none(), "不能同时设置和清除镜头运动");
                    c.motion = None;
                    c.keys.clear();
                } else if let Some(end) = motion {
                    c.motion = Some(*end);
                }
                if let Some(v) = fade_in {
                    c.fade_in = *v
                }
                if let Some(v) = fade_out {
                    c.fade_out = *v
                }
            }
            Op::Layer { index, item } => {
                if let Some(n) = index {
                    let i = self.unlocked(*n)?;
                    self.layers[i] = item.clone();
                } else {
                    self.layers.push(item.clone());
                }
            }
            Op::Erase { index } => {
                self.layers.remove(self.unlocked(*index)?);
            }
        }
        Ok(())
    }
    pub fn srt(&self) -> String {
        self.format_srt(true)
    }
    pub fn transcript_srt(&self) -> String {
        self.format_srt(false)
    }
    fn format_srt(&self, titles: bool) -> String {
        let mut cues: Vec<_> = self
            .transcript()
            .into_iter()
            .map(|l| (l.start, l.end, l.text))
            .collect();
        let start = self.total();
        for l in self.layers.iter().filter(|l| titles && !l.hidden) {
            if let Content::Text { text, .. } = &l.content
                && l.start < start
            {
                cues.push((l.start, start.min(l.start + l.frames), text.as_str()));
            }
        }
        cues.sort_by_key(|c| c.0);
        let mut s = String::new();
        for (i, (a, b, text)) in cues.iter().enumerate() {
            s.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                srt_time(*a),
                srt_time(*b),
                if titles {
                    super::super::finish::subtitle_text(text)
                } else {
                    text.split_whitespace().collect::<Vec<_>>().join(" ")
                }
            ));
        }
        s
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCut {
    pub name: String,
    pub revision: u64,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub timeline: Timeline,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum VersionEdit {
    Save { name: String },
    Restore { revision: u64 },
    Forget { revision: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: Uuid,
    pub revision: u64,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub timeline: Timeline,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<super::episode::Origin>,
    pub undo: Vec<Timeline>,
    pub redo: Vec<Timeline>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<SavedCut>,
    // Private correspondence stays outside cuts, templates and export snapshots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) reviews: Vec<super::reviews::Review>,
    // Keep the high-water mark even when the last review has been deleted.
    #[serde(default)]
    pub(super) review_sequence: u32,
}
impl Project {
    pub fn new(timeline: Timeline) -> Self {
        Self {
            id: Uuid::new_v4(),
            revision: 1,
            updated_at: chrono::Utc::now(),
            timeline,
            based_on: None,
            undo: vec![],
            redo: vec![],
            versions: vec![],
            reviews: vec![],
            review_sequence: 0,
        }
    }
    fn replace(&mut self, next: Timeline) {
        self.redo.clear();
        self.undo.push(std::mem::replace(&mut self.timeline, next));
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
    }
    /// Inspection, rendering, branching and restoration select the same cut.
    pub(super) fn saved_cut(&self, revision: u64) -> Result<&SavedCut> {
        let cut = self
            .versions
            .iter()
            .find(|v| v.revision == revision)
            .context("找不到命名版本")?;
        cut.timeline.validate()?;
        Ok(cut)
    }
    pub(super) fn branch(&self, revision: u64, title: Option<String>) -> Result<Self> {
        let cut = self.saved_cut(revision)?;
        // Start with a fresh project so no private notes or history cross over.
        let mut copy = Self::new(cut.timeline.clone());
        copy.timeline.title = match title {
            Some(title) => {
                let title = title.trim();
                ensure!(
                    (1..=120).contains(&title.chars().count())
                        && !title.chars().any(char::is_control),
                    "副本标题需为 1–120 字，不能含控制字符"
                );
                title.into()
            }
            None => format!("{} · {}", cut.name, cut.timeline.title)
                .chars()
                .take(120)
                .collect(),
        };
        copy.based_on = Some(super::episode::Origin {
            id: self.id,
            revision: self.revision,
            version: Some(cut.revision),
            export: None,
        });
        Ok(copy)
    }
    pub fn version(&mut self, action: VersionEdit, dry_run: bool) -> Result<()> {
        let now = chrono::Utc::now();
        match action {
            VersionEdit::Save { name } => {
                let name = name.trim();
                ensure!(
                    !name.is_empty()
                        && name.chars().count() <= 60
                        && !name.chars().any(char::is_control),
                    "版本名需为 1–60 字"
                );
                ensure!(self.versions.len() < 20, "每个工程最多保留 20 个命名版本");
                ensure!(
                    self.versions.iter().all(|v| v.name != name),
                    "版本名已存在，请换一个名称"
                );
                self.versions.push(SavedCut {
                    name: name.into(),
                    revision: self.revision,
                    created_at: now,
                    timeline: self.timeline.clone(),
                });
            }
            VersionEdit::Restore { revision } => {
                let cut = &self.saved_cut(revision)?.timeline;
                ensure!(dry_run || cut != &self.timeline, "已经是这个版本");
                self.replace(cut.clone());
            }
            VersionEdit::Forget { revision } => {
                let i = self
                    .versions
                    .iter()
                    .position(|v| v.revision == revision)
                    .context("找不到命名版本")?;
                self.versions.remove(i);
            }
        }
        self.revision += 1;
        self.updated_at = now;
        Ok(())
    }
    pub fn edit(&mut self, ops: &[Op], history: Option<&str>) -> Result<()> {
        ensure!(
            history.is_none() || ops.is_empty(),
            "一次只能执行编辑或历史操作"
        );
        match history {
            Some("undo") => self.redo.push(std::mem::replace(
                &mut self.timeline,
                self.undo.pop().context("没有可以撤销的操作")?,
            )),
            Some("redo") => self.undo.push(std::mem::replace(
                &mut self.timeline,
                self.redo.pop().context("没有可以重做的操作")?,
            )),
            None => {
                let next = self.timeline.apply(ops)?;
                self.replace(next);
            }
            _ => bail!("未知的历史操作"),
        }
        self.revision += 1;
        self.updated_at = chrono::Utc::now();
        Ok(())
    }
}
