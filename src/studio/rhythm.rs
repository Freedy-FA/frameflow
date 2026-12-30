//! Timing suggestions use only shot boundaries. No model or reference media is
//! needed when auditioning an existing storyboard with a different Skill.
use super::{Answer, AppState, Error, ai, finish, skills};
use crate::{materials, montage};
use anyhow::{Context, Result, ensure};
use axum::{Json, Router, extract::State, http::header, response::IntoResponse, routing::post};
use serde::Deserialize;
use std::path::PathBuf;
use tokio::{fs, sync::Semaphore};
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/skills/rhythm", post(suggest))
        .route("/skills/preview", post(preview))
        .route("/skills/example", post(example))
}

// These original stills are installed only by the example button. Reopening
// the demo reuses the same seven media IDs, including after a partial import.
async fn example(State(s): State<AppState>) -> Answer<Vec<materials::Material>> {
    static INSTALL: Semaphore = Semaphore::const_new(1);
    const IMAGES: [&[u8]; 7] = [
        include_bytes!("../../web/coast/1.jpg"),
        include_bytes!("../../web/coast/2.jpg"),
        include_bytes!("../../web/coast/3.jpg"),
        include_bytes!("../../web/coast/4.jpg"),
        include_bytes!("../../web/coast/5.jpg"),
        include_bytes!("../../web/coast/6.jpg"),
        include_bytes!("../../web/coast/7.jpg"),
    ];
    let _guard = INSTALL.acquire().await.context("示例素材不可用")?;
    let mut result = Vec::new();
    for (i, bytes) in IMAGES.iter().enumerate() {
        let id = Uuid::from_u128(0x323759f5_34ae_5a18_872e_5d6fda8d70b1 + i as u128);
        result.push(
            materials::Pending::bundled_image(
                &s.config,
                id,
                format!("海岬的一天 · {:02}.jpg", i + 1),
                bytes,
            )
            .await?,
        );
    }
    Ok(Json(result))
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    (values[middle] + values[(values.len() - 1) / 2]) / 2.
}

// Align the same fraction of the shot sequence in every source, interpolating
// inside a shot if the counts differ. Each reference gets one vote, regardless
// of runtime. Medians keep one unusually long reference from dominating.
pub(super) fn combine(sources: &[Vec<f64>], target: Option<usize>) -> Result<Vec<f64>> {
    ensure!(!sources.is_empty(), "请选择已拆镜的参考片");
    let mut curves = Vec::new();
    let mut totals = Vec::new();
    for times in sources {
        ensure!(
            !times.is_empty() && times.iter().all(|t| t.is_finite() && *t > 0.),
            "缺少有效的逐镜时长"
        );
        let mut curve = vec![0.];
        let mut end = 0.;
        for t in times {
            end += t;
            curve.push(end);
        }
        ensure!(end.is_finite(), "时长总和无效");
        totals.push(end);
        for v in &mut curve {
            *v /= end;
        }
        curves.push(curve);
    }
    let duration = (median(totals) * 1000.).round().clamp(250., 180_000.) as i64;
    let count = match target {
        Some(n) => {
            ensure!((1..=30).contains(&n), "分镜数需在 1–30 之间");
            n
        }
        None => {
            let typical = median(sources.iter().map(|v| v.len() as f64).collect()).round() as usize;
            typical.clamp(((duration + 29999) / 30000) as usize, 30)
        }
    };
    // Round absolute boundaries in milliseconds. Reserve a feasible duration
    // for the remaining shots before each cut, including very short drafts.
    let total = duration.clamp(count as i64 * 250, count as i64 * 30000);
    let mut result = Vec::with_capacity(count);
    let mut prev = 0;
    for i in 1..=count {
        let positions = curves
            .iter()
            .map(|curve| {
                let pos = i * (curve.len() - 1);
                let k = pos / count;
                let rest = pos % count;
                if rest == 0 {
                    curve[k]
                } else {
                    curve[k] + (curve[k + 1] - curve[k]) * rest as f64 / count as f64
                }
            })
            .collect();
        let wanted = (median(positions) * total as f64).round() as i64;
        let left = (count - i) as i64;
        let end = wanted.clamp(
            (prev + 250).max(total - left * 30000),
            (prev + 30000).min(total - left * 250),
        );
        result.push((end - prev) as f64 / 1000.);
        prev = end;
    }
    Ok(result)
}

pub(super) fn fit(times: &[f64], count: usize) -> Result<Vec<f64>> {
    ensure!(
        skills::valid_timing(times),
        "所选 Skill 没有可用的时长表，请只应用调色"
    );
    if times.len() == count {
        return Ok(times.to_vec());
    }
    combine(&[times.to_vec()], Some(count))
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Request {
    Study {
        references: Vec<String>,
    },
    Adapt {
        skill: skills::Selection,
        shots: usize,
    },
}

async fn suggest(State(s): State<AppState>, Json(req): Json<Request>) -> Answer<Vec<f64>> {
    let timing = match req {
        Request::Study { references } => {
            let tasks = ai::references(&s, &references).await?;
            let sources: Vec<_> = tasks
                .iter()
                .map(|t| {
                    t.analysis
                        .as_ref()
                        .unwrap()
                        .shots
                        .iter()
                        .map(|shot| shot.duration_seconds)
                        .collect()
                })
                .collect();
            combine(&sources, None)?
        }
        Request::Adapt { skill, shots } => {
            let (_, times, _) = skills::source(&s, &[], Some(&skill)).await?;
            fit(&times, shots)?
        }
    };
    Ok(Json(timing))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    plan: ai::Plan,
    aspect: String,
    look: skills::Look,
}

static ENCODERS: Semaphore = Semaphore::const_new(2);

// Drop also runs on a cancelled HTTP request. FFmpeg is kill_on_drop, but on
// Windows it can take a moment for all handles to be released.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        tokio::spawn(async move {
            for ms in [0, 100, 400, 1000] {
                if ms > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                }
                match fs::remove_dir_all(&path).await {
                    Ok(()) => return,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                    Err(_) => {}
                }
            }
            tracing::warn!(?path, "could not clean Skill preview");
        });
    }
}

async fn preview(
    State(s): State<AppState>,
    Json(r): Json<Preview>,
) -> Result<impl IntoResponse, Error> {
    let _permit = ENCODERS.acquire().await.context("预览编码器已关闭")?;
    let library = materials::list(&s.config.data_dir).await?;
    let cut = finish::storyboard(&r.plan, &r.aspect, &library)?;
    let work = s
        .config
        .data_dir
        .join("renders")
        .join(format!("audition-{}", Uuid::new_v4()));
    fs::create_dir(&work).await.context("无法创建试剪目录")?;
    let work = Scratch(work);
    let mp4 = work.0.join("result.mp4");
    montage::encode(
        &s.config,
        &cut,
        &library,
        &work.0.join("shots"),
        &mp4,
        montage::Quality::Preview {
            grade: r.look.filter(),
        },
    )
    .await?;
    let data = async {
        ensure!(
            fs::metadata(&mp4).await?.len() <= 96 * 1024 * 1024,
            "预览文件较大，请缩短分镜再试"
        );
        Ok::<_, anyhow::Error>(fs::read(&mp4).await?)
    }
    .await?;
    Ok(([(header::CONTENT_TYPE, "video/mp4")], data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_votes_for_different_shot_counts() {
        assert_eq!(
            combine(&[vec![1., 3.], vec![1., 2., 1., 2.]], None).unwrap(),
            [1.111, 1.667, 2.222]
        );
        let mut three = [vec![1., 2., 3.], vec![2., 4., 6.], vec![90., 5., 5.]];
        let result = combine(&three, None).unwrap();
        assert_eq!(result, [2., 4., 6.]);
        three.reverse();
        assert_eq!(result, combine(&three, None).unwrap());
    }

    #[test]
    fn fit_is_bounded_deterministic_and_without_drift() {
        assert_eq!(fit(&[1., 2., 3.], 2).unwrap(), [2., 4.]);
        assert_eq!(fit(&[1., 1.5], 2).unwrap(), [1., 1.5]);
        assert_eq!(fit(&[30., 30.], 1).unwrap(), [30.]);
        assert_eq!(fit(&[0.25], 3).unwrap(), [0.25; 3]);
        for data in [
            vec![0.1; 65],
            vec![37.; 10],
            vec![0.2, 200., 0.1],
            vec![300.],
            vec![1.333, 2.88, 5.111],
        ] {
            for n in 1..=30 {
                let values = combine(std::slice::from_ref(&data), Some(n)).unwrap();
                assert!(skills::valid_timing(&values));
                let expected = data
                    .iter()
                    .sum::<f64>()
                    .min(180.)
                    .clamp(n as f64 * 0.25, n as f64 * 30.);
                assert!((values.iter().sum::<f64>() - expected).abs() < 0.00001);
            }
        }
        assert_eq!(
            combine(&[vec![82.]], None).unwrap(),
            [27.333, 27.334, 27.333]
        );
        assert!(fit(&[], 3).is_err());
        assert!(fit(&[1.], 0).is_err());
        assert!(fit(&[1.], 31).is_err());
        assert!(combine(&[vec![0.]], None).is_err());
    }
}
