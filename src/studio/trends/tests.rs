use super::*;

#[test]
fn catalog_matches_realistic_public_payloads() {
    let examples = [
        (
            "douyin",
            json!({"word_list":[{"word":"芯片 #1/?","hot_value":"98"}]}),
        ),
        (
            "bili",
            json!({"list":[{"keyword":"新 CPU","heat_score":38}]}),
        ),
        (
            "bili_video",
            json!({"data":{"list":[{"title":"开源","bvid":"BV1ab23CD456","tname":"电脑","owner":{"name":"阿布"},"stat":{"view":923}}]}}),
        ),
        ("weibo", json!([{"title":"新车发布"}])),
        (
            "zhihu",
            json!({"data":[{"target":{"id":523,"title":"手机怎么选？"},"detail_text":"51 万热度"}]}),
        ),
        (
            "baidu",
            json!({"data":{"cards":[{"content":[{"word":"教育","hotScore":"500"}]}]}}),
        ),
        (
            "toutiao",
            json!({"data":[{"ClusterIdStr":"7460000000000000001","Title":"黄金价格","HotValue":"902"}]}),
        ),
        (
            "qq",
            json!({"idlist":[{"newslist":[{"id":"2026C89","url":"https://view.inews.qq.com/a/2026C89","hotEvent":{"ranking":3,"hotScore":"97"},"title":"测试"}]}]}),
        ),
        (
            "ithome",
            json!({"newslist":[{"title":"更新说明","url":"/1/050/001.htm","postdate":"2026-12-30T09:00:00.500","hitcount":318},{"title":"投放","url":"/1/050/002.htm","aid":25}]}),
        ),
        (
            "wallstreet",
            json!({"data":{"day_items":[{"id":"901","title":"观察","pageviews":935}]}}),
        ),
        (
            "yicai",
            json!([{"NewsID":"17","url":"/video/17.html","NewsTitle":"收盘","NewsLength":"01:02:03"},{"NewsID":"18","url":"/news/18.html","NewsTitle":"图文"}]),
        ),
        (
            "ac",
            json!({"rankList":[{"dougaId":4001,"channelName":"数码家电","title":"电脑","duration":3800,"viewCount":92},{"dougaId":4002,"channelName":"广告","title":"广告"}]}),
        ),
        (
            "ac_tech",
            json!({"rankList":[{"dougaId":"4011","channelName":"科技制造","title":"芯片"},{"title":"缺少编号"}]}),
        ),
        ("pear", Value::Null),
    ];
    assert_eq!(
        FEEDS.iter().filter(|f| f.id != douyin::ID).count(),
        examples.len()
    );
    for (id, sample) in examples {
        let feed = FEEDS.iter().find(|f| f.id == id).unwrap();
        let mut items = if id == "pear" {
            sources::pear(
                r#"<div class="popularem clearfix"><a href="video_300"><h2 class="popularem-title">A &amp; B</h2><div class="cm-duration">02:12</div></a></div>"#,
            )
        } else {
            sources::parse(id, &sample)
        };
        normalize(id, &mut items);
        assert_eq!(items.len(), 1, "{id}");
        let item = &items[0];
        assert_eq!(sources::platform(&item.url), Some(feed.platform));
        match id {
            "douyin" => {
                assert_eq!(item.heat, Some(98));
                assert!(item.url.contains("%23"));
                assert!(item.published.is_none());
            }
            "bili_video" => {
                assert_eq!(item.views, Some(923));
                assert_eq!(item.author, "阿布");
                assert_eq!(item.rank, None);
            }
            "qq" => assert_eq!(item.rank, Some(3)),
            "ithome" => {
                assert_eq!(
                    item.published.unwrap().to_rfc3339(),
                    "2026-12-30T01:00:00.500+00:00"
                );
                assert_eq!(item.topics, ["科技"]);
            }
            "wallstreet" => {
                assert_eq!(item.reads, Some(935));
                assert_eq!(item.topics, ["财经"]);
            }
            "yicai" => assert_eq!(item.seconds, Some(3723)),
            "ac" => assert_eq!(item.seconds, Some(3)),
            "pear" => {
                assert_eq!(item.seconds, Some(132));
                assert_eq!(item.title, "A & B");
            }
            _ => {}
        }
        assert!(sources::parse(id, &Value::Null).is_empty());
    }
}

#[test]
fn video_links_preserve_large_ids_and_filter_non_video_rows() {
    let mut rows = sources::parse(
        "douyin_video",
        &json!({"data":{"data":{"video_list":[
        {"item_id":"7471234567890123456","title":"发布会","nickname":"作者","statistics":{"digg_count":829},"create_time":1700000000},
        {"item_id":"123","title":"无效编号"}]}}}),
    );
    normalize("douyin_video", &mut rows);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].url,
        "https://www.douyin.com/video/7471234567890123456"
    );
    assert_eq!(rows[0].likes, Some(829));
    assert_eq!(rows[0].published.unwrap().timestamp(), 1700000000);
    let mut archive = sources::parse(
        "archive",
        &json!({"video":[
        {"bvid":"BV1ab23CD456","title":"产品评测","UP":"作者","tags":{"secondChannel":"电脑"},"views":543,"statLike":76,"pubdate":1700000000000_u64},
        {"bvid":"BV???","title":"无效"}]}),
    );
    normalize("bili_video", &mut archive);
    assert_eq!(archive.len(), 1);
    assert_eq!(archive[0].topics, ["科技"]);
    assert_eq!(archive[0].published, rows[0].published);
    assert_eq!(archive[0].likes, Some(76));
}

#[test]
fn same_board_rank_delta_and_origin_checks() {
    let mut items = sources::parse(
        "douyin",
        &json!({"word_list":[{"word":"A"},{"word":"B"},{"word":"B"},{"word":" "}]}),
    );
    let old = sources::parse(
        "douyin",
        &json!({"word_list":[{"word":"B"},{"word":"C"},{"word":"A"}]}),
    );
    normalize("douyin", &mut items);
    let mut current = list_at(Utc::now(), items);
    let before = Utc::now() - chrono::Duration::minutes(15);
    compare_lists(&list_at(before, old), &mut current);
    let items = current.items;
    assert_eq!(items.len(), 2);
    assert_eq!((items[0].delta, items[1].delta), (Some(2), Some(-1)));
    let mut origin = Origin {
        title: "A".into(),
        url: items[0].url.clone(),
        platform: "抖音".into(),
        as_of: Utc::now(),
    };
    origin.validate().unwrap();
    origin.platform = "B站".into();
    assert!(origin.validate().is_err());
    for url in [
        "https://www.bilibili.com.localhost/",
        "https://www.bilibili.com:123/a",
        "http://www.bilibili.com",
        "https://name@www.bilibili.com",
        "file:///a",
    ] {
        assert_eq!(sources::platform(url), None);
    }
}

fn list_at(at: DateTime<Utc>, items: Vec<Item>) -> Snapshot {
    Snapshot {
        fetched: Some(at),
        as_of: Some(at),
        items,
        ..Default::default()
    }
}

#[test]
fn new_entries_require_a_recent_comparable_list_and_survive_repeated_polls() {
    let now = Utc::now() - chrono::Duration::minutes(1);
    let earlier = now - chrono::Duration::minutes(15);
    let start = earlier - chrono::Duration::minutes(15);
    let rows = |names: &[&str]| {
        names
            .iter()
            .map(|name| Item {
                url: name.to_string(),
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };
    let mut baseline = list_at(start, rows(&["a"]));
    compare_lists(&Snapshot::default(), &mut baseline);
    assert!(baseline.items[0].entered_at.is_none());
    let mut next = list_at(earlier, rows(&["a", "b"]));
    compare_lists(&baseline, &mut next);
    assert_eq!(next.compared_with, Some(start));
    assert!(next.items[0].entered_at.is_none());
    assert_eq!(next.items[1].entered_at, Some(earlier));
    next.error = Some("网络中断".into());
    let mut current = list_at(now, rows(&["a", "b", "c"]));
    compare_lists(&next, &mut current);
    assert_eq!(current.items[1].entered_at, Some(earlier));
    assert_eq!(current.items[2].entered_at, Some(now));
    let mut repeat = list_at(now, rows(&["a", "b", "c"]));
    compare_lists(&current, &mut repeat);
    assert_eq!(repeat.compared_with, Some(earlier));
    Query {
        entered_hours: 1,
        ..Default::default()
    }
    .filter(&mut repeat);
    assert_eq!(repeat.items.len(), 2);
    assert_eq!(repeat.items[0].entered_at, Some(earlier));
    assert!(repeat.items.iter().all(|it| it.published.is_none()));
    for (time, archived) in [
        (now, true),
        (start, false),
        (now + chrono::Duration::hours(25), false),
    ] {
        let mut other = list_at(time, rows(&["d"]));
        other.archived = archived;
        compare_lists(&next, &mut other);
        assert!(other.compared_with.is_none() && other.items[0].entered_at.is_none());
    }
}

#[test]
fn select_and_filter_before_limiting() {
    let query:Query=serde_json::from_value(json!({"platforms":["B站","抖音"],"topic":"科技","kind":"video","keyword":"GPU，其他","exclude":"预告、广告","hours":24,"limit":1})).unwrap();
    assert_eq!(
        query
            .select()
            .unwrap()
            .iter()
            .map(|f| f.id)
            .collect::<Vec<_>>(),
        ["douyin_video", "bili_video"]
    );
    let now = Utc::now();
    let rows = [
        ("GPU", None),
        ("GPU", Some(now - chrono::Duration::hours(36))),
        ("GPU预告", Some(now)),
        ("gpu实测", Some(now)),
        ("其他", Some(now)),
    ];
    let mut snapshot = Snapshot {
        items: rows
            .into_iter()
            .map(|(title, published)| Item {
                title: title.into(),
                published,
                topics: vec!["科技".into()],
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    query.filter(&mut snapshot);
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(snapshot.items[0].title, "gpu实测");
    for q in [
        json!({"feeds":["other"]}),
        json!({"kind":"other"}),
        json!({"platforms":["other"]}),
        json!({"refresh":true,"offline":true}),
        json!({"hours":169}),
        json!({"entered_hours":25}),
        json!({"limit":0}),
    ] {
        assert!(
            serde_json::from_value::<Query>(q)
                .unwrap()
                .select()
                .is_err()
        );
    }
}

#[test]
fn cache_intervals_and_retry_backoff() {
    let now = Utc::now();
    let mut s = Snapshot {
        checked: Some(now),
        ..Default::default()
    };
    let q = Query::default();
    let fast = Query {
        refresh: true,
        ..Default::default()
    };
    let later = now + chrono::Duration::seconds(60);
    assert!(!due(&s, &fast, now));
    assert!(due(&s, &fast, later));
    assert!(!due(&s, &q, later));
    assert!(due(&s, &q, now + chrono::Duration::seconds(TTL)));
    s.error = Some("来源离线".into());
    assert!(due(&s, &q, later));
    assert!(!due(
        &Snapshot::default(),
        &Query {
            offline: true,
            ..Default::default()
        },
        now
    ));
}
