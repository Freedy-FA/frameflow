//! Compile validated edits to local FFmpeg jobs. Both scales use the same
//! composition. Only generated filenames enter the playlist and filter graph.
use super::{
    super::finish,
    media::{Catalog, Source},
    precision::CaptionPreset,
    timeline::*,
};
use crate::{analysis, config::Config, montage::execute, providers::ffmpeg};
use anyhow::{Context, Result, ensure};
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::{
    fs,
    io::{self, AsyncReadExt, AsyncSeekExt},
    process::Command,
};

const SAMPLES: u32 = 48000 / FPS;
fn sec(frame: u32) -> String {
    format!("{:.8}", seconds(frame))
}

fn command(cfg: &Config) -> Command {
    let mut cmd = Command::new(&cfg.ffmpeg_command);
    cmd.args(["-nostdin", "-v", "error", "-y"]);
    cmd
}
fn input(cmd: &mut Command, src: &Source, start: u32) {
    cmd.args(src.options);
    if src.asset.frames.is_none() {
        cmd.args(["-framerate", "30"]);
    } else if start > 0 {
        cmd.args(["-ss", &sec(start)]);
    }
    cmd.arg("-i").arg(&src.path);
}
fn h264(cmd: &mut Command, preview: bool) {
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        if preview { "ultrafast" } else { "veryfast" },
        "-crf",
        if preview { "24" } else { "18" },
        "-pix_fmt",
        "yuv420p",
        "-video_track_timescale",
        "90000",
    ]);
}

// Map a moving source rectangle to the four output corners. Subpixel
// sampling avoids the two-pixel jumps of a moving YUV420 crop. Bound the
// working raster for panoramic stills, retaining the original aspect in
// the normalized source coordinates. perspective counts frames from one.
fn motion_filter(c: &Clip, end: Camera, src: &Source, w: u32, h: u32) -> String {
    let ratio = (w as f64 * src.asset.height as f64) / (h as f64 * src.asset.width as f64);
    // Sum the completed ramps and the one currently in progress. No
    // discontinuity at a knot, even when the path returns to its origin.
    let tween = |get: fn(Camera) -> u32| {
        let mut at = 0;
        let mut v = get(c.camera()) as i32;
        let mut expr = format!("({v}");
        for k in c.keys.iter().copied().chain([Keyframe {
            at: c.frames - 1,
            camera: end,
        }]) {
            let next = get(k.camera) as i32;
            if v != next {
                expr.push_str(&format!(
                    "+({})*clip((in-1-{at})/{},0,1)",
                    next - v,
                    k.at - at
                ));
            }
            at = k.at;
            v = next;
        }
        format!("{expr})")
    };
    let zoom = tween(|v| v.zoom);
    let axis = |size: &str, fraction: f64, value: String| {
        let span = format!("({size}*{:.10}/{zoom})", 100. * fraction.min(1.));
        let start = format!("(({size}-{span})*{value}/100)");
        let stop = format!("{start}+{span}");
        (start, stop)
    };
    let (x0, x1) = axis("W", ratio, tween(|v| v.x));
    let (y0, y1) = axis("H", 1. / ratio, tween(|v| v.y));
    format!(
        "scale='max(2,min(iw,{w}*2))':'max(2,min(ih,{h}*2))',format=yuv420p,perspective=x0='{x0}':y0='{y0}':x1='{x1}':y1='{y0}':x2='{x0}':y2='{y1}':x3='{x1}':y3='{y1}':eval=frame:interpolation=cubic,scale={w}:{h},setsar=1"
    )
}

async fn shot(
    cfg: &Config,
    c: &Clip,
    src: &Source,
    dims: (u32, u32),
    work: &Path,
    index: usize,
    output: Output,
) -> Result<()> {
    let (outer_w, outer_h) = dims;
    // Crop/animate within the foreground aperture. This keeps a portrait
    // source intact when a landscape project uses letterboxing or a soft bed.
    let (w, h) = if c.fit == Fit::Cover {
        dims
    } else {
        let ratio = f64::from(src.asset.width) / f64::from(src.asset.height.max(1));
        let even = |v: f64| ((v / 2.).round() as u32).max(1) * 2;
        (
            even((f64::from(outer_h) * ratio).min(f64::from(outer_w))),
            even((f64::from(outer_w) / ratio).min(f64::from(outer_h))),
        )
    };
    let mut cmd = command(cfg);
    cmd.args(["-progress", "pipe:1"]);
    input(&mut cmd, src, c.in_frame);
    // A still has exactly one input frame. Retiming it before fps can drop
    // that frame at EOF, leaving tpad with nothing to extend. Its duration
    // is already expressed in output frames (its attached mix may retime).
    let (speed, pad) = if src.asset.frames.is_some() {
        (c.speed, 8)
    } else {
        (100, -1)
    };
    let flip = if c.mirror { "hflip," } else { "" };
    let rate = format!(
        "{flip}settb=AVTB,setpts=(PTS-STARTPTS)*100/{speed},fps=30:start_time=0:round=near:eof_action=pass"
    );
    let extend = format!(
        "tpad=stop_mode=clone:stop={pad},trim=end_frame={}",
        c.frames
    );
    let movement = c
        .motion
        .filter(|v| (*v != c.camera() || !c.keys.is_empty()) && c.frames > 1);
    let framing = if let Some(end) = movement {
        motion_filter(c, end, src, w, h)
    } else {
        format!(
            "crop='max(2,trunc(min(iw,ih*{w}/{h})*50/{})*2)':'max(2,trunc(min(ih,iw*{h}/{w})*50/{})*2)':(iw-ow)*{}/100:(ih-oh)*{}/100,scale={w}:{h},setsar=1,format=yuv420p",
            c.zoom, c.zoom, c.x, c.y
        )
    };
    let mut vf = if c.fit == Fit::Blur && (w, h) != dims {
        // Downsample the background before blurring. Avoid scaling arbitrary
        // panoramic input to a huge intermediate frame by cropping first.
        let (bw, bh) = (outer_w / 4, outer_h / 4);
        format!(
            "{rate},{extend},split=2[bg][fg];[bg]crop='max(2,trunc(min(iw,ih*{outer_w}/{outer_h})/2)*2)':'max(2,trunc(min(ih,iw*{outer_h}/{outer_w})/2)*2)',scale={bw}:{bh},setsar=1,gblur=sigma=7,eq=brightness=-0.12,scale={outer_w}:{outer_h}[bed];[fg]{framing}[subject];[bed][subject]overlay=(W-w)/2:(H-h)/2:shortest=1"
        )
    } else {
        let mut chain = if movement.is_some() {
            format!("{rate},{extend},{framing}")
        } else {
            format!("{rate},{framing},{extend}")
        };
        if (w, h) != dims {
            chain.push_str(&format!(
                ",pad={outer_w}:{outer_h}:(ow-iw)/2:(oh-ih)/2:black"
            ));
        }
        chain
    };
    if let Some(filter) = c.look.filter() {
        vf.push(',');
        vf.push_str(filter);
    }
    if c.grade != Grade::default() {
        let g = c.grade;
        vf.push_str(&format!(
            ",eq=brightness={:.2}:contrast={:.2}:saturation={:.2}",
            g.brightness as f64 / 100.,
            (100 + g.contrast) as f64 / 100.,
            (100 + g.saturation) as f64 / 100.
        ));
    }
    if c.fade_in > 0 {
        vf.push_str(&format!(",fade=in:s=0:n={}", c.fade_in));
    }
    if c.fade_out > 0 {
        vf.push_str(&format!(
            ",fade=out:s={}:n={}",
            c.frames - c.fade_out,
            c.fade_out
        ));
    }
    // Freeze only the previous displayed frame. Never read trimmed-out
    // source frames, or shorten the edit and move the voice mix or titles.
    if let Some((name, n)) = c.incoming_transition(index) {
        cmd.args(["-sseof", "-0.12", "-i"])
            .arg(work.join(format!("v{}.mp4", index - 1)));
        let graph = format!(
            "[1:v]reverse,trim=end_frame=1,settb=1/30,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop={},format=yuv444p[old];[0:v]{vf},format=yuv444p[new];[old][new]xfade=transition={name}:duration={}:offset=0,format=yuv420p[v]",
            n + 1,
            sec(n)
        );
        filter_graph(&mut cmd, work, &graph).await?;
        cmd.args(["-map", "[v]"]);
    } else if vf.len() > 8000 {
        filter_graph(&mut cmd, work, &format!("[0:v]{vf}[v]")).await?;
        cmd.args(["-map", "[v]"]);
    } else {
        cmd.args(["-map", "0:v:0", "-vf", &vf]);
    }
    let frames = output.limit(c.frames);
    cmd.args([
        "-an",
        "-sn",
        "-dn",
        "-map_metadata",
        "-1",
        "-frames:v",
        &frames.to_string(),
    ]);
    h264(&mut cmd, output != Output::Export);
    let log = execute(cmd.arg(work.join(format!("v{index}.mp4")))).await?;
    let actual = log
        .lines()
        .filter_map(|s| s.strip_prefix("frame="))
        .next_back()
        .and_then(|s| s.trim().parse::<u32>().ok());
    ensure!(
        actual == Some(frames),
        "可解码画面不足，请提前入点或更换素材"
    );
    Ok(())
}

// A dense camera path or many overlays can exceed Windows' command-line
// limit. Only generated filter expressions enter this private render folder.
async fn filter_graph(cmd: &mut Command, work: &Path, graph: &str) -> Result<()> {
    if cfg!(windows) && graph.len() > 8000 {
        let path = work.join("filters.txt");
        fs::write(&path, graph).await?;
        // FFmpeg 9 removed -filter_complex_script. Probe the option on the
        // installed binary, including older portable Windows builds.
        let probe = Command::new(cmd.as_std().get_program())
            .args(["-hide_banner", "-h", "full"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await?;
        let legacy = String::from_utf8_lossy(&probe.stdout).contains("-filter_complex_script");
        cmd.arg(if legacy {
            "-filter_complex_script"
        } else {
            "-/filter_complex"
        })
        .arg(fs::canonicalize(path).await?);
    } else {
        cmd.args(["-filter_complex", graph]);
    }
    Ok(())
}

fn fades(n: u32, a: u32, b: u32) -> String {
    let mut f = String::new();
    if a > 0 {
        f.push_str(&format!(",afade=in:ss=0:ns={}", a * SAMPLES));
    }
    if b > 0 {
        f.push_str(&format!(
            ",afade=out:ss={}:ns={}",
            (n - b) * SAMPLES,
            b * SAMPLES
        ));
    }
    f
}

// Append an exact number of stereo samples per shot. No AAC encoder delay
// at internal cuts. Silence takes the place of stills and muted footage.
pub(super) async fn audio(
    cfg: &Config,
    c: &Clip,
    catalog: &Catalog,
    work: &Path,
    track: &mut fs::File,
    end: u32,
) -> Result<()> {
    let (key, start) = c.audio();
    let src = &catalog[&key];
    if src.asset.has_audio && c.volume > 0 {
        let mut cmd = command(cfg);
        cmd.args(["-t", &sec(c.source_span(c.frames).max(1))]);
        input(&mut cmd, src, start);
        let tempo = if c.speed == 100 {
            String::new()
        } else {
            format!(",atempo={:.4}", c.speed as f64 / 100.)
        };
        let filter = format!(
            "aresample=48000:async=1:first_pts=0{tempo},volume={:.3}{}",
            c.volume as f64 / 100.,
            fades(c.frames, c.fade_in, c.fade_out)
        );
        let part = work.join("part.pcm");
        execute(
            cmd.args([
                "-vn", "-map", "0:a:0", "-ar", "48000", "-ac", "2", "-af", &filter, "-f", "s16le",
            ])
            .arg(&part),
        )
        .await?;
        let mut file = fs::File::open(&part)
            .await?
            .take(u64::from(c.frames * SAMPLES) * 4);
        io::copy(&mut file, track).await?;
    }
    let offset = u64::from(end * SAMPLES) * 4;
    track.set_len(offset).await?;
    track.seek(std::io::SeekFrom::Start(offset)).await?;
    Ok(())
}

pub(super) fn subtitles(t: &Timeline) -> Result<Option<String>> {
    let (w, h) = ffmpeg::dimensions(&t.aspect)?;
    let mut ass = finish::ass_header(w, h);
    let pos = t.total();
    // ASS stores centiseconds. Rounding a boundary such as frame 2 up
    // to 0.07 would make libass display it one frame late at 30 fps.
    let clock = |n: u32| finish::timestamp(f64::from(n * 100 / FPS) / 100.);
    let style = t.caption_style;
    let size = if style.size > 0 {
        style.size
    } else if h > w {
        62
    } else {
        52
    };
    let paint = match style.preset {
        CaptionPreset::Classic => "",
        CaptionPreset::Gold => r"\c&H60E5FF&\bord5\3c&H151517&",
        CaptionPreset::Box => r"\bord9\3c&H151814&\3a&H14&\shad0",
        CaptionPreset::Mint => r"\c&HC0FFD6&\bord5\shad3",
    };
    // A boxed style needs BorderStyle=3, distinct from titles.
    if style.preset == CaptionPreset::Box
        || t.layers
            .iter()
            .any(|l| matches!(l.content, Content::Text { plate, .. } if !plate.is_plain()))
    {
        let original = ass
            .lines()
            .find(|l| l.starts_with("Style: Main,"))
            .context("字幕样式缺失")?;
        let boxed = original
            .replace("Style: Main,", "Style: Box,")
            .replace(",1,4,1,2,75,", ",3,4,1,2,75,");
        ass = ass.replace("[Events]", &format!("{boxed}\n[Events]"));
    }
    let name = if style.preset == CaptionPreset::Box {
        "Box"
    } else {
        "Main"
    };
    let format = if style == CaptionStyle::default() {
        String::new()
    } else {
        format!(
            "{{\\fs{size}\\an2\\pos({},{}){paint}}}",
            w / 2,
            h * (100 - style.bottom) / 100
        )
    };
    for line in t.transcript().into_iter().filter(|_| !style.hidden) {
        let chars: Vec<_> = finish::subtitle_text(line.text).chars().collect();
        let width = if w > h { 40 } else { 26 };
        let width = width.min(((w - 150) * 2 / size) as usize);
        let count = chars.len().div_ceil(width) as u32;
        if count == 0 {
            continue;
        }
        let duration = line.end - line.start;
        let mut edges: Vec<_> = (0..=count)
            .map(|n| line.start + (duration * n).div_ceil(count))
            .collect();
        let display_words = line.display_words(&chars);
        edges.extend(display_words.iter().flat_map(|v| [v.start, v.end]));
        edges.sort_unstable();
        edges.dedup();
        // Each highlighted run is one static ASS event. Source text has
        // already been escaped, so only our own tags can change the color.
        let mut words = display_words.iter().peekable();
        for pair in edges.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            while words.peek().is_some_and(|word| word.end <= a) {
                words.next();
            }
            let active = words.peek().filter(|word| word.start <= a);
            let page = active.map_or(((a - line.start) * count / duration) as usize, |word| {
                word.from / width
            });
            let mut start = page * width;
            if let Some(word) = active
                && word.to > start + width
            {
                start = word.from;
            }
            let end = (start + width).min(chars.len());
            let text = if let Some(word) = active {
                let color = if style.preset == CaptionPreset::Gold {
                    "FFFFFF"
                } else {
                    "60E5FF"
                };
                let left = chars[start..word.from].iter().collect::<String>();
                let right = chars[word.to.min(end)..end].iter().collect::<String>();
                let focus = chars[word.from..word.to.min(end)]
                    .iter()
                    .collect::<String>();
                format!("{left}{{\\1c&H{color}&}}{focus}{{\\1c&HFFFFFF&{paint}}}{right}")
            } else {
                chars[start..end].iter().collect::<String>()
            };
            ass.push_str(&format!(
                "Dialogue: 0,{},{},{name},,0,0,0,,{format}{text}\n",
                clock(a),
                clock(b)
            ));
        }
    }
    for (index, layer) in t.layers.iter().enumerate().filter(|(_, l)| !l.hidden) {
        if let Content::Text {
            text,
            x,
            y,
            size,
            yellow,
            plate,
        } = &layer.content
            && layer.start < pos
        {
            let color = if *plate == Plate::Sun {
                "&H16231C&"
            } else if *yellow {
                "&H60E5FF&"
            } else {
                "&HFFFFFF&"
            };
            let background = match plate {
                Plate::Plain => "",
                Plate::Ink => r"\3c&H211D19&",
                Plate::Moss => r"\3c&H334D27&",
                Plate::Sun => r"\3c&H60E5FF&",
            };
            let (style, border) = if plate.is_plain() {
                ("Main", "")
            } else {
                ("Box", r"\bord14\shad0\3a&H00&")
            };
            let plain = finish::subtitle_text(text);
            let anim = layer.animation.unwrap_or_default();
            let (enter, last, exit) = anim.timing(layer.frames);
            let stop = layer.frames.min(pos - layer.start);
            // Only the moving edges need per-frame events. Keep the entire
            // stationary middle as one event, even on a 30-minute title.
            let mut i = 0;
            while i < stop {
                let pose = anim.pose(layer.frames, i);
                let at = i + anim.offset;
                let next = if (enter..=last - exit).contains(&at) {
                    stop.min(last - exit + 1 - anim.offset)
                } else {
                    i + 1
                };
                if pose.alpha > 0. {
                    let start = clock(layer.start + i);
                    let end = clock(layer.start + next);
                    let alpha = if pose.alpha < 1. {
                        format!(r"\alpha&H{:02X}&", ((1. - pose.alpha) * 255.).round() as u8)
                    } else {
                        String::new()
                    };
                    let px = (w * x / 100) as i32 + (pose.x * w as f64).round() as i32;
                    let py = (h * y / 100) as i32 + (pose.y * h as f64).round() as i32;
                    ass.push_str(&format!("Dialogue: {},{start},{end},{style},,0,0,0,,{{\\an5\\pos({px},{py})\\fs{size}\\c{color}{border}{background}{alpha}}}{plain}\n",index+1));
                }
                i = next;
            }
        }
    }
    Ok(ass.contains("\nDialogue:").then_some(ass))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Output {
    Preview,
    /// Exclusive end on the current clock. Keep the original motion, fade,
    /// transition and subtitle clocks even for a one-frame inspection.
    Samples(u32),
    Export,
    Mix,
}

impl Output {
    fn limit(self, frames: u32) -> u32 {
        match self {
            Self::Samples(end) => end.min(frames),
            _ => frames,
        }
    }
}

pub(super) fn preview_size(aspect: &str) -> Result<(u32, u32)> {
    let (w, h) = ffmpeg::dimensions(aspect)?;
    Ok((w / 3, h / 3))
}

pub(super) async fn encode(
    cfg: &Config,
    t: &Timeline,
    catalog: &Catalog,
    work: &Path,
    output: Output,
    done: &AtomicUsize,
) -> Result<()> {
    let preview = matches!(output, Output::Preview | Output::Samples(_));
    let silent = matches!(output, Output::Samples(_));
    let mix_only = output == Output::Mix;
    let (w, h) = if preview {
        preview_size(&t.aspect)?
    } else {
        ffmpeg::dimensions(&t.aspect)?
    };
    let total = output.limit(t.total());
    ensure!(total > 0, "请先添加一个主轨片段");
    let use_sound = !silent
        && t.clips
            .iter()
            .any(|c| c.volume > 0 && catalog[&c.audio().0].asset.has_audio);
    let mut track = if use_sound {
        Some(fs::File::create(work.join("main.pcm")).await?)
    } else {
        None
    };
    let mut playlist = String::new();
    let mut end = 0;
    for (i, c) in t.clips.iter().enumerate() {
        if end >= total {
            break;
        }
        let name = format!("v{i}.mp4");
        let local = if silent {
            Output::Samples(total - end)
        } else {
            output
        };
        let frames = local.limit(c.frames);
        end += frames;
        if !mix_only {
            shot(cfg, c, &catalog[&c.media], (w, h), work, i, local)
                .await
                .with_context(|| format!("第 {} 段画面", i + 1))?;
            playlist.push_str(&format!("file '{name}'\nduration {}\n", sec(frames)));
        }
        if let Some(file) = &mut track {
            audio(cfg, c, catalog, work, file, end)
                .await
                .with_context(|| format!("第 {} 段声音", i + 1))?;
        }
        done.store(i + 1, Ordering::Relaxed);
    }
    drop(track);
    let mut cmd = command(cfg);
    cmd.current_dir(work);
    if !mix_only {
        fs::write(work.join("cut.ffconcat"), playlist).await?;
        cmd.args(["-f", "concat", "-safe", "1", "-i", "cut.ffconcat"]);
    }
    let mut inputs = usize::from(!mix_only);
    let mut audio = Vec::new();
    let mut graph = Vec::new();
    let mut video = "0:v".to_string();
    let active = || t.layers.iter().filter(|l| !l.hidden && l.start < total);
    let mut voices = Vec::new();
    let mut beds = Vec::new();
    if use_sound {
        cmd.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "main.pcm"]);
        voices.push(format!("[{inputs}:a]"));
        inputs += 1;
    }
    for l in active() {
        if silent && matches!(l.content, Content::Sound { .. }) {
            continue;
        }
        if mix_only && !matches!(l.content, Content::Sound { .. }) {
            continue;
        }
        let Some(media) = l.content.media() else {
            continue;
        };
        let mut src = catalog[&media].clone();
        src.path = fs::canonicalize(&src.path).await?;
        let n = l.frames.min(total - l.start);
        let i = inputs;
        inputs += 1;
        match &l.content {
            Content::Overlay {
                in_frame,
                x,
                y,
                width,
                opacity,
                cover,
                ..
            } => {
                input(&mut cmd, &src, *in_frame);
                let width = (w * width / 200).max(1) * 2;
                let framing = if *cover {
                    format!(
                        "crop='max(2,trunc(min(iw,ih*{w}/{h})/2)*2)':'max(2,trunc(min(ih,iw*{h}/{w})/2)*2)':(iw-ow)*{x}/100:(ih-oh)*{y}/100,scale={w}:{h}"
                    )
                } else {
                    format!(
                        "scale={width}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2"
                    )
                };
                let anim = l.animation.unwrap_or_default();
                let (fade, dx, dy) = anim.overlay(l.start, l.frames);
                let alpha = if *opacity == 100 && fade.is_empty() {
                    String::new()
                } else {
                    format!(
                        ",format=yuva420p,colorchannelmixer=aa={:.2}",
                        *opacity as f64 / 100.
                    )
                };
                graph.push(format!("[{i}:v]fps=30,{framing},setsar=1{alpha},tpad=stop_mode=clone:stop={n},trim=end_frame={n},setpts=PTS-STARTPTS+{}{fade},setpts=PTS-STARTPTS+{}[pic{i}]",anim.offset,l.start));
                graph.push(format!("[{video}][pic{i}]overlay=x='(W-w)*{x}/100{dx}':y='(H-h)*{y}/100{dy}':eof_action=pass:enable='between(n,{},{})'[v{i}]",l.start,l.start+n-1));
                video = format!("v{i}");
            }
            Content::Sound {
                in_frame,
                volume,
                fade,
                fade_out,
                duck,
                voice,
                repeat,
                ..
            } => {
                if *repeat {
                    cmd.args(["-stream_loop", "-1"]);
                }
                let first = if *repeat { *in_frame * SAMPLES } else { 0 };
                input(&mut cmd, &src, if *repeat { 0 } else { *in_frame });
                let tail = fade_out.unwrap_or(*fade).min(n / 2);
                let filter = format!(
                    "[{i}:a]aresample=48000,atrim=start_sample={first}:end_sample={},asetpts=PTS-STARTPTS,volume={:.3}{},adelay={}S:all=1",
                    first + n * SAMPLES,
                    *volume as f64 / 100.,
                    fades(n, (*fade).min(n / 2), tail),
                    l.start * SAMPLES
                );
                graph.push(format!("{filter}[a{i}]"));
                let bus = if *voice {
                    &mut voices
                } else if *duck {
                    &mut beds
                } else {
                    &mut audio
                };
                bus.push(format!("[a{i}]"));
            }
            Content::Text { .. } => unreachable!(),
        }
    }
    // The compressor can terminate when *either* input signals EOF, even
    // with samples from the other input still queued (e.g. PCM vs AAC).
    // Keep both inputs alive until the downstream trim has the last sample.
    // Limit the audible voice branch separately so a short voice-over
    // releases the music and a long one cannot extend the edit.
    if !voices.is_empty() && !beds.is_empty() {
        let outputs = (0..beds.len())
            .map(|i| format!("[sc{i}]"))
            .collect::<String>();
        let mix = if voices.len() > 1 {
            format!("amix=inputs={}:duration=longest:normalize=0,", voices.len())
        } else {
            String::new()
        };
        graph.push(format!(
            "{}{mix}apad,asplit={}[voice]{outputs};[voice]atrim=end_sample={}[main]",
            voices.join(""),
            beds.len() + 1,
            total * SAMPLES
        ));
        audio.push("[main]".to_owned());
        for (i, bed) in beds.iter().enumerate() {
            graph.push(format!(
                "{bed}apad[bed{i}];[bed{i}][sc{i}]sidechaincompress=threshold=0.025:ratio=6:attack=12:release=320,atrim=end_sample={}[duck{i}]",
                total * SAMPLES
            ));
            audio.push(format!("[duck{i}]"));
        }
    } else {
        audio.extend(voices);
        audio.extend(beds);
    }
    if !mix_only && let Some(ass) = subtitles(t)? {
        fs::write(work.join("captions.ass"), ass).await?;
        graph.push(format!("[{video}]ass=filename=captions.ass[captioned]"));
        video = "captioned".to_owned();
    }
    if !audio.is_empty() {
        graph.push(format!("{}amix=inputs={}:duration=longest:normalize=0,alimiter=limit=0.96:latency=1,apad,atrim=end_sample={}[mix]",audio.join(""),audio.len(),total*SAMPLES));
    }
    if !graph.is_empty() {
        filter_graph(&mut cmd, work, &graph.join(";")).await?;
    }
    if mix_only {
        ensure!(!audio.is_empty(), "没有可导出的声音，请检查主轨和附加音频");
        execute(cmd.args([
            "-map",
            "[mix]",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            "-t",
            &sec(total),
            "mix.m4a",
        ]))
        .await?;
        return Ok(());
    }
    if video == "0:v" {
        cmd.args(["-map", "0:v:0", "-c:v", "copy"]);
    } else {
        cmd.args(["-map", &format!("[{video}]"), "-r", "30"]);
        h264(&mut cmd, preview);
    }
    if !audio.is_empty() {
        cmd.args([
            "-map", "[mix]", "-c:a", "aac", "-ar", "48000", "-ac", "2", "-b:a", "192k",
        ]);
    }
    execute(cmd.args([
        "-map_metadata",
        "-1",
        "-movflags",
        "+faststart",
        "-t",
        &sec(total),
        "result.mp4",
    ]))
    .await?;
    let info = analysis::probe_media(&cfg.ffprobe_command, &work.join("result.mp4"), true).await?;
    ensure!(
        (info.width, info.height) == (w, h)
            && frame(info.duration_seconds) == total
            && info.has_audio != audio.is_empty(),
        "成片校验失败，请检查素材、时长及音轨"
    );
    Ok(())
}
