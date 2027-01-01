//! Edits use integer, half-open intervals on the original timeline. A batch
//! is projected once, so multiple cuts never round the same source offset twice.
use super::timeline::{Camera, Clip, Content, LIMIT, Layer, MAX_CLIPS, MAX_LAYERS, Timeline, idx};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub at: u32,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    pub at: u32,
    pub camera: Camera,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Grade {
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
}
impl Grade {
    pub(super) fn valid(self) -> bool {
        (-50..=50).contains(&self.brightness)
            && (-100..=100).contains(&self.contrast)
            && (-100..=100).contains(&self.saturation)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionPreset {
    #[default]
    Classic,
    Gold,
    Box,
    Mint,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CaptionStyle {
    pub preset: CaptionPreset,
    /// Zero keeps the original aspect-dependent size.
    pub size: u32,
    pub bottom: u32,
    pub hidden: bool,
}
impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            preset: CaptionPreset::Classic,
            size: 0,
            bottom: 14,
            hidden: false,
        }
    }
}
impl CaptionStyle {
    pub(super) fn valid(self) -> bool {
        (self.size == 0 || (24..=120).contains(&self.size)) && (2..=85).contains(&self.bottom)
    }
}

impl Clip {
    pub(super) fn validate_points(&self) -> Result<()> {
        ensure!(
            self.keys.len() <= 24 && (self.keys.is_empty() || self.motion.is_some()),
            "每段最多 24 个中间关键帧，且需有片尾取景"
        );
        let mut prev = 0;
        for k in &self.keys {
            ensure!(
                k.at > prev && k.at < self.frames - 1 && k.camera.valid(),
                "关键帧必须有序、不重复且位于首尾帧之间"
            );
            prev = k.at;
        }
        ensure!(
            self.markers.windows(2).all(|p| p[0].at < p[1].at)
                && self.markers.iter().all(|m| m.at < self.frames
                    && !m.text.trim().is_empty()
                    && m.text.chars().count() <= 60
                    && !m.text.chars().any(char::is_control)),
            "标记需按时间排列，每帧可有一个 1–60 字的标记"
        );
        Ok(())
    }
    pub(super) fn mark(&mut self, at: u32, text: &str) -> Result<()> {
        ensure!(at < self.frames, "标记需在片段内");
        self.markers.retain(|m| m.at != at);
        if !text.trim().is_empty() {
            self.markers.push(Marker {
                at,
                text: text.trim().into(),
            });
            self.markers.sort_by_key(|m| m.at);
        }
        Ok(())
    }
    pub(super) fn keyframe(&mut self, at: u32, camera: Option<Camera>) -> Result<()> {
        ensure!(at < self.frames, "关键帧需在片段内");
        if at == 0 {
            let a = camera.context("不能移除起始取景")?;
            self.zoom = a.zoom;
            self.x = a.x;
            self.y = a.y;
        } else if at == self.frames - 1 {
            ensure!(
                camera.is_some() || self.keys.is_empty(),
                "请先移除中间关键帧"
            );
            self.motion = camera;
        } else {
            self.keys.retain(|k| k.at != at);
            if let Some(camera) = camera {
                if self.motion.is_none() {
                    self.motion = Some(self.camera());
                }
                self.keys.push(Keyframe { at, camera });
                self.keys.sort_by_key(|k| k.at);
            }
        }
        Ok(())
    }
    pub(super) fn camera_path(&self) -> Result<Vec<Keyframe>> {
        let end = self.motion.context("来源片段没有运镜，请先添加关键帧")?;
        ensure!(
            self.frames > 1 && (!self.keys.is_empty() || self.camera() != end),
            "来源片段没有可复用的运镜"
        );
        let mut path = vec![Keyframe {
            at: 0,
            camera: self.camera(),
        }];
        path.extend_from_slice(&self.keys);
        path.push(Keyframe {
            at: self.frames - 1,
            camera: end,
        });
        Ok(path)
    }

    /// Sample a smoothstep into ordinary editable knots. Every renderer can
    /// continue using linear interpolation, including after splits and trims.
    pub(super) fn smooth_zoom(&self, peak: u32, back: bool) -> Result<Vec<Keyframe>> {
        ensure!(
            peak > self.zoom && peak <= 300,
            "推近缩放需高于当前取景且不超过 300%"
        );
        let last = self.frames - 1;
        let turn = if back { last / 2 } else { last };
        ensure!(turn >= 4, "片段过短，平滑推近至少 5 帧，推近回落至少 9 帧");
        let steps = turn.min(8);
        let mut path = Vec::new();
        for i in 0..=steps {
            let at = (turn * i + steps / 2) / steps;
            let t = f64::from(at) / f64::from(turn);
            let zoom =
                self.zoom + (f64::from(peak - self.zoom) * t * t * (3. - 2. * t)).round() as u32;
            path.push(Keyframe {
                at,
                camera: Camera {
                    zoom,
                    ..self.camera()
                },
            });
        }
        if back {
            for i in (0..steps as usize).rev() {
                let k = path[i];
                let at = last - (k.at * (last - turn) + turn / 2) / turn;
                path.push(Keyframe {
                    at,
                    camera: k.camera,
                });
            }
        }
        Ok(path)
    }

    /// Clipboard times are offsets from the first copied knot. Normal paste
    /// preserves both endpoints. Fit maps the selection to a stationary shot.
    pub(super) fn paste_keys(&mut self, at: u32, keys: &[Keyframe], fit: bool) -> Result<()> {
        ensure!(
            keys.first().is_some_and(|key| key.at == 0)
                && keys.windows(2).all(|pair| pair[0].at < pair[1].at),
            "粘贴的关键帧偏移须从 0 开始，严格递增"
        );
        ensure!(
            keys.iter().all(|k| k.camera.valid() && k.at < LIMIT),
            "关键帧取景或时间超出范围"
        );
        if fit {
            ensure!(
                at == 0 && self.frames >= 2 && (2..=26).contains(&keys.len()),
                "整段适配须从第 0 帧开始，至少 2 帧，选择 2–26 个点"
            );
            ensure!(
                self.motion.is_none() && self.keys.is_empty(),
                "当前片段已有运镜，整组未粘贴"
            );
            let first = keys[0].camera;
            ensure!(
                self.camera() == first
                    || self.camera()
                        == (Camera {
                            zoom: 100,
                            x: 50,
                            y: 50
                        }),
                "当前片段已有自定义取景，整组未粘贴"
            );
            let last = keys[keys.len() - 1];
            let middle = &keys[1..keys.len() - 1];
            let mut scaled = middle.to_vec();
            scale_keys(&mut scaled, last.at + 1, self.frames)?;
            self.zoom = first.zoom;
            self.x = first.x;
            self.y = first.y;
            self.keys = scaled;
            self.motion = Some(last.camera);
            return Ok(());
        }
        ensure!(
            self.keys.len() + keys.len() <= 24,
            "每段最多 24 个中间关键帧"
        );
        let mut merged = self.keys.clone();
        for key in keys {
            let dest = at.checked_add(key.at).context("关键帧偏移过大")?;
            ensure!(
                (1..self.frames - 1).contains(&dest),
                "粘贴位置须在首尾帧之间，请移动播放头或减少选点"
            );
            ensure!(
                !self.keys.iter().any(|k| k.at == dest),
                "片内第 {dest} 帧已有关键帧，整组未粘贴"
            );
            merged.push(Keyframe {
                at: dest,
                camera: key.camera,
            });
        }
        merged.sort_by_key(|key| key.at);
        self.keys = merged;
        self.motion = Some(self.motion.unwrap_or_else(|| self.camera()));
        Ok(())
    }
    pub(super) fn camera_at(&self, at: u32) -> Camera {
        let Some(end) = self.motion else {
            return self.camera();
        };
        if self.frames <= 1 {
            return self.camera();
        }
        let i = self.keys.partition_point(|k| k.at <= at);
        let a = if i == 0 {
            Keyframe {
                at: 0,
                camera: self.camera(),
            }
        } else {
            self.keys[i - 1]
        };
        let b = self.keys.get(i).copied().unwrap_or(Keyframe {
            at: self.frames - 1,
            camera: end,
        });
        let n = b.at - a.at;
        let k = at.min(b.at) - a.at;
        let lerp = |x, y| (x * (n - k) + y * k + n / 2) / n;
        Camera {
            zoom: lerp(a.camera.zoom, b.camera.zoom),
            x: lerp(a.camera.x, b.camera.x),
            y: lerp(a.camera.y, b.camera.y),
        }
    }
    pub(super) fn retime_points(&mut self, old: u32, speed: Option<u32>) -> Result<()> {
        if old == self.frames {
            return Ok(());
        }
        // Framing follows the duration. Markers follow source time so that
        // changing just the out point cannot move notes on retained footage.
        scale_keys(&mut self.keys, old, self.frames)?;
        if let Some(prior_speed) = speed {
            for m in &mut self.markers {
                m.at = (m.at * prior_speed + self.speed / 2) / self.speed;
            }
        }
        self.markers.retain(|m| m.at < self.frames);
        Ok(())
    }
}

fn scale_keys(keys: &mut [Keyframe], old: u32, frames: u32) -> Result<()> {
    for k in keys.iter_mut() {
        k.at = ((k.at as u64 * (frames - 1) as u64 + ((old - 1) / 2) as u64) / (old - 1) as u64)
            as u32;
    }
    ensure!(
        keys.iter().all(|k| k.at > 0 && k.at < frames - 1)
            && keys.windows(2).all(|k| k[0].at < k[1].at),
        "时长过短，关键帧将重叠，请先移除相邻关键帧"
    );
    Ok(())
}

impl Layer {
    pub(super) fn slice(&self, start: u32, end: u32) -> Result<Self> {
        let mut part = self.clone();
        part.start += start;
        part.frames = end - start;
        if let Some(anim) = &mut part.animation
            && (start != 0 || end != self.frames)
        {
            // Preserve the animation clock even through repeated cuts.
            anim.span.get_or_insert(self.frames);
            anim.offset += start;
        }
        match &mut part.content {
            Content::Text { .. } => {}
            Content::Overlay { in_frame, .. } => {
                *in_frame = in_frame.checked_add(start).context("画中画入点过大")?
            }
            Content::Sound {
                in_frame,
                fade,
                fade_out,
                ..
            } => {
                *in_frame = in_frame.checked_add(start).context("音频入点过大")?;
                let tail = if end == self.frames {
                    fade_out.unwrap_or(*fade).min(part.frames / 2)
                } else {
                    0
                };
                *fade = if start == 0 {
                    (*fade).min(part.frames / 2)
                } else {
                    0
                };
                *fade_out = (tail != *fade).then_some(tail);
            }
        }
        Ok(part)
    }
}

// Map each retained source interval to its start in the new timeline.
// Include the unused tail so a layer beyond the main track remains editable.
pub(super) fn retained(ranges: &[Interval], total: u32) -> Result<Vec<(Interval, u32)>> {
    ensure!(
        (1..=1500).contains(&ranges.len()),
        "请选择 1–1500 个剪除区间"
    );
    let mut ranges = ranges.to_vec();
    ranges.sort_by_key(|r| r.start);
    let mut spans = vec![];
    let (mut cursor, mut removed) = (0, 0);
    for r in ranges {
        ensure!(r.start < r.end && r.end <= total, "剪掉的区间必须在主轨内");
        if r.start > cursor {
            spans.push((
                Interval {
                    start: cursor,
                    end: r.start,
                },
                cursor - removed,
            ));
        }
        removed += r.end.saturating_sub(cursor.max(r.start));
        cursor = cursor.max(r.end);
    }
    if cursor < LIMIT {
        spans.push((
            Interval {
                start: cursor,
                end: LIMIT,
            },
            cursor - removed,
        ));
    }
    Ok(spans)
}

impl Timeline {
    pub(super) fn unlocked(&self, index: usize) -> Result<usize> {
        let i = idx(index, self.layers.len())?;
        ensure!(
            !self.layers[i].locked,
            "第 {index} 个附加片段已锁定，请先解锁"
        );
        Ok(i)
    }
    pub(super) fn excise(&mut self, ranges: &[Interval], ripple: bool) -> Result<()> {
        self.remap(&retained(ranges, self.total())?, ripple, false)
    }

    // Rotate a sentence and the picture before/after it. Unlike assembly,
    // preserve every frame, including pauses, silent shots and layer tails.
    pub(super) fn move_line(&mut self, line: usize, to_end: bool, ripple: bool) -> Result<()> {
        let rows = self.transcript();
        let row = &rows[idx(line, rows.len()).context("找不到指定台词")?];
        let (a, b, total) = (row.start, row.end, self.total());
        let spans = if to_end {
            ensure!(b < total, "这句已在片尾");
            [(0, a), (b, total), (a, b)]
        } else {
            ensure!(a > 0, "这句已在片头");
            [(a, b), (0, a), (b, total)]
        };
        let mut dest = 0;
        let mut keep = Vec::new();
        for (start, end) in spans.into_iter().chain([(total, LIMIT)]) {
            if start < end {
                keep.push((Interval { start, end }, dest));
                dest += end - start;
            }
        }
        self.remap(&keep, ripple, true)
    }

    // Each number refers to the original transcript, even when repeated.
    // A handle may include silence but never words from a neighbouring line.
    pub(super) fn assemble(
        &mut self,
        lines: &[usize],
        padding: u32,
        ripple: bool,
        speech: Option<&super::grouping::SpeechCut>,
    ) -> Result<()> {
        ensure!((1..=1500).contains(&lines.len()), "请选择 1–1500 句");
        ensure!(padding <= 60, "每侧留白最多 60 帧");
        let rows = self.transcript();
        let total = self.total();
        let mut runs: Vec<Interval> = vec![];
        let intervals = if let Some(cut) = speech {
            ensure!(padding == 0, "按时长剪口播时不支持额外留白");
            cut.intervals(&rows, lines)?
                .into_iter()
                .map(|r| (r, r.start))
                .collect()
        } else {
            lines
                .iter()
                .map(|&line| {
                    let i = idx(line, rows.len()).with_context(|| format!("找不到第 {line} 句"))?;
                    let row = &rows[i];
                    let start = row.start.saturating_sub(padding).max(if i == 0 {
                        0
                    } else {
                        rows[i - 1].end
                    });
                    let end = (row.end + padding).min(rows.get(i + 1).map_or(total, |r| r.start));
                    Ok((Interval { start, end }, row.start))
                })
                .collect::<Result<Vec<_>>>()?
        };
        for (Interval { start, end }, speech_start) in intervals {
            // Join touching handles only if the *speech* is in forward order.
            if let Some(last) = runs.last_mut()
                && last.end <= speech_start
                && last.end >= start
            {
                last.end = end;
            } else {
                runs.push(Interval { start, end });
            }
        }
        let mut keep = Vec::with_capacity(runs.len());
        let mut dest = 0;
        for run in runs {
            keep.push((run, dest));
            dest += run.end - run.start;
            ensure!(dest <= LIMIT, "组片后超过 30 分钟，请减少句子");
        }
        self.remap(&keep, ripple, true)
    }

    // Spans are in output order. Copy each source from the untouched project,
    // including when a range crosses several cuts or appears more than once.
    fn remap(&mut self, keep: &[(Interval, u32)], ripple: bool, assemble: bool) -> Result<()> {
        let mut clips = Vec::new();
        let mut free = self.free_caption_groups();
        let mut used = std::collections::HashSet::new();
        for &(r, _) in keep {
            let mut groups = std::collections::HashMap::new();
            let mut pos = 0;
            for c in &self.clips {
                let start = r.start.max(pos);
                let end = r.end.min(pos + c.frames);
                if start < end {
                    ensure!(
                        clips.len() < MAX_CLIPS,
                        "编辑后主轨超过 {MAX_CLIPS} 段，请减少选区"
                    );
                    let mut part = if start == pos && end == pos + c.frames {
                        c.clone()
                    } else {
                        c.slice(start - pos, end - pos)?
                    };
                    if assemble {
                        // Keep fragments across camera cuts together within a
                        // take, but never merge an instant replay with itself.
                        for cue in &mut part.cues {
                            let dst = groups.entry(cue.group).or_insert_with(|| {
                                if used.insert(cue.group) {
                                    Some(cue.group)
                                } else {
                                    free.next()
                                }
                            });
                            cue.group = dst.context("字幕编号不足")?;
                        }
                    }
                    clips.push(part);
                }
                pos += c.frames;
                if pos >= r.end {
                    break;
                }
            }
        }
        self.clips = clips;
        if !ripple {
            return Ok(());
        }
        let mut layers: Vec<Layer> = vec![];
        for l in &self.layers {
            if l.locked {
                layers.push(l.clone());
                continue;
            }
            let first = layers.len();
            for &(r, offset) in keep {
                let a = l.start.max(r.start);
                let b = (l.start + l.frames).min(r.end);
                if a >= b {
                    continue;
                }
                let dest = offset + (a - r.start);
                if layers.len() > first
                    && l.animation.is_none()
                    && matches!(l.content, Content::Text { .. })
                    && let Some(prev) = layers.last_mut()
                    && prev.start + prev.frames == dest
                {
                    prev.frames += b - a;
                } else {
                    ensure!(
                        layers.len() < MAX_LAYERS,
                        "联动后附加片段过多，请减少选区或锁定背景轨道"
                    );
                    let mut part = l.slice(a - l.start, b - l.start)?;
                    part.start = dest;
                    layers.push(part);
                }
            }
        }
        self.layers = layers;
        Ok(())
    }
}
