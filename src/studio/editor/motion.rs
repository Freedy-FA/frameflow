//! Title and picture-in-picture animation. Positions are offsets from the
//! editable resting position, expressed as a fraction of the output canvas.
use super::timeline::{Content, LIMIT, Layer};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plate {
    #[default]
    Plain,
    Ink,
    Moss,
    Sun,
}

impl Plate {
    pub(super) fn is_plain(&self) -> bool {
        *self == Self::Plain
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    None,
    Fade,
    Left,
    Right,
    Top,
    Bottom,
}

impl Effect {
    fn vector(self) -> (i32, i32) {
        match self {
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
            Self::Top => (0, -1),
            Self::Bottom => (0, 1),
            _ => (0, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Animation {
    pub enter: Effect,
    pub exit: Effect,
    pub enter_frames: u32,
    pub exit_frames: u32,
    /// A cut layer is a window into the original, not a new animation.
    pub offset: u32,
    pub span: Option<u32>,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            enter: Effect::None,
            exit: Effect::None,
            enter_frames: 12,
            exit_frames: 9,
            offset: 0,
            span: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pose {
    pub x: f64,
    pub y: f64,
    pub alpha: f64,
}

impl Animation {
    pub(super) fn valid(self, frames: u32) -> bool {
        let span = self.span.unwrap_or(frames);
        (1..=60).contains(&self.enter_frames)
            && (1..=60).contains(&self.exit_frames)
            && span <= LIMIT
            && self.offset <= span
            && frames <= span - self.offset
    }

    // Keep at least one fully visible frame, even on very short shots.
    pub(super) fn timing(self, frames: u32) -> (u32, u32, u32) {
        let last = self.span.unwrap_or(frames) - 1;
        let cap = last / 2;
        let len = |fx, n: u32| if fx == Effect::None { 0 } else { n.min(cap) };
        (
            len(self.enter, self.enter_frames),
            last,
            len(self.exit, self.exit_frames),
        )
    }

    pub(super) fn pose(self, frames: u32, local: u32) -> Pose {
        let (a, last, b) = self.timing(frames);
        let at = self.offset + local;
        let (effect, alpha) = if at < a {
            (self.enter, at as f64 / a as f64)
        } else if last - at < b {
            (self.exit, (last - at) as f64 / b as f64)
        } else {
            (Effect::None, 1.)
        };
        let (x, y) = effect.vector();
        let distance = 0.12 * (1. - alpha).powi(2);
        Pose {
            x: x as f64 * distance,
            y: y as f64 * distance,
            alpha,
        }
    }

    // FFmpeg evaluates these offsets at each *output* timestamp, while the
    // alpha fades below use the original layer's frame clock.
    pub(super) fn overlay(self, start: u32, frames: u32) -> (String, String, String) {
        let (a, last, b) = self.timing(frames);
        let mut filters = String::new();
        let mut x = String::new();
        let mut y = String::new();
        let at = format!("(round(t*30)-{start}+{})", self.offset);
        for (effect, length, ty, begin, elapsed) in [
            (self.enter, a, "in", 0, at.clone()),
            (self.exit, b, "out", last - b, format!("({last}-{at})")),
        ] {
            if length == 0 {
                continue;
            }
            filters.push_str(&format!(
                ",fade=t={ty}:alpha=1:st={:.8}:d={:.8}",
                super::timeline::seconds(begin),
                super::timeline::seconds(length)
            ));
            let (dx, dy) = effect.vector();
            let ramp = format!("pow(clip(1-{elapsed}/{length},0,1),2)");
            if dx != 0 {
                x.push_str(&format!("+({dx})*W*0.12*{ramp}"));
            }
            if dy != 0 {
                y.push_str(&format!("+({dy})*H*0.12*{ramp}"));
            }
        }
        (filters, x, y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitlePreset {
    Opening,
    Chapter,
    LowerThird,
    Highlight,
}
impl TitlePreset {
    pub(super) fn layer(self, start: u32, frames: u32, text: &str) -> Layer {
        use Effect::*;
        let (plate, x, y, size, enter, exit) = match self {
            Self::Opening => (Plate::Plain, 50, 32, 106, Bottom, Top),
            Self::Chapter => (Plate::Moss, 50, 18, 68, Top, Fade),
            Self::LowerThird => (Plate::Ink, 50, 72, 60, Left, Left),
            Self::Highlight => (Plate::Sun, 50, 57, 76, Bottom, Fade),
        };
        Layer {
            start,
            frames,
            hidden: false,
            locked: false,
            animation: Some(Animation {
                enter,
                exit,
                ..Animation::default()
            }),
            content: Content::Text {
                text: text.trim().to_owned(),
                x,
                y,
                size,
                plate,
                yellow: false,
            },
        }
    }
}
