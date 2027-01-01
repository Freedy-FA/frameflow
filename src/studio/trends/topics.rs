//! Deterministic classification. Only publisher categories and visible metadata
//! are used. Search terms stay local, even when an upstream list is refreshed.
use super::Item;

const RULES: &[(&str, &str)] = &[
    (
        "科技",
        "科技 人工智能 大模型 生成式 智能体 模型发布 国产模型 机器人 算力 量子 芯片 半导体 显卡 显存 处理器 计算机 数码 显示器 手机 平板电脑 笔记本电脑 轻薄本 操作系统 数据中心 光刻机 内存条 存储芯片 云计算 云服务 卫星 发射火箭 航天 具身智能 开源 编程 程序员 开发者 软件开发 软件应用 无人机 自动驾驶 智能驾驶 网络安全 智能眼镜 英伟达 摩尔线程 华为 小米手机 苹果公司 安卓 鸿蒙 腾讯云 阿里云 字节跳动 谷歌 微软 豆包 千问 通义 anthropic deepseek openai chatgpt gpt claude gemini spacex iphone android harmonyos nvidia github ai cpu gpu llm vr 5g 6g",
    ),
    (
        "财经",
        "财经 金融 财政 经济 工资发放 社保缴费 消费补贴 商业观察 商业分析 央行 美联储 证券 交易所 股市 股价 股票 个股 股东 a股 港股 科创板 创业板 北交所 沪指 上证 深成指 交易日 美股 中概股 标普 纳指 纳斯达克 道指 债券 美债 国债 收益率 逆回购 期货 大宗商品 基金 理财 财报 利润 净利 营收 销售收入 市值 上市公司 融资 并购 收购 人民币 汇率 外汇 通胀 关税 货币 降准 降息 加息 银行 存款 利率 房贷 房价 房地产 投资 理财 消费税 增值税 税率 黄金 金价 油价 原油 比特币 加密货币 国补 etf ipo gdp cpi lpr",
    ),
    (
        "汽车",
        "汽车 车企 电动汽车 新能源车 新车 车主 车展 乘用车 电车 车评 轿车 购车 试驾 车市 智驾 车机 充电桩 特斯拉 比亚迪 蔚来 小鹏 理想汽车 极氪 问界 小米su 小米yu 奔驰 宝马 奥迪 suv mpv",
    ),
    (
        "科普",
        "科普 科学 天文 物理 化学 数学 生物 医学 研究发现 科学家 实验室 地理 历史学 考古 文物 太空 星系 宇宙 恐龙 海洋 行星 地球 气象 生态 冷知识 为什么",
    ),
    (
        "游戏",
        "游戏 手游 电竞 电子竞技 王者荣耀 英雄联盟 原神 明日方舟 黑神话 无畏契约 我的世界 星穹铁道 绝区零 永劫无间 三角洲行动 主机游戏 kpl lpl steam switch",
    ),
    (
        "体育",
        "体育 足球 篮球 冠军 亚军 夺冠 世界杯 乒乓 羽毛球 网球 马拉松 游泳 奥运 联赛 国足 国乒 英超 西甲 勇士 湖人 火箭队 大满贯 nba cba f1",
    ),
    (
        "影视娱乐",
        "影视 电影 电视剧 综艺 票房 演唱会 演员 娱乐 歌手 春晚 跨年晚会 发布新歌 音乐节 院线 动漫 动画片 预告片 官宣 开播 定档 剧组 影评",
    ),
    (
        "生活",
        "生活 美食 家常菜 美妆 妆容 护肤 烘焙 健身 减脂 穿搭 家居 收纳 家电 装修 日常vlog 摄影 探店 好物 萌宠 猫咪 宠物 旅行 旅游 出游 文旅 景区 自驾游 度假 酒店 航班 高铁 机票",
    ),
    (
        "教育",
        "教育 考试 高考 中考 考研 考公 大学生 高校 招生 留学 教师 课堂 教学 课程 校园 读书 教材 公开课",
    ),
    (
        "健康",
        "健康 医院 医疗 医生 疾病 营养 睡眠 治疗 养生 运动康复 疫苗 流感 癌症 过敏 口腔 血压 血糖",
    ),
];

pub(super) fn names() -> Vec<&'static str> {
    RULES.iter().map(|r| r.0).collect()
}

fn matches(text: &str, word: &str) -> bool {
    if !word.is_ascii() {
        return text.contains(word);
    }
    // Avoid treating e.g. "trailer" as an AI story. Allow AI手机 and GPT5.
    text.match_indices(word).any(|(i, _)| {
        let end = i + word.len();
        !i.checked_sub(1)
            .and_then(|n| text.as_bytes().get(n))
            .is_some_and(u8::is_ascii_alphabetic)
            && !text
                .as_bytes()
                .get(end)
                .is_some_and(u8::is_ascii_alphabetic)
    })
}

pub(super) fn classify(feed: &str, item: &Item) -> Vec<String> {
    let text = format!("{} {}", item.title, item.category)
        .to_lowercase()
        .replace("黄金裔", "")
        .replace("黄金档", "")
        .replace("黄金周", "")
        .replace("手机竖屏", "")
        .replace("ai创造公开赛", "")
        .replace("ai全民制作人", "");
    // The tool used to make a film is not necessarily the subject of the film.
    let creative = [
        "AI影视",
        "AI音乐",
        "同人动画",
        "游戏",
        "鬼畜",
        "沙盒类",
        "动漫评论",
        "综艺",
    ]
    .iter()
    .any(|part| item.category.contains(part));
    let primary = match feed {
        "ithome" => "科技",
        "wallstreet" | "yicai" => "财经",
        _ => "",
    };
    RULES
        .iter()
        .filter(|(name, words)| {
            if *name == "科技" && creative {
                return [
                    "芯片",
                    "人工智能",
                    "显卡",
                    "大模型",
                    "算力",
                    "硬件",
                    "技术解析",
                ]
                .iter()
                .any(|w| text.contains(w));
            }
            if *name == "科技" && item.category == "电脑" {
                return true;
            }
            *name == primary || words.split_whitespace().any(|w| matches(&text, w))
        })
        .map(|r| r.0.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_crossovers_and_word_boundaries() {
        let item = Item {
            title: "AI芯片企业上市后，谁在买入这只股票？".into(),
            ..Default::default()
        };
        assert_eq!(classify("douyin", &item), ["科技", "财经"]);
        assert!(!matches("trailer", "ai"));
        assert!(matches("gpt5发布", "gpt"));
        assert_eq!(classify("yicai", &Item::default()), ["财经"]);
        assert_eq!(
            classify(
                "bili",
                &Item {
                    category: "商业财经".into(),
                    ..Default::default()
                }
            ),
            ["财经"]
        );
    }
}
