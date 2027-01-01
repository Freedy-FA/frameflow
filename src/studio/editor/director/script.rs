use super::{Board, Request, Shot, styles, vocabulary};
use crate::{
    AppState,
    studio::{Ai, config},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

// Keywords only choose editable poses. They never become commands, file names or URLs.
fn choose<'a>(line: &str, rules: &[(&'a str, &str)], default: &'a str) -> &'a str {
    rules
        .iter()
        .find(|(_, words)| words.split('|').any(|w| line.contains(w)))
        .map_or(default, |r| r.0)
}

fn scene(line: &str, default: &'static str) -> &'static str {
    choose(
        line,
        &[
            ("rain", "雨|storm|rain"),
            ("sea", "海|浪|beach|sea |ocean"),
            ("shop", "店|商|买|卖|shop|store|market"),
            (
                "forest",
                "树|森林|花朵|花盆|森林里|forest|woods|tree|garden",
            ),
            ("night", "夜|星|月|黑|night|moon|star"),
            ("desert", "沙漠|荒野|desert"),
            ("room", "家|室|床|桌|窗|房|办公室|room|bed|desk|home|office"),
            ("temple", "庙|神殿|神话|temple|zeus"),
            ("city", "城市|街|楼|路|地铁|马路|city|street|road|bus"),
        ],
        default,
    )
}
fn object(line: &str, default: &'static str) -> &'static str {
    choose(
        line,
        &[
            ("umbrella", "伞|umbrella"),
            ("paper", "飞机|纸|plane|paper"),
            ("phone", "电话|手机|短视频|消息|phone|scroll|message"),
            ("battery", "电池|电量|充电|能量|battery|energy"),
            (
                "clock",
                "时间|钟|分秒|计时|分钟|秒|早起|迟到|拖延|clock|watch|alarm|timer|minute|time",
            ),
            ("letter", "信封|邮件|mail|letter"),
            ("key", "钥匙|key"),
            ("door", "门|door"),
            (
                "chart",
                "曲线|数据|图表|利润|涨|减半|chart|profit|graph|data",
            ),
            (
                "coin",
                "钱|币|存款|工资|价格|元|买|卖|支付|消费|预算|理财|储蓄|coin|money|price|pay|cash|save|spend",
            ),
            ("rocket", "火箭|发射|宇宙|rocket|launch|space"),
            (
                "book",
                "书|笔记|学习|作业|阅读|考试|页|book|study|read|learn",
            ),
            ("apple", "苹果|果子|apple|fruit"),
            ("water", "浇|水|滴|water|drop"),
            (
                "plant",
                "花|树|种|盆|苗|发芽|长大|根|plant|seed|grow|flower|sprout",
            ),
            ("rain", "雨|云|风暴|rain|cloud|storm"),
            ("ball", "球|ball"),
            ("box", "箱|盒|礼物|box|gift|package"),
            ("bag", "背包|行李|bag|pack"),
            ("heart", "心|爱|喜欢|love|heart"),
            ("cup", "杯|咖啡|茶|牛奶|cup|coffee|tea "),
            ("fire", "篝火|燃烧|火焰|fire|camp"),
            ("flag", "旗|终点|目标|flag|goal|finish"),
            ("mountain", "登山|山顶|山峰|mountain"),
            ("moon", "月亮|月球|入睡|睡觉|moon|sleep|bedtime"),
            ("sun", "阳光|太阳|天亮|日出|早晨|sun|morning|dawn"),
            ("star", "星|愿望|star|wish"),
            (
                "screen",
                "电脑|键盘|屏幕|代码|程序|上班|工作|computer|laptop|code|work",
            ),
            ("gear", "齿轮|机器|机械|gear|machine"),
            ("idea", "灯|想法|灵感|主意|发现|明白|idea|light|realiz"),
        ],
        default,
    )
}

fn pose(line: &str, default: &'static str) -> &'static str {
    choose(
        line,
        &[
            ("catch", "接住|抓住|接球|catch|caught|grab"),
            ("throw", "扔|抛|投出|丢|掷|throw|toss|threw"),
            ("fly", "放飞|飞起|升空|发射|飞走|launch|flew|fly|soar"),
            ("jump", "跳|跃|蹦|jump|hop|leap"),
            ("fall", "摔|跌|倒下|滑倒|绊|fall|fell|trip|slip"),
            ("run", "跑|追赶|冲向|冲刺|ran |run|dash|sprint"),
            ("walk", "走|迈|来到|步|walk|step|arrive"),
            ("hide", "躲|藏|害怕|逃|hide|duck|scared"),
            ("open", "打开|翻开|开门|撑开|拆开|open|unfold"),
            ("pull", "拉|拽|pull|drag"),
            ("push", "推|抵住|挪动|push|shove"),
            ("lift", "举|拿起|抬|捧|搬|举起|lift|pick|hold|rais"),
            (
                "grow",
                "生长|发芽|花开|长出|开花|长大|种下|浇水|grow|bloom|plant|sprout",
            ),
            ("tap", "按|点开|关掉|敲|点击|戳|tap|press|click|switch"),
            ("draw", "绘|画|写|记下|draw|sketch|write|scribble"),
            ("pay", "买|卖|存|花钱|投币|收钱|付|pay|save|buy|sold|spend"),
            ("sleep", "睡|打盹|休息|困了|sleep|asleep|nap|rest"),
            ("read", "读|学习|看书|read|study"),
            ("think", "想|困惑|犹豫|思考|为什么|？|?|wonder|think|why"),
            ("shake", "摇头|拒绝|不行|shake|refuse"),
            ("wave", "挥手|再见|你好|招手|wave|hello|bye"),
            ("point", "指|瞧|发现|看到|看见|point|look|notice"),
            (
                "cheer",
                "成功|终于|完成|欢呼|高兴|庆祝|赢|笑|win|cheer|finally|won|smile",
            ),
        ],
        default,
    )
}
fn sound(action: &str, prop: &str) -> &'static str {
    match action {
        "run" | "walk" => "step",
        "throw" | "fly" | "wave" => "swish",
        "draw" => "pen",
        "fall" | "push" | "jump" => "hit",
        "tap" | "open" => "click",
        "read" => "paper",
        "sleep" => "none",
        "pay" => "coin",
        "cheer" => "bell",
        _ => match prop {
            "coin" => "coin",
            "rain" => "rain",
            "water" => "drop",
            "fire" => "fire",
            "none" => "none",
            _ => "pop",
        },
    }
}
fn split(text: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for raw in text.lines() {
        let mut buf = String::new();
        let v: Vec<_> = raw.trim().chars().collect();
        for (i, &ch) in v.iter().enumerate() {
            buf.push(ch);
            let n = buf.chars().count();
            if "。！？!?；;".contains(ch)
                || (ch == '.' && v.get(i + 1).is_none_or(|c| c.is_whitespace()))
                || (n >= 14 && "，、,:：".contains(ch))
                || (n >= 46 && ch.is_whitespace())
                || n >= 80
            {
                if !buf.trim().is_empty() {
                    rows.push(buf.trim().to_owned())
                }
                buf.clear();
            }
        }
        if !buf.trim().is_empty() {
            rows.push(buf.trim().to_owned())
        }
    }
    rows
}
fn topic(text: &str, english: bool) -> Vec<String> {
    let subject = text.trim_end_matches(['?', '？', '。']).trim();
    let key = object(&subject.to_lowercase(), "idea");
    let lines = match (english, key) {
        (false, "clock" | "screen" | "book") => [
            "为什么一想到「@」就想躲？",
            "他把整天的任务挤进一个箱子。",
            "再用力推，箱子也纹丝不动。",
            "这次，他只翻开一页书。",
            "按下计时器，先做两分钟。",
            "铃声响了，他已经翻到下一页。",
        ],
        (false, "coin" | "chart") => [
            "@，从一枚硬币看起。",
            "他把今天赚到的钱放进盒子。",
            "转过身，又买了一杯咖啡。",
            "他拿出纸，画出两条线。",
            "一条是收入，一条是花销。",
            "两条线之间，才是存下的钱。",
        ],
        (false, "phone" | "battery") => [
            "@，有没有这样的时刻？",
            "手机亮了，他点开一条消息。",
            "再看一眼钟，已经过了半小时。",
            "他把手机放进抽屉。",
            "抬手翻开那本没读完的书。",
            "这一次，时间留在了自己手里。",
        ],
        (false, "plant" | "water" | "sun") => [
            "@，答案藏在一颗种子里。",
            "他把种子放进花盆。",
            "浇上一点水。",
            "太阳升起，又落下。",
            "泥土里终于长出了新芽。",
            "他举起花盆，笑了。",
        ],
        (false, "rain" | "umbrella") => [
            "@，先看天上这朵云。",
            "一滴水落了下来。",
            "他跑到街角，雨越下越大。",
            "他拉开背包。",
            "一把伞在头顶撑开。",
            "雨还在下，他却能慢慢走了。",
        ],
        (false, "paper" | "rocket") => [
            "今天试试@。",
            "他举起第一架纸飞机。",
            "刚一扔出去，飞机就掉了。",
            "他把机翼的折痕压得更平。",
            "再沿着风的方向放飞。",
            "这一次，飞机越过了山坡。",
        ],
        (true, _) => [
            "What would change if we tried @?",
            "Our friend draws the first idea on paper.",
            "The first attempt falls flat.",
            "Take a step back. What got in the way?",
            "Try a smaller version and press the button.",
            "Look at what changed this time.",
        ],
        _ => [
            "说到「@」，你先想到了什么？",
            "他把第一个想法画在纸上。",
            "动手一试，却碰到了障碍。",
            "他退后一步，换了个角度。",
            "把最小的一步圈出来，先试一次。",
            "现在再看「@」，有什么不一样？",
        ],
    };
    lines.iter().map(|s| s.replace('@', subject)).collect()
}
fn estimate(line: &str) -> u32 {
    let zh = line
        .chars()
        .filter(|c| !c.is_ascii() && c.is_alphanumeric())
        .count();
    let words = line
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_ascii_alphanumeric()))
        .count();
    (23 + zh as u32 * 6 + words as u32 * 11).clamp(51, 345)
}
fn pace(shots: &mut [Shot], seconds: u32, max: u32) -> Result<()> {
    if seconds == 0 {
        return Ok(());
    }
    let target = seconds.checked_mul(30).context("总时长超限")?;
    let n = shots.len() as u32;
    ensure!(
        (n * 30..=n * max).contains(&target),
        "当前镜数可分配 {}–{} 秒，请调整时长或镜数",
        n,
        n * max / 30
    );
    let mut left = target;
    let mut weight = shots.iter().map(|s| s.frames).sum::<u32>();
    for (i, s) in shots.iter_mut().enumerate() {
        let rest = n - i as u32 - 1;
        let size = (left * s.frames / weight).clamp(
            30.max(left.saturating_sub(rest * max)),
            max.min(left - rest * 30),
        );
        weight -= s.frames;
        s.frames = size;
        left -= size;
    }
    Ok(())
}
#[derive(Deserialize)]
struct Story {
    title: String,
    shots: Vec<Shot>,
}
pub(super) async fn plan(s: &AppState, r: &Request) -> Result<Board> {
    let source = r.source.trim();
    ensure!(
        !source.is_empty() && source.chars().count() <= 16000,
        "请输入 1–16000 字的主题、文章或脚本"
    );
    ensure!(
        matches!(r.language.as_str(), "auto" | "zh" | "en"),
        "语言请选择 auto、zh 或 en"
    );
    ensure!(
        matches!(r.input.as_str(), "script" | "topic" | "article"),
        "请选择主题、文章或脚本"
    );
    ensure!(
        matches!(r.aspect.as_str(), "vertical" | "landscape"),
        "仅支持竖屏或横屏"
    );
    ensure!(
        r.character.chars().count() <= 200 && r.seconds <= 1800,
        "角色描述或时长超限"
    );
    let style = styles()
        .into_iter()
        .find(|v| v[0] == r.style)
        .context("请选择 A1–A10 或 B1–B15")?;
    let english = r.language == "en"
        || (r.language == "auto"
            && !source
                .chars()
                .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)));
    let character = if r.character.trim().is_empty() {
        "圆头、黑色线条四肢、短短的三根头发、一条红围巾的原创小人"
    } else {
        r.character.trim()
    };
    let max = if r.style == "B4" {
        90
    } else if r.style.starts_with('A') {
        360
    } else {
        900
    };
    let Story { title, mut shots } = if r.planner == "model" {
        ensure!(
            r.model_consent,
            "请先允许将脚本和角色说明发送给已配置的文本模型"
        );
        let ai = Ai::new(config(s).await?)?;
        let instruction = "你是动画导演。只输出 {title,shots:[{line,visual,scene,prop,action,camera,effect,frames,beat}]}。每镜一个动作，手和物体必须接触，前后保持人物与道具连续。按给定语言创作，有冲突、转折和可见结果。input=script 必须依次保留所有原文，不增删改写。topic 创作新故事，article 摘要改编。visual 为具体画面说明；scene,prop,action,camera,effect 只能用 vocabulary 对应的英文键。frames 为 30fps 帧数。beat 为动作发生的整数百分比 15–85。不可指定素材、声音文件、链接、配置或程序。1 至 120 镜。";
        let instruction = format!(
            "{instruction} B 模式若关键道具不在词表，可令 prop=custom 并在该镜用 drawing 描绘物件。drawing 为笔画数组，每笔 {{points:[[10,20],[60,70]],color:\"#193134\",width:4,fill:null}}。全画布 100×100，左上为原点，点坐标为整数，每笔 2–256 点，每镜不超过 48 笔。fill 可用十六进制色填充闭合轮廓。A 模式直接在 visual 说明道具，不使用 custom。"
        );
        let result:Story=ai.chat(ai.text_model(),&instruction,Value::String(json!({"source":source,"input":r.input,"style":style,"language":if english{"en"}else{"zh"},"aspect":r.aspect,"seconds":r.seconds,"character":character,"vocabulary":vocabulary(),"max_frames":max}).to_string())).await?;
        ensure!(
            result
                .shots
                .iter()
                .all(|x| x.material_id.is_none() && x.narration.is_none() && x.take.is_none()),
            "模型不得指定本机素材"
        );
        if r.input == "script" {
            let clean = |v: &str| v.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            ensure!(
                clean(
                    &result
                        .shots
                        .iter()
                        .map(|x| x.line.as_str())
                        .collect::<String>()
                ) == clean(source),
                "文本模型改写了原稿，请切换到本机逐句拆分"
            );
        }
        result
    } else {
        ensure!(r.planner == "local", "未知的编导方式");
        let mut lines = if r.input == "topic" {
            ensure!(
                source.chars().count() <= 70,
                "主题请控制在 70 字内，完整文稿请选脚本"
            );
            topic(source, english)
        } else {
            split(source)
        };
        if r.input == "article" && lines.len() > 8 {
            lines = (0..8)
                .map(|i| lines[i * (lines.len() - 1) / 7].clone())
                .collect();
        }
        ensure!(
            (1..=120).contains(&lines.len()),
            "请提供 1–120 个镜头，长文可分章处理"
        );
        let title = source
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(38)
            .collect();
        let mut last = match r.style.as_str() {
            "B4" | "B12" | "B14" => "forest",
            "B6" => "city",
            "B8" | "B13" => "temple",
            "B10" => "room",
            "B11" => "night",
            "B15" => "shop",
            _ => "studio",
        };
        let mut prop = if r.input == "topic" {
            object(&source.to_lowercase(), "idea")
        } else {
            "idea"
        };
        let actions = ["think", "point", "push", "lift", "tap", "cheer"];
        let cameras = ["push", "still", "track", "close", "pull", "still"];
        let words = vocabulary();
        let mut shots = vec![];
        for (i, line) in lines.into_iter().enumerate() {
            let lower = line.to_lowercase();
            last = scene(&lower, last);
            let action = pose(&lower, actions[i % 6]);
            let fallback = match action {
                "open" => "box",
                "grow" => "plant",
                "draw" => "paper",
                "pay" => "coin",
                "sleep" => "moon",
                "throw" | "catch" if prop == "idea" => "ball",
                _ => prop,
            };
            prop = object(&lower, fallback);
            let camera = match action {
                "run" | "walk" => "track",
                "fall" => "impact",
                "think" => "push",
                _ => cameras[i % 6],
            };
            let label = |k: &str, v: &str| words[k][v].as_str().unwrap_or_default();
            shots.push(Shot {
                visual: format!(
                    "{} · {} · {}，让动作结束时的变化清晰可见",
                    label("scene", last),
                    label("action", action),
                    label("prop", prop)
                ),
                frames: estimate(&line).min(max),
                line,
                action: action.into(),
                prop: prop.into(),
                scene: last.into(),
                camera: camera.into(),
                effect: sound(action, prop).into(),
                beat: if action == "throw" { 36 } else { 50 },
                ..Default::default()
            });
        }
        Story { title, shots }
    };
    ensure!(
        (1..=120).contains(&shots.len()) && shots.iter().all(|s| (30..=900).contains(&s.frames)),
        "镜数或帧数无效"
    );
    pace(&mut shots, r.seconds, max)?;
    let quiet = matches!(r.style.as_str(), "B10" | "B12");
    let board = Board {
        title,
        style: r.style.clone(),
        aspect: r.aspect.clone(),
        character: character.into(),
        language: if english { "en" } else { "zh" }.into(),
        actor: choose(
            &r.character.to_lowercase(),
            &[
                ("glasses", "眼镜|glasses"),
                ("cap", "帽|cap|hat"),
                ("crown", "王冠|皇冠|crown"),
                ("leaf", "月桂|laurel"),
                ("scarf", "围巾|scarf"),
            ],
            match r.style.as_str() {
                "B5" => "glasses",
                "B8" => "leaf",
                "B13" => "crown",
                "B1" | "B9" => "plain",
                _ => "scarf",
            },
        )
        .into(),
        voice: if quiet { "off" } else { "local" }.into(),
        effects: true,
        captions: r.style != "B12",
        music: None,
        shots,
    };
    board.check()?;
    Ok(board)
}

pub(super) fn prompt(b: &Board, i: usize) -> String {
    let x = &b.shots[i];
    let style = styles().into_iter().find(|v| v[0] == b.style).unwrap();
    let v = vocabulary();
    let label = |key: &str, n: &str| v[key][n].as_str().unwrap_or("");
    let ratio = if b.aspect == "vertical" {
        "9:16"
    } else {
        "16:9"
    };
    let prev = if i == 0 {
        "建立场景与角色".to_string()
    } else {
        format!("承接上一镜的结果：{}", b.shots[i - 1].visual)
    };
    format!(
        "{} · {} | {ratio} | {:.2} s | 30 fps\n造型固定：{}。{}。\n场景：{}。{}。{}\n动作：{}，主要道具：{}。镜头{}。先蓄力，在 {:.2} 秒完成接触或转折，物体随后响应，片尾停稳。\n台词只作表演参考：{}。不要绘制台词。底部留出字幕区，不含品牌、字幕、水印、音乐或内置配音。",
        style[0],
        style[1],
        x.frames as f64 / 30.,
        b.character,
        style[2],
        label("scene", &x.scene),
        prev,
        x.visual,
        label("action", &x.action),
        label("prop", &x.prop),
        label("camera", &x.camera),
        x.frames as f64 * x.beat as f64 / 3000.,
        x.line
    )
}
