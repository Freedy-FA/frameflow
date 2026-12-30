//! Cutaways reference only pictures and videos the caller explicitly picked.
//! Never send a library listing, asset names or speech to a model here.
use super::{
    AppState,
    assistant::{Proposal, Request},
    media::{Cache, Catalog},
    motion::Effect,
    timeline::*,
};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::collections::{HashSet, hash_map::Entry};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pool {
    sources: Vec<Media>,
    #[serde(default)]
    lines: Vec<usize>,
    #[serde(default)]
    inset: bool,
    #[serde(default)]
    fade: bool,
}

// Chinese bigrams make short names such as "灯塔" useful. Do not match
// unrelated Latin words just because they share one or two letters.
pub(super) fn tokens(value: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut prev = None;
    let mut word = String::new();
    for ch in value.chars().chain([' ']) {
        let cjk = matches!(ch, '\u{3400}'..='\u{9fff}' | '\u{3040}'..='\u{30ff}');
        if cjk {
            if let Some(a) = prev {
                out.insert(format!("{a}{ch}"));
            }
            prev = Some(ch);
        } else {
            prev = None;
        }
        if !cjk && ch.is_alphabetic() {
            word.extend(ch.to_lowercase());
        } else {
            if word.chars().count() > 1 {
                out.insert(std::mem::take(&mut word));
            }
            word.clear();
        }
    }
    out
}

impl Pool {
    pub(super) async fn resolve(
        &self,
        s: &AppState,
        cache: &Cache,
        c: &mut Catalog,
        r: &Request,
    ) -> Result<()> {
        ensure!(
            !r.model
                && matches!(
                    r.prompt.trim().trim_end_matches('。'),
                    "按台词配画面" | "按顺序配画面" | "按标记配画面"
                ),
            "配画面仅支持本机指令「按台词配画面」「按顺序配画面」或「按标记配画面」"
        );
        ensure!(
            (1..=32).contains(&self.sources.len()),
            "请在素材库选择 1–32 个画面"
        );
        ensure!(self.lines.len() <= 32, "每次最多为 32 句配画面");
        let mut seen = HashSet::new();
        for &media in &self.sources {
            ensure!(
                !matches!(media, Media::Music(_)) && seen.insert(media),
                "请选择不同的视频或图片"
            );
            if let Entry::Vacant(entry) = c.entry(media) {
                entry.insert(cache.resolve(s, media).await?);
            }
        }
        Ok(())
    }

    pub(super) fn plan(&self, t: &Timeline, catalog: &Catalog, prompt: &str) -> Result<Proposal> {
        let prompt = prompt.trim().trim_end_matches('。');
        let by_mark = prompt == "按标记配画面";
        let rows = if by_mark {
            ensure!(self.lines.is_empty(), "按标记配画面时请勿指定台词序号");
            let mut base = 0;
            let mut marks = Vec::new();
            for c in &t.clips {
                marks.extend(c.markers.iter().map(|m| (base + m.at, m.text.as_str())));
                base += c.frames;
            }
            ensure!(
                !marks.is_empty(),
                "请先按 M 添加标记或对配乐执行「标记重音」"
            );
            marks
                .iter()
                .enumerate()
                .map(|(i, &(start, text))| (start, marks.get(i + 1).map_or(base, |m| m.0), text))
                .collect::<Vec<_>>()
        } else {
            t.transcript()
                .iter()
                .map(|l| (l.start, l.end, l.text))
                .collect::<Vec<_>>()
        };
        ensure!(!rows.is_empty(), "请先在文字稿中添加字幕或识别语音");
        let slots = (32
            - t.layers
                .iter()
                .filter(|l| l.content.media().is_some())
                .count())
        .min(MAX_LAYERS - t.layers.len());
        ensure!(slots > 0, "没有可用的画面轨道，请先减少附加片段");
        let all = self.lines.is_empty();
        let mut ids = if all {
            (0..rows.len()).collect::<Vec<_>>()
        } else {
            self.lines
                .iter()
                .map(|&i| idx(i, rows.len()))
                .collect::<Result<Vec<_>>>()?
        };
        ids.sort_unstable();
        ensure!(ids.windows(2).all(|p| p[0] != p[1]), "请勿重复选择同一句");
        let by_name = prompt == "按台词配画面";
        let names = self
            .sources
            .iter()
            .map(|m| {
                let name = &catalog[m].asset.name;
                tokens(
                    name.rsplit_once('.')
                        .map_or(name.as_str(), |(stem, _)| stem),
                )
            })
            .collect::<Vec<_>>();
        let mut choices = vec![];
        let mut used = vec![0usize; names.len()];
        let mut skipped = 0;
        let mut short = 0;
        for (order, &i) in ids.iter().enumerate() {
            let (start, end, text) = rows[i];
            let duration = end - start;
            let source = if by_name {
                let terms = tokens(text);
                let winner = names
                    .iter()
                    .enumerate()
                    .filter_map(|(j, name)| {
                        let score = name.intersection(&terms).count();
                        let fits = catalog[&self.sources[j]]
                            .asset
                            .frames
                            .is_none_or(|n| n >= duration);
                        (score > 0).then_some((
                            score,
                            fits,
                            std::cmp::Reverse(used[j]),
                            std::cmp::Reverse(j),
                        ))
                    })
                    .max();
                let Some((_, _, _, std::cmp::Reverse(j))) = winner else {
                    skipped += 1;
                    continue;
                };
                j
            } else {
                order % self.sources.len()
            };
            if choices.len() == slots {
                ensure!(all, "剩余可用画面为 {slots} 条，请减少所选句子");
                break;
            }
            used[source] += 1;
            let media = self.sources[source];
            let frames = catalog[&media]
                .asset
                .frames
                .unwrap_or(duration)
                .min(duration);
            if frames < duration {
                short += 1;
            }
            let (x, y, width) = if self.inset {
                (94, 7, 32)
            } else {
                (50, 50, 100)
            };
            choices.push(Op::Layer {
                index: None,
                item: Layer {
                    start,
                    frames,
                    locked: false,
                    hidden: false,
                    animation: self.fade.then_some(Animation {
                        enter: Effect::Fade,
                        exit: Effect::Fade,
                        enter_frames: 5,
                        exit_frames: 5,
                        ..Animation::default()
                    }),
                    content: Content::Overlay {
                        media,
                        in_frame: 0,
                        x,
                        y,
                        width,
                        opacity: 100,
                        cover: !self.inset,
                    },
                },
            });
        }
        ensure!(
            !choices.is_empty(),
            "素材名与台词没有匹配的词。请换一组素材或选择「按顺序配画面」。"
        );
        let count = choices.len();
        let unit = if by_mark { "段" } else { "句" };
        let mut summary = format!("为 {count} {unit}配画面，保留主轨声音和字幕。");
        if skipped > 0 {
            summary.push_str(&format!("未匹配 {skipped} 句。"));
        }
        if short > 0 {
            summary.push_str(&format!("{short} 段素材较短，播完回到主画面。"));
        }
        let limited = ids.len() - count - skipped;
        if limited > 0 {
            summary.push_str(&format!("已到轨道上限，余下 {limited} {unit}未处理。"));
        }
        Ok(Proposal {
            summary,
            ops: choices,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_terms_ignore_numbers_and_cross_word_coincidences() {
        let names = tokens("02_海边灯塔-Aurora");
        assert_eq!(names.intersection(&tokens("看，灯塔亮了！")).count(), 1);
        assert_eq!(names.intersection(&tokens("AURORA in the sky")).count(), 1);
        assert!(names.is_disjoint(&tokens("02 海，塔 auroral")));
    }
}
