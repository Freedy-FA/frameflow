//! Built-in media is installed on demand. No paths or scripts from a Skill
//! (including imported Markdown) are used to select the bytes.
use super::{Answer, AppState, Selection, ai, presets};
use crate::materials::{Material, Pending};
use anyhow::{Context, Result, ensure};
use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Pack {
    Coast,
    Stickman,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pack: Pack,
}

#[derive(Serialize)]
pub(super) struct Installed {
    skill: Selection,
    items: Vec<Material>,
    plan: ai::Plan,
}

const COAST: [&[u8]; 7] = [
    include_bytes!("../../../web/coast/1.jpg"),
    include_bytes!("../../../web/coast/2.jpg"),
    include_bytes!("../../../web/coast/3.jpg"),
    include_bytes!("../../../web/coast/4.jpg"),
    include_bytes!("../../../web/coast/5.jpg"),
    include_bytes!("../../../web/coast/6.jpg"),
    include_bytes!("../../../web/coast/7.jpg"),
];

// Short search terms are also part of the file names so that they work with
// the regular local keyword matcher. Captions remain editable in the plan.
struct Shot {
    bytes: &'static [u8],
    // A readable pose, often later than the action marker in the preset.
    poster_frame: u32,
    keyword: &'static str,
    visual: &'static str,
    line: &'static str,
}

const STICKMAN: [Shot; 6] = [
    Shot {
        bytes: include_bytes!("../../../web/stickman/1.mp4"),
        poster_frame: 49,
        keyword: "白纸前的犹豫",
        visual: "红围巾火柴人托着下巴，笔尖悬在白纸上，头顶冒出问号。",
        line: "一张白纸，画点什么好？",
    },
    Shot {
        bytes: include_bytes!("../../../web/stickman/2.mp4"),
        poster_frame: 39,
        keyword: "扔纸团",
        visual: "火柴人攥紧纸团，扬手扔出去。纸团落在桌上，弹了两下。",
        line: "想了半天，又揉掉一张。",
    },
    Shot {
        bytes: include_bytes!("../../../web/stickman/3.mp4"),
        poster_frame: 39,
        keyword: "灵感灯泡",
        visual: "镜头推近，火柴人抬起食指，头顶亮起一盏灯泡。",
        line: "有了！",
    },
    Shot {
        bytes: include_bytes!("../../../web/stickman/4.mp4"),
        poster_frame: 52,
        keyword: "落笔画点",
        visual: "俯看画纸。铅笔轻轻一点，纸上留下一个金黄色的圆点。",
        line: "先画一个点。",
    },
    Shot {
        bytes: include_bytes!("../../../web/stickman/5.mp4"),
        poster_frame: 99,
        keyword: "画花",
        visual: "笔尖绕着圆点画出花瓣，沿着花茎往下添两片绿叶。",
        line: "添上花瓣，再画两片叶子。",
    },
    Shot {
        bytes: include_bytes!("../../../web/stickman/6.mp4"),
        poster_frame: 58,
        keyword: "举画庆祝",
        visual: "火柴人举起画好的花，开心地跳起来，落地后让画留在镜头里。",
        line: "原来，我只差那一个点。",
    },
];

async fn prepare(s: &AppState, pack: Pack) -> Result<Installed> {
    static INSTALL: Mutex<()> = Mutex::const_new(());
    let skill = presets()?
        .into_iter()
        .find(|v| v.material_pack == Some(pack))
        .context("找不到配套的内置 Skill")?;
    skill.validate()?;
    // These IDs are referenced by saved projects. Give replacement media new
    // IDs, and keep using the original coast IDs for the legacy example route.
    let (first, title, count) = match pack {
        Pack::Coast => (
            0x323759f5_34ae_5a18_872e_5d6fda8d70b1,
            "海岬的一天",
            COAST.len(),
        ),
        Pack::Stickman => (
            0x646afade_3e7a_4eae_8860_4b8063f663a1,
            "从一个点开始",
            STICKMAN.len(),
        ),
    };
    ensure!(skill.timing.len() == count, "内置素材与分镜数量不一致");
    let mut items = Vec::new();
    let mut scenes = Vec::new();
    // A cancelled/failed install may leave validated items in the library.
    // A retry checks their bytes and reuses them, even across restarts.
    let _guard = INSTALL.lock().await;
    for (i, seconds) in skill.timing.into_iter().enumerate() {
        let n = i + 1;
        let id = Uuid::from_u128(first + i as u128);
        let (bytes, poster, name, visual, keyword, line) = match pack {
            Pack::Coast => {
                let name = format!("{title} · {n:02}.jpg");
                (COAST[i], None, name.clone(), name, "", "")
            }
            Pack::Stickman => {
                let shot = &STICKMAN[i];
                let name = format!("火柴人 · {n:02} {}.mp4", shot.keyword);
                (
                    shot.bytes,
                    Some(f64::from(shot.poster_frame) / 30.),
                    name,
                    shot.visual.to_owned(),
                    shot.keyword,
                    shot.line,
                )
            }
        };
        let item = Pending::bundled(&s.config, id, name, bytes, poster)
            .await
            .with_context(|| format!("第 {n} 份内置素材入库失败"))?;
        ensure!(item.fits(0., seconds), "第 {n} 份内置素材时长不足");
        items.push(item);
        scenes.push(ai::Scene {
            seconds,
            visual,
            keyword: keyword.into(),
            line: line.into(),
            material_id: Some(id),
            start: 0.,
        });
    }
    let plan = ai::Plan {
        title: title.into(),
        description: String::new(),
        tags: Vec::new(),
        scenes,
    };
    plan.validate()?;
    Ok(Installed {
        skill: skill.key,
        items,
        plan,
    })
}

pub(super) async fn install(
    State(s): State<AppState>,
    Json(r): Json<Request>,
) -> Answer<Installed> {
    Ok(Json(prepare(&s, r.pack).await?))
}

pub(super) async fn coast_example(State(s): State<AppState>) -> Answer<Vec<Material>> {
    Ok(Json(prepare(&s, Pack::Coast).await?.items))
}
