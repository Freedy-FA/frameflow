use super::*;
use crate::{config::Config, store::TaskStore};
use std::sync::Arc;

fn sample() -> Timeline {
    Timeline {
        title: "非破坏性剪辑".to_owned(),
        description: String::new(),
        tags: vec![],
        aspect: "landscape".to_owned(),
        clips: vec![Clip::new(Media::Task(Uuid::new_v4()), 120)],
        layers: vec![],
        caption_style: CaptionStyle::default(),
        terms: vec![],
    }
}
fn op(data: Value) -> Op {
    serde_json::from_value(data).unwrap()
}

#[test]
fn camera_snapshots_are_independent_and_paste_is_atomic() {
    let mut project = Project::new(sample());
    let camera = |zoom| Camera { zoom, x: 60, y: 40 };
    let knots = vec![
        Keyframe {
            at: 0,
            camera: camera(135),
        },
        Keyframe {
            at: 12,
            camera: camera(160),
        },
    ];
    let paste = |at, keys| Op::PasteKeys {
        clip: 1,
        at,
        keys,
        fit: false,
    };
    project.edit(&[paste(1, knots.clone())], None).unwrap();
    let saved = project.timeline.clone();
    assert_eq!(saved.clips[0].camera_at(13), camera(160));
    let mut duplicate = knots.clone();
    duplicate[1].at = 0;
    let mut bad = knots.clone();
    bad[1].camera.zoom = 301;
    for op in [
        paste(0, knots.clone()),
        paste(107, knots.clone()),
        paste(u32::MAX, knots.clone()),
        paste(30, vec![]),
        paste(30, duplicate),
        paste(30, bad),
        paste(30, vec![knots[1]]),
        paste(1, knots.clone()),
        paste(
            2,
            vec![
                knots[0],
                Keyframe {
                    at: 11,
                    camera: camera(200),
                },
            ],
        ),
        paste(
            20,
            (0..23)
                .map(|at| Keyframe {
                    at,
                    camera: camera(130),
                })
                .collect(),
        ),
    ] {
        assert!(
            project
                .edit(
                    &[
                        Op::Mark {
                            clip: 1,
                            at: 0,
                            text: "test".into()
                        },
                        op
                    ],
                    None
                )
                .is_err()
        );
        assert_eq!(project.timeline, saved);
        assert_eq!((project.revision, project.undo.len()), (2, 1));
    }
    let ops = [
        Op::Keyframe {
            clip: 1,
            at: 1,
            camera: None,
        },
        Op::Keyframe {
            clip: 1,
            at: 13,
            camera: None,
        },
        paste(50, knots),
    ];
    project.edit(&ops, None).unwrap();
    let moved = project.timeline.clone();
    assert_eq!(moved.clips[0].camera_at(62), camera(160));
    project.edit(&[], Some("undo")).unwrap();
    assert_eq!(project.timeline, saved);
    project.edit(&[], Some("redo")).unwrap();
    assert_eq!(project.timeline, moved);
}

#[test]
fn smooth_camera_paths_preserve_endpoints_and_avoid_rounded_collisions() {
    let mut clip = sample().clips.remove(0);
    clip.x = 15;
    clip.y = 70;
    clip.zoom = 120;
    for back in [true, false] {
        let min = if back { 9 } else { 5 };
        for frames in (1..=40).chain([119, 120, LIMIT - 1, LIMIT]) {
            clip.frames = frames;
            if frames < min {
                assert!(clip.smooth_zoom(180, back).is_err());
                continue;
            }
            let keys = clip.smooth_zoom(180, back).unwrap();
            assert_eq!(keys.first().unwrap().at, 0);
            assert_eq!(keys.last().unwrap().at, frames - 1);
            assert!(keys.iter().all(|k| (k.camera.x, k.camera.y) == (15, 70)));
            let mut shot = clip.clone();
            shot.paste_keys(0, &keys, true).unwrap();
            assert_eq!(shot.camera_at(0), clip.camera());
            let peak = if back { (frames - 1) / 2 } else { frames - 1 };
            assert_eq!(shot.camera_at(peak).zoom, 180);
            assert_eq!(
                shot.camera_at(frames - 1).zoom,
                if back { 120 } else { 180 }
            );
            assert_eq!(shot.camera_path().unwrap(), keys);
        }
    }
}

#[test]
fn fitting_a_path_rescales_its_interior_without_overwriting_framing() {
    let mut t = sample();
    t.clips[0].frames = 31;
    let fit = op(json!({"op":"paste_keys","clip":1,"at":0,"fit":true,"keys":[
        {"at":0,"camera":{"zoom":120,"x":50,"y":50}},
        {"at":15,"camera":{"zoom":200,"x":0,"y":0}},
        {"at":60,"camera":{"zoom":125,"x":100,"y":100}}
    ]}));
    let result = t.apply(std::slice::from_ref(&fit)).unwrap();
    assert_eq!(result.clips[0].zoom, 120);
    assert_eq!(result.clips[0].keys[0].at, 8);
    assert_eq!(result.clips[0].camera_at(30).zoom, 125);
    assert!(result.apply(std::slice::from_ref(&fit)).is_err());
    t.clips[0].zoom = 105;
    assert!(t.apply(std::slice::from_ref(&fit)).is_err());
    t.clips[0].zoom = 100;
    t.clips[0].frames = 2;
    assert!(t.apply(&[fit]).is_err());
}

#[test]
fn highlights_survive_splits_speed_cuts_and_replays() {
    let mut t = sample();
    t.clips[0].caption = "🌊 呃 morning breeze".into();
    let word = |a, b, c, d| json!({"from":a,"to":b,"start":c,"end":d});
    let apply = |list| t.apply(&[op(json!({"op":"highlights","line":1,"words":list}))]);
    let words = json!([
        word(2, 3, 6, 15),
        word(4, 11, 30, 60),
        word(12, 18, 75, 116)
    ]);
    let h = apply(words.clone()).unwrap();
    for bad in [
        json!([word(2, 3, 1, 121)]),
        json!([word(2, 30, 1, 4)]),
        json!([word(2, 3, 1, 9), word(4, 11, 8, 20)]),
        json!([word(1, 2, 1, 9)]),
    ] {
        assert!(apply(bad).is_err());
    }
    let split = h.apply(&[Op::Split { clip: 1, at: 44 }]).unwrap();
    let sentences = split
        .apply(&[Op::SplitLine {
            line: 1,
            at: 68,
            offset: 11,
        }])
        .unwrap();
    assert_eq!(sentences.transcript()[1].words[0].from, 0);
    let joined = sentences.apply(&[Op::MergeLines { line: 1 }]).unwrap();
    assert_eq!(
        serde_json::to_value(&joined.transcript()[0].words).unwrap(),
        words
    );
    assert_eq!(
        serde_json::to_value(&split.transcript()[0].words).unwrap(),
        words
    );
    let replay = split
        .apply(&[op(json!({"op":"assemble","lines":[1,1]}))])
        .unwrap();
    assert_eq!(replay.transcript().len(), 2);
    assert_eq!(replay.transcript()[1].words[1].start, 150);
    let sped = h
        .apply(&[op(json!({"op":"set","clip":1,"speed":200}))])
        .unwrap();
    assert_eq!(sped.transcript()[0].words[1].end, 30);
    let cleaned = split
        .apply(&[op(
            json!({"op":"cut_words","line":1,"from":2,"to":3,"start":6,"end":15}),
        )])
        .unwrap();
    let l = &cleaned.transcript()[0];
    assert_eq!(l.text, "🌊 morning breeze");
    assert_eq!(
        serde_json::to_value(&l.words).unwrap(),
        json!([word(2, 9, 21, 51), word(10, 16, 66, 107)])
    );
    let changed = h
        .apply(&[op(json!({"op":"edit_line","line":1,"text":"Good morning"}))])
        .unwrap();
    assert!(changed.transcript()[0].words.is_empty());
    assert!(
        h.apply(&[op(json!({"op":"highlights","line":1,"words":[]}))])
            .unwrap()
            .transcript()[0]
            .words
            .is_empty()
    );
}

#[test]
fn simultaneous_word_cuts_use_original_positions_and_reject_inverted_or_overlapping_joins() {
    let mut t = sample();
    t.import_srt("1\n00:00:00,000 --> 00:00:02,000\n🌊嗯海海边\n\n2\n00:00:02,000 --> 00:00:03,000\n呃。\n\n3\n00:00:03,000 --> 00:00:04,000\nvery very nice").unwrap();
    let cuts = json!([
        {"line":3,"from":0,"to":5,"start":90,"end":99},
        {"line":1,"from":3,"to":4,"start":31,"end":40},
        {"line":1,"from":1,"to":2,"start":10,"end":20},
        {"line":2,"from":0,"to":2,"start":60,"end":90}
    ]);
    let apply = |v| t.apply(&[op(json!({"op":"cut_phrases","cuts":v,"ripple":true}))]);
    let next = apply(cuts.clone()).unwrap();
    assert_eq!(next.total(), 62);
    assert_eq!(
        next.transcript()
            .iter()
            .map(|l| (l.text, l.start, l.end))
            .collect::<Vec<_>>(),
        [("🌊海边", 0, 41), ("very nice", 41, 62)]
    );
    for (k, n) in [("from", 1), ("start", 19), ("end", 61), ("line", 0)] {
        let mut invalid = cuts.clone();
        invalid[1][k] = json!(n);
        assert!(apply(invalid).is_err());
    }
    let mut full = cuts.clone();
    full[2]["start"] = json!(0);
    full[1]["start"] = json!(20);
    full[1]["end"] = json!(60);
    assert!(apply(full).is_err());
    assert_eq!(t.total(), 120);
    assert_eq!(t.transcript().len(), 3);
}

#[test]
fn removing_words_keeps_a_single_editable_cue_and_respects_locking() {
    let mut t = sample();
    t.clips[0].caption = "海🌊那个风".into();
    let title = TitlePreset::Opening.layer(20, 70, "海岸");
    t.layers = vec![
        title.clone(),
        Layer {
            locked: true,
            ..title
        },
    ];
    let cut =
        op(json!({"op":"cut_words","line":1,"from":2,"to":4,"start":31,"end":55,"ripple":true}));
    let next = t.apply(&[cut]).unwrap();
    assert_eq!(next.clips[1].in_frame, 55);
    assert_eq!(next.transcript().len(), 1);
    let row = &next.transcript()[0];
    assert_eq!((row.start, row.end, row.text), (0, 96, "海🌊风"));
    assert_eq!(next.layers.len(), 3);
    assert_eq!(next.layers[1].start, 31);
    assert_eq!(next.layers[1].animation.unwrap().offset, 35);
    assert_eq!(next.layers[2], t.layers[1]);
    assert_eq!(t.clips[0].caption, "海🌊那个风");
}

#[test]
fn word_ranges_cross_camera_cuts_and_reject_bad_offsets() {
    let mut t = sample();
    t = t
        .apply(&[
            Op::Split { clip: 1, at: 60 },
            op(json!({"op":"edit_line","text":"one um two","start":10,"end":90})),
            op(json!({"op":"edit_line","text":"after","start":90,"end":119})),
        ])
        .unwrap();
    let cut = |from, to, start, end| Op::CutWords {
        line: 1,
        from,
        to,
        start,
        end,
        ripple: false,
    };
    for value in [
        cut(3, 4, 45, 75),
        cut(4, 4, 45, 75),
        cut(4, 12, 45, 75),
        cut(4, 6, 45, 45),
        cut(4, 6, 9, 50),
        cut(4, 6, 24, 91),
        cut(4, 6, 10, 90),
        cut(4, usize::MAX, 45, 75),
    ] {
        assert!(t.apply(&[value]).is_err());
    }
    let next = t.apply(&[cut(4, 6, 45, 75)]).unwrap();
    assert_eq!(next.clips.len(), 2);
    assert_eq!(next.clips[1].in_frame, 75);
    let rows = next.transcript();
    assert_eq!(
        (rows[0].start, rows[0].end, rows[0].text),
        (10, 60, "one two")
    );
    assert_eq!(
        (rows[1].start, rows[1].end, rows[1].text),
        (60, 89, "after")
    );
    let empty = t.apply(&[cut(0, 10, 10, 90)]).unwrap();
    assert_eq!(empty.transcript().len(), 1);
    assert_eq!(empty.transcript()[0].text, "after");
}

#[test]
fn animated_titles_survive_splitting_trimming_and_repeated_ripple() {
    let mut t = sample();
    t = t
        .apply(&[op(json!({"op":"title","preset":"chapter","start":2,
        "frames":60,"text":"  海风  "}))])
        .unwrap();
    let l = &t.layers[0];
    let a = l.animation.unwrap();
    assert_eq!(a.pose(60, 0).alpha, 0.);
    assert_eq!(a.pose(60, 6).alpha, 0.5);
    assert_eq!(a.pose(60, 6).y, -0.03);
    assert_eq!(a.pose(60, 54).alpha, 5. / 9.);
    assert_eq!(a.pose(60, 59).alpha, 0.);
    assert_eq!(t.srt().matches("海风").count(), 1);
    let q = t
        .apply(&[
            Op::LayerSplit { index: 1, at: 4 },
            Op::LayerTrim {
                index: 2,
                left: 1,
                right: 1,
            },
            op(json!({"op":"excise","ripple":true,"ranges":[{"start":9,"end":55}]})),
        ])
        .unwrap();
    assert_eq!(q.layers.len(), 3);
    for (layer, offset) in q.layers.iter().zip([0, 5, 53]) {
        let anim = layer.animation.unwrap();
        assert_eq!(anim.offset, offset);
        assert_eq!(anim.span, Some(60));
        for i in 0..layer.frames {
            assert_eq!(anim.pose(layer.frames, i), a.pose(60, i + offset));
        }
    }
}

#[test]
fn short_titles_stay_visible_and_invalid_clocks_are_refused() {
    let t = sample();
    let a = TitlePreset::Opening.layer(0, 1, "单帧").animation.unwrap();
    for len in 1..=12 {
        assert_eq!(a.pose(len, (len - 1) / 2).alpha, 1.);
    }
    for data in [
        json!({"offset":u32::MAX}),
        json!({"span":10}),
        json!({"enter_frames":0}),
        json!({"exit_frames":61}),
        json!({"offset":3,"span":32}),
    ] {
        assert!(
            t.apply(&[op(json!({"op":"layer","item":{"start":0,"frames":30,
            "content":{"kind":"text","text":"A","x":30,"y":50,"size":45},
            "animation":data}}))])
                .is_err()
        );
    }
    assert!(
        t.apply(&[op(json!({"op":"layer","item":{"start":0,"frames":30,
        "content":{"kind":"sound","media":t.clips[0].media,"volume":50},
        "animation":{"enter":"left"}}}))])
            .is_err()
    );
    assert!(
        t.apply(&[op(json!({"op":"title","preset":"opening","start":120,
        "frames":30,"text":"片尾之外"}))])
            .is_err()
    );
    let old = t
        .apply(&[op(json!({"op":"layer","item":{"start":0,"frames":30,
        "content":{"kind":"text","text":"老工程","x":30,"y":50,"size":45}}}))])
        .unwrap();
    let layer = serde_json::to_value(&old.layers[0]).unwrap();
    assert!(layer.get("animation").is_none() && layer["content"].get("plate").is_none());
}

#[test]
fn ripple_projects_original_intervals_once_and_protects_locked_items() {
    let mut t = sample();
    let media = t.clips[0].media;
    t.clips[0].speed = 150;
    t=t.apply(&[
        op(json!({"op":"mark","clip":1,"at":10,"text":"删去"})),
        op(json!({"op":"mark","clip":1,"at":100,"text":"结尾"})),
        op(json!({"op":"layer","item":{"start":5,"frames":110,"content":{"kind":"sound","media":media,"in_frame":2,"volume":70,"fade":2,"duck":true}}})),
        op(json!({"op":"layer","item":{"start":8,"frames":100,"content":{"kind":"text","text":"标题","x":50,"y":20,"size":60}}})),
        op(json!({"op":"layer","item":{"start":15,"frames":80,"locked":true,"content":{"kind":"overlay","media":media,"x":20,"y":20,"width":30}}})),
        op(json!({"op":"layer","item":{"start":90,"frames":60,"content":{"kind":"overlay","media":media,"x":20,"y":20,"width":30}}})),
    ]).unwrap();
    let q = t
        .apply(&[op(json!({"op":"excise","ripple":true,"ranges":[
            {"start":60,"end":80},{"start":10,"end":18},{"start":16,"end":30},{"start":30,"end":32}
        ]}))])
        .unwrap();
    assert_eq!(q.total(), 78);
    assert_eq!(
        q.clips
            .iter()
            .map(|c| (c.in_frame, c.frames))
            .collect::<Vec<_>>(),
        [(0, 10), (48, 28), (120, 40)]
    );
    assert_eq!(q.clips[2].markers[0].at, 20);
    assert!(q.clips[0].markers.is_empty());
    assert_eq!(
        q.layers
            .iter()
            .map(|l| (l.start, l.frames))
            .collect::<Vec<_>>(),
        [(5, 5), (10, 28), (38, 35), (8, 58), (15, 80), (48, 60)]
    );
    assert_eq!(q.layers[4], t.layers[2]);
    assert!(matches!(
        q.layers[0].content,
        Content::Sound {
            fade: 2,
            fade_out: Some(0),
            ..
        }
    ));
    assert!(matches!(
        q.layers[2].content,
        Content::Sound {
            in_frame: 77,
            fade: 0,
            fade_out: Some(2),
            duck: true,
            ..
        }
    ));
    assert!(q.apply(&[Op::Erase { index: 5 }]).is_err());
    assert!(
        q.apply(&[Op::LayerTrim {
            index: 5,
            left: 2,
            right: 0
        }])
        .is_err()
    );
    let v = q
        .apply(&[
            op(json!({"op":"layer_control","index":5,"locked":false,"hidden":true})),
            Op::LayerSplit { index: 5, at: 30 },
            Op::LayerTrim {
                index: 6,
                left: 5,
                right: 9,
            },
            Op::LayerOrder { index: 6, to: 1 },
        ])
        .unwrap();
    assert!(v.layers[0].hidden);
    assert_eq!((v.layers[0].start, v.layers[0].frames), (50, 36));
    assert!(matches!(
        v.layers[0].content,
        Content::Overlay { in_frame: 35, .. }
    ));
}

#[test]
fn keyframe_path_and_markers_survive_cuts_speed_changes_and_history() {
    let mut t = sample();
    t.clips[0].frames = 121;
    let mut p = Project::new(t);
    p.edit(
        &[
            op(json!({"op":"keyframe","clip":1,"at":90,"camera":{"zoom":120,"x":20,"y":10}})),
            op(json!({"op":"keyframe","clip":1,"at":30,"camera":{"zoom":160,"x":80,"y":90}})),
            op(json!({"op":"mark","clip":1,"at":90,"text":"留白"})),
            op(json!({"op":"caption_style","style":{"preset":"mint","size":63,"bottom":18}})),
        ],
        None,
    )
    .unwrap();
    let t = p.timeline.clone();
    assert_eq!(
        t.clips[0].camera_at(60),
        Camera {
            zoom: 140,
            x: 50,
            y: 50
        }
    );
    assert_eq!(t.clips[0].camera_at(120), t.clips[0].camera());
    p.edit(&[Op::Split { clip: 1, at: 60 }], None).unwrap();
    assert_eq!(p.timeline.clips[1].camera(), t.clips[0].camera_at(60));
    assert_eq!(p.timeline.clips[1].keys[0].at, 30);
    assert_eq!(p.timeline.clips[0].motion, Some(t.clips[0].camera_at(59)));
    p.edit(&[], Some("undo")).unwrap();
    assert_eq!(p.timeline, t);
    p.edit(&[op(json!({"op":"set","clip":1,"speed":200}))], None)
        .unwrap();
    assert_eq!(p.timeline.clips[0].keys[0].at, 15);
    assert_eq!(p.timeline.clips[0].markers[0].at, 45);
    let before = p.timeline.clone();
    for bad in [
        json!({"op":"keyframe","clip":1,"at":61,"camera":{"zoom":101,"x":0,"y":0}}),
        json!({"op":"set","clip":1,"frames":1}),
        json!({"op":"set","clip":1,"transition_frames":0}),
        json!({"op":"set","clip":1,"grade":{"contrast":101}}),
        json!({"op":"caption_style","style":{"size":121}}),
        json!({"op":"excise","ripple":true,"ranges":[{"start":0,"end":4},{"start":20,"end":99}]}),
        json!({"op":"mark","clip":1,"at":1,"text":"x".repeat(61)}),
    ] {
        assert!(p.edit(&[op(bad)], None).is_err());
        assert_eq!(p.timeline, before);
    }
}

#[test]
fn old_project_defaults_and_hidden_title_srt_are_stable() {
    let t:Timeline=serde_json::from_value(json!({"title":"旧工程","aspect":"square","clips":[{"media":{"task":Uuid::new_v4()},"frames":30,"caption":"原字"}],"layers":[{"start":0,"frames":30,"content":{"kind":"text","text":"题字","x":10,"y":10,"size":60}}]})).unwrap();
    assert!(t.srt().contains("题字"));
    let q = t
        .apply(&[
            op(json!({"op":"layer_control","index":1,"hidden":true})),
            op(json!({"op":"caption_style","style":{"hidden":true}})),
        ])
        .unwrap();
    assert!(!q.srt().contains("题字"));
    assert!(q.transcript_srt().contains("原字"));
    assert_eq!(q.clips[0].transition_frames, 12);
}

fn timed() -> Timeline {
    sample()
        .apply(&[
            Op::Split { clip: 1, at: 60 },
            Op::ImportSrt {
                srt: concat!(
                    "\u{feff}1\r\n00:00:00,100 --> 00:00:01,000\r\n晨风\r\n\r\n",
                    "2\r\n00:00:01.500 --> 00:00:02.500\r\n跨镜头\r\n第二行\r\n \r\n",
                    "00:00:03,000 --> 00:00:04,000\r\n暮色"
                )
                .into(),
            },
        ])
        .unwrap()
}

#[test]
fn dialogue_budget_accepts_an_exact_decimal_frame_boundary() {
    let mut t = sample();
    t.clips[0].frames = 123;
    t.clips[0].caption = "灯塔".into();
    t.clips.push(Clip::new(Media::Task(Uuid::new_v4()), 30));
    let command = |s| dialogue::instruction(&t, s, false, &Default::default());
    let (cut, _) = command("压缩到4.1秒，必留「灯塔」").unwrap().unwrap();
    assert_eq!(t.apply(&[cut]).unwrap().total(), 123);
    assert!(command("压缩到4.099秒，必留「灯塔」").is_err());
}

#[test]
fn dialogue_moves_preserve_gaps_and_cross_camera_dialogue() {
    let mut t = timed();
    t.clips[0].markers.push(Marker {
        at: 52,
        text: "景别".into(),
    });
    t=t.apply(&[op(json!({"op":"layer","item":{"start":46,"frames":12,"content":{"kind":"text","text":"题","size":55,"x":50,"y":50}}})),
        op(json!({"op":"layer","item":{"locked":true,"start":46,"frames":12,"content":{"kind":"text","text":"角标","size":55,"x":50,"y":50}}}))]).unwrap();
    let read = |phrase| {
        dialogue::instruction(&t, phrase, true, &Default::default())
            .unwrap()
            .unwrap()
            .0
    };
    let moved = t.apply(&[read("把提到「跨镜头」的那句放到开头")]).unwrap();
    assert_eq!(moved.total(), 120);
    assert_eq!(moved.clips[0].markers[0].at, 7);
    assert_eq!(moved.layers[0].start, 1);
    assert_eq!(moved.layers[1].start, 46);
    assert_eq!(
        moved
            .transcript()
            .iter()
            .map(|l| (l.start, l.end))
            .collect::<Vec<_>>(),
        [(0, 30), (33, 60), (90, 120)]
    );
    let moved = t.apply(&[read("把第2句移到结尾")]).unwrap();
    assert_eq!(moved.transcript().last().unwrap().start, 90);
    assert_eq!(moved.total(), 120);
    assert_eq!(
        t.apply(&[read("只保留包含“晨风”的句子")]).unwrap().total(),
        27
    );
    assert_eq!(
        t.apply(&[read("剪掉提到「暮色」的句子")]).unwrap().total(),
        90
    );
    for phrase in [
        "把第0句放到开头",
        "把「没有」这句放到片尾",
        "剪掉包含「」的句子",
        "压缩到1秒，必留「晨风」、「暮色」",
        "压缩到4秒",
        "压缩到2秒，必留「无」",
    ] {
        assert!(
            dialogue::instruction(&t, phrase, true, &Default::default()).is_err(),
            "{phrase}"
        );
    }
    let short = t.apply(&[read("压缩到2秒，必留「暮色」")]).unwrap();
    assert_eq!(short.total(), 60);
    assert_eq!(short.transcript()[1].text, "暮色");
    let supplied = grouping::Options {
        groups: Some(grouping::suggested(&t.transcript())),
        ..Default::default()
    };
    let (same, _) = dialogue::instruction(&t, "压缩到2秒，必留「暮色」", true, &supplied)
        .unwrap()
        .unwrap();
    assert_eq!(t.apply(&[same]).unwrap(), short);
    let duplicates = t
        .apply(&[Op::Assemble {
            speech: None,
            lines: vec![1, 2, 1],
            padding: 0,
            ripple: false,
        }])
        .unwrap();
    assert!(
        dialogue::instruction(&duplicates, "把「晨风」放到片头", true, &Default::default())
            .is_err()
    );
}

#[test]
fn duplicate_dialogue_can_be_addressed_independently() {
    let t = sample()
        .apply(&[
            op(json!({"op":"edit_line","start":0,"end":120,"text":"重复"})),
            Op::Duplicate { clip: 1 },
            op(json!({"op":"edit_line","line":2,"text":"第二遍"})),
        ])
        .unwrap();
    assert_eq!(t.transcript()[0].text, "重复");
    assert_eq!(t.transcript()[1].text, "第二遍");
}

#[test]
fn import_crosses_cuts_without_chopping_media_or_duplicating_dialogue() {
    let t = timed();
    assert_eq!(t.clips.len(), 2);
    assert_eq!(t.clips[1].in_frame, 60);
    assert_eq!(t.clips[1].cues[0].start, 0);
    assert_eq!(t.clips[1].cues[0].end, 15);
    assert_eq!(t.transcript().len(), 3);
    assert_eq!(t.transcript()[1].text, "跨镜头 第二行");
    assert_eq!(t.srt(), t.transcript_srt());
    let roundtrip = sample()
        .apply(&[Op::ImportSrt {
            srt: t.transcript_srt(),
        }])
        .unwrap();
    assert_eq!(roundtrip.srt(), t.srt());
    let split = t.apply(&[Op::Split { clip: 1, at: 18 }]).unwrap();
    assert_eq!(split.srt(), t.srt());
    let moved = t.apply(&[Op::Move { clip: 2, to: 1 }]).unwrap();
    assert_eq!(moved.transcript().len(), 4);
    assert_eq!(moved.transcript()[0].start, 0);
    assert_eq!(moved.transcript()[2].text, "晨风");
    let changed = t
        .apply(&[
            op(json!({"op":"edit_line","line":2,"text":"已修改"})),
            op(json!({"op":"set","clip":1,"speed":150})),
            Op::Trim {
                clip: 2,
                left: 5,
                right: 6,
            },
        ])
        .unwrap();
    assert_eq!(changed.transcript().len(), 3);
    let lines = changed.transcript();
    assert_eq!(
        (lines[1].start, lines[1].end, lines[1].text),
        (30, 50, "已修改")
    );
    assert_eq!((lines[2].start, lines[2].end), (65, 89));
}

#[test]
fn line_retiming_deletion_and_main_cut_are_distinct_and_undoable() {
    let t = timed();
    let retimed = t
        .apply(&[op(
            json!({"op":"edit_line","line":2,"text":"风起","start":39,"end":81}),
        )])
        .unwrap();
    let simple = retimed
        .apply(&[op(json!({"op":"edit_line","line":2,"text":""}))])
        .unwrap();
    assert_eq!(simple.total(), 120);
    assert_eq!(simple.transcript().len(), 2);
    let mut p = Project::new(retimed.clone());
    p.edit(&[Op::CutRange { start: 39, end: 81 }], None)
        .unwrap();
    assert_eq!(p.timeline.total(), 78);
    assert_eq!(p.timeline.clips[1].in_frame, 81);
    let lines = p.timeline.transcript();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        (lines[1].start, lines[1].end, lines[1].text),
        (48, 78, "暮色")
    );
    p.edit(&[], Some("undo")).unwrap();
    assert_eq!(p.timeline, retimed);
    p.edit(&[], Some("redo")).unwrap();
    assert_eq!(p.timeline.total(), 78);
    let old = sample()
        .apply(&[op(json!({"op":"set","clip":1,"caption":"整段字幕"}))])
        .unwrap();
    let edited = old
        .apply(&[
            op(json!({"op":"edit_line","line":1,"text":"第一句","end":30})),
            op(json!({"op":"edit_line","start":45,"end":117,"text":"第二句"})),
        ])
        .unwrap();
    assert_eq!(edited.transcript().len(), 2);
    assert_eq!(edited.transcript()[0].end, 30);
    assert!(edited.clips[0].caption.is_empty());
}

#[test]
fn removing_an_interval_carries_the_mix_and_camera_and_leaves_layers_fixed() {
    let mut t = sample();
    let c = &mut t.clips[0];
    let mix = Uuid::new_v4();
    c.mix = Some(Mix::Task {
        task: mix,
        in_frame: 40,
    });
    c.speed = 150;
    c.in_frame = 10;
    c.motion = Some(Camera {
        zoom: 219,
        x: 50,
        y: 50,
    });
    c.fade_in = 4;
    c.fade_out = 6;
    t.layers.push(Layer {
        animation: None,
        locked: false,
        hidden: false,
        start: 90,
        frames: 20,
        content: Content::Text {
            plate: Plate::Plain,
            text: "固定".into(),
            x: 50,
            y: 10,
            size: 60,
            yellow: false,
        },
    });
    let cut = t.apply(&[Op::CutRange { start: 20, end: 70 }]).unwrap();
    assert_eq!(cut.total(), 70);
    assert_eq!(cut.layers, t.layers);
    assert_eq!(cut.clips[0].motion.unwrap().zoom, 119);
    assert_eq!(cut.clips[1].zoom, 170);
    assert_eq!(cut.clips[1].in_frame, 115);
    assert_eq!(cut.clips[1].audio(), (Media::Task(mix), 145));
    assert_eq!((cut.clips[0].fade_out, cut.clips[1].fade_in), (0, 0));
}

#[test]
fn invalid_dialogue_operations_leave_project_and_history_unchanged() {
    let mut p = Project::new(timed());
    let before = p.timeline.clone();
    for s in [
        "",
        "00:00:01,033 --> 00:00:01,039\n短",
        "00:00:00,000 --> 00:00:01,000\n第一句\n\n00:00:00,100 --> 00:00:00,800\n重叠",
        "00:00:00,000 --> 00:00:01,000\n第一句\n2\n00:00:02,000 --> 00:00:03,000\n少了空行",
        "00:00:00,000 --> 00:00:10,000\n超时",
        "00:00:00,000 --> 00:00:01,000\n",
        "00:00:00,000 --> 00:00:01,1000\n无效毫秒",
        "00:00:00,000 --> 999999999:00:00,100\n错误",
    ] {
        assert!(
            p.edit(&[Op::ImportSrt { srt: s.into() }], None).is_err(),
            "{s:?}"
        );
    }
    for v in [
        json!({"op":"edit_line","line":2,"start":1,"text":"重叠"}),
        json!({"op":"edit_line","line":0,"text":"错"}),
        json!({"op":"edit_line","start":0,"end":4,"text":"覆盖"}),
        json!({"op":"set","clip":1,"caption":"覆盖"}),
        json!({"op":"cut_range","start":0,"end":121}),
        json!({"op":"cut_range","start":30,"end":30}),
        json!({"op":"cut_range","start":42,"end":1}),
    ] {
        assert!(p.edit(&[op(v)], None).is_err());
    }
    assert_eq!(p.timeline, before);
    assert_eq!((p.revision, p.undo.len(), p.redo.len()), (1, 0, 0));
}

#[test]
fn split_at_speed_preserves_source_and_mix_inpoints() {
    let mut t = sample();
    let original = t.clips[0].media;
    let mix = Uuid::new_v4();
    let c = &mut t.clips[0];
    c.in_frame = 18;
    c.mix = Some(Mix::Task {
        task: mix,
        in_frame: 36,
    });
    c.fade_in = 4;
    c.fade_out = 5;
    c.caption = "海浪".to_owned();
    let result = t
        .apply(&[
            op(json!({"op":"set","clip":1,"speed":150})),
            Op::Split { clip: 1, at: 30 },
            Op::Trim {
                clip: 2,
                left: 10,
                right: 5,
            },
        ])
        .unwrap();
    assert_eq!(result.total(), 65);
    let a = &result.clips[0];
    let b = &result.clips[1];
    assert_eq!(a.media, original);
    assert_eq!(b.in_frame, 78);
    assert_eq!(b.audio(), (Media::Task(mix), 96));
    assert_eq!((a.fade_in, a.fade_out, b.fade_in, b.fade_out), (4, 0, 0, 5));
    assert_eq!(a.caption, b.caption);
    let detach = result
        .apply(&[op(json!({"op":"set","clip":2,"detach_mix":true}))])
        .unwrap();
    assert_eq!(detach.clips[1].audio(), (original, 78));
}

#[test]
fn cutting_motion_preserves_framing_and_half_speed_last_frame() {
    let t = sample()
        .apply(&[
            op(json!({"op":"set","clip":1,"frames":101,"x":0,"y":100,
            "motion":{"zoom":200,"x":100,"y":0}})),
            Op::Split { clip: 1, at: 40 },
            Op::Trim {
                clip: 2,
                left: 10,
                right: 15,
            },
        ])
        .unwrap();
    assert_eq!(
        t.clips[0].motion,
        Some(Camera {
            zoom: 139,
            x: 39,
            y: 61
        })
    );
    assert_eq!(
        t.clips[1].camera(),
        Camera {
            zoom: 150,
            x: 50,
            y: 50
        }
    );
    assert_eq!(
        t.clips[1].motion,
        Some(Camera {
            zoom: 185,
            x: 85,
            y: 15
        })
    );
    let reset = t
        .apply(&[op(json!({"op":"set","clip":1,"clear_motion":true}))])
        .unwrap();
    assert!(reset.clips[0].motion.is_none());
    let slow = sample()
        .apply(&[
            op(json!({"op":"set","clip":1,"speed":50})),
            Op::Split { clip: 1, at: 239 },
        ])
        .unwrap();
    assert_eq!((slow.clips[1].in_frame, slow.clips[1].frames), (119, 1));
}

#[test]
fn history_is_atomic_bounded_and_redo_does_not_cross_a_branch() {
    let mut p = Project::new(sample());
    let before = p.timeline.clone();
    assert!(
        p.edit(
            &[Op::Duplicate { clip: 1 }, Op::Split { clip: 2, at: 121 }],
            None
        )
        .is_err()
    );
    assert_eq!((p.revision, p.undo.len()), (1, 0));
    assert_eq!(p.timeline, before);
    p.edit(
        &[Op::Split { clip: 1, at: 40 }, Op::Move { clip: 1, to: 2 }],
        None,
    )
    .unwrap();
    assert_eq!(p.timeline.clips[0].in_frame, 40);
    assert_eq!(p.undo.len(), 1);
    p.edit(&[], Some("undo")).unwrap();
    assert_eq!(p.timeline, before);
    p.edit(&[], Some("redo")).unwrap();
    assert_eq!(p.timeline.clips[1].frames, 40);
    p.edit(&[], Some("undo")).unwrap();
    p.edit(
        &[Op::Trim {
            clip: 1,
            left: 2,
            right: 0,
        }],
        None,
    )
    .unwrap();
    assert!(p.edit(&[], Some("redo")).is_err());
    for _ in 0..HISTORY + 2 {
        p.edit(
            &[Op::Trim {
                clip: 1,
                left: 1,
                right: 0,
            }],
            None,
        )
        .unwrap();
    }
    assert_eq!(p.undo.len(), HISTORY);
    let reloaded: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    assert_eq!(reloaded.timeline, p.timeline);
    assert_eq!(reloaded.undo, p.undo);
}

#[test]
fn refuses_bad_commands_and_overflow_before_rendering() {
    let t = sample();
    for data in [
        json!({"op":"trim","clip":1,"left":u32::MAX,"right":4}),
        json!({"op":"split","clip":1,"at":0}),
        json!({"op":"move","clip":0,"to":1}),
        json!({"op":"remove","clip":2}),
        json!({"op":"canvas","aspect":"1024x640"}),
        json!({"op":"set","clip":1,"speed":0}),
        json!({"op":"set","clip":1,"frames":u32::MAX}),
        json!({"op":"set","clip":1,"fade_out":61}),
        json!({"op":"set","clip":1,"caption":"字".repeat(241)}),
        json!({"op":"layer","item":{"start":u32::MAX,"frames":5,"content":{"kind":"text","text":"Hi","size":40,"x":50,"y":50}}}),
    ] {
        assert!(t.apply(&[op(data.clone())]).is_err(), "{data}");
    }
    for data in [
        json!({"op":"set","clip":1,"look":"scale=200:200"}),
        json!({"op":"set","clip":1,"media":{"file":"C:/other.mp4"}}),
        json!({"op":"remove","clip":1,"path":"https://example.org/"}),
        json!({"op":"insert","at":1,"item":{"media":{"task":"not-an-id"},"frames":90}}),
        json!({"op":"publish"}),
    ] {
        assert!(
            serde_json::from_value::<Op>(data.clone()).is_err(),
            "{data}"
        );
    }
}

#[test]
fn srt_follows_clips_and_clips_absolute_text_at_end() {
    let t=sample().apply(&[
        Op::Split{clip:1,at:100},
        op(json!({"op":"set","clip":2,"caption":"尾声"})),
        op(json!({"op":"layer","item":{"start":90,"frames":60,"content":{"kind":"text","text":"标题","size":40,"x":50,"y":50}}})),
    ]).unwrap();
    assert_eq!(
        t.srt(),
        "1\n00:00:03,000 --> 00:00:04,000\n标题\n\n2\n00:00:03,333 --> 00:00:04,000\n尾声\n\n"
    );
    let t = t.apply(&[Op::Move { clip: 2, to: 1 }]).unwrap();
    assert!(
        t.srt()
            .starts_with("1\n00:00:00,000 --> 00:00:00,667\n尾声")
    );
}

#[tokio::test]
async fn two_writers_cannot_overwrite_the_same_revision() {
    let dir = std::env::temp_dir().join(format!("frameflow-timeline-test-{}", Uuid::new_v4()));
    let s = AppState {
        publisher: Default::default(),
        store: TaskStore::load(dir.join("tasks.json")).await.unwrap(),
        config: Arc::new(Config {
            data_dir: dir.clone(),
            ffmpeg_command: String::new(),
            ffprobe_command: String::new(),
            upload_max_bytes: 1,
        }),
    };
    let ed = Editor {
        cache: Cache::default(),
        writes: Default::default(),
        jobs: Default::default(),
        encoders: Arc::new(Semaphore::new(1)),
    };
    let mut first = Project::new(sample());
    save(&s, &ed, &first, None).await.unwrap();
    let mut other = first.clone();
    first.edit(&[Op::Split { clip: 1, at: 30 }], None).unwrap();
    other.edit(&[Op::Remove { clip: 1 }], None).unwrap();
    let (a, b) = tokio::join!(
        save(&s, &ed, &first, Some(1)),
        save(&s, &ed, &other, Some(1))
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let err = a.err().or(b.err()).unwrap();
    assert_eq!(Error(err).into_response().status(), StatusCode::CONFLICT);
    let saved = load(&s, first.id, Some(2)).await.unwrap();
    assert!(saved.timeline == first.timeline || saved.timeline == other.timeline);
    let stale = load(&s, first.id, Some(1)).await.unwrap_err();
    assert_eq!(Error(stale).into_response().status(), StatusCode::CONFLICT);

    // Simulate the source changing while the new project's assets are probed.
    let mut source = saved;
    source
        .version(
            VersionEdit::Save {
                name: "核对版".into(),
            },
            false,
        )
        .unwrap();
    save(&s, &ed, &source, Some(2)).await.unwrap();
    let copy = source.branch(2, None).unwrap();
    source
        .version(VersionEdit::Forget { revision: 2 }, false)
        .unwrap();
    save(&s, &ed, &source, Some(3)).await.unwrap();
    let conflict = save(&s, &ed, &copy, None).await.unwrap_err();
    assert_eq!(
        Error(conflict).into_response().status(),
        StatusCode::CONFLICT
    );
    assert!(!path(&s, copy.id).exists());
    fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn assemble_dialogue_in_user_order_with_replays_and_cross_cut_sync() {
    let mut t = timed();
    let media = t.clips[0].media;
    t=t.apply(&[
        op(json!({"op":"mark","clip":2,"at":5,"text":"镜头"})),
        op(json!({"op":"layer","item":{"start":20,"frames":90,"content":{"kind":"sound","media":media,"volume":50,"in_frame":3}}})),
        op(json!({"op":"layer","item":{"start":20,"frames":100,"locked":true,"content":{"kind":"text","text":"片名","x":50,"y":30,"size":70}}})),
        op(json!({"op":"layer","item":{"start":45,"frames":16,"content":{"kind":"text","text":"地名","x":20,"y":20,"size":65}}})),
    ]).unwrap();
    let original = t.clone();
    let mut p = Project::new(t);
    p.edit(
        &[op(json!({"op":"assemble","lines":[2,2,3,1],"ripple":true}))],
        None,
    )
    .unwrap();
    let q = &p.timeline;
    assert_eq!(q.total(), 117);
    assert_eq!(
        q.transcript()
            .iter()
            .map(|l| (l.start, l.end, l.text))
            .collect::<Vec<_>>(),
        [
            (0, 30, "跨镜头 第二行"),
            (30, 60, "跨镜头 第二行"),
            (60, 90, "暮色"),
            (90, 117, "晨风")
        ]
    );
    assert_eq!(
        q.clips.iter().map(|c| c.in_frame).collect::<Vec<_>>(),
        [45, 60, 45, 60, 90, 3]
    );
    assert_eq!(q.clips[3].markers[0].at, 5);
    assert_eq!(q.layers[4], original.layers[1]);
    assert_eq!(
        q.layers
            .iter()
            .map(|l| (l.start, l.frames))
            .collect::<Vec<_>>(),
        [
            (0, 30),
            (30, 30),
            (60, 20),
            (107, 10),
            (20, 100),
            (0, 16),
            (30, 16)
        ]
    );
    assert!(matches!(
        q.layers[1].content,
        Content::Sound { in_frame: 28, .. }
    ));
    p.edit(&[], Some("undo")).unwrap();
    assert_eq!(p.timeline, original);
}

#[test]
fn assemble_handles_never_double_short_gaps_or_leak_unselected_dialogue() {
    let t = timed();
    for (lines, padding) in [
        (vec![], 0),
        (vec![0], 0),
        (vec![4], 0),
        (vec![1], 61),
        (vec![1; 121], 0),
    ] {
        assert!(
            t.apply(&[Op::Assemble {
                speech: None,
                lines,
                padding,
                ripple: false
            }])
            .is_err()
        );
    }
    let q = t
        .apply(&[Op::Assemble {
            speech: None,
            lines: vec![2, 3],
            padding: 12,
            ripple: false,
        }])
        .unwrap();
    assert_eq!(q.total(), 87);
    assert_eq!(q.clips.len(), 2);
    assert_eq!(q.clips[0].in_frame, 33);
    let q = t
        .apply(&[Op::Assemble {
            speech: None,
            lines: vec![2],
            padding: 60,
            ripple: false,
        }])
        .unwrap();
    assert_eq!(q.total(), 60);
    assert_eq!(q.transcript().len(), 1);
    assert_eq!(q.transcript()[0].start, 15);
}

#[test]
fn split_and_join_transcript_across_shots_without_touching_media() {
    let t = timed()
        .apply(&[op(json!({"op":"edit_line","line":2,"text":"早🌅看海"}))])
        .unwrap();
    let split = |at, offset| Op::SplitLine {
        line: 2,
        at,
        offset,
    };
    for cmd in [
        split(45, 1),
        split(75, 1),
        split(60, 0),
        split(60, 4),
        Op::MergeLines { line: 3 },
    ] {
        assert!(t.apply(&[cmd]).is_err());
    }
    let q = t.apply(&[split(63, 2)]).unwrap();
    assert_eq!(q.transcript()[1].text, "早🌅");
    assert_eq!(q.transcript()[2].text, "看海");
    assert_eq!(q.transcript()[1].end, 63);
    assert_eq!(q.transcript()[2].start, 63);
    let u = q.apply(&[Op::MergeLines { line: 2 }]).unwrap();
    assert_eq!(u.transcript_srt(), t.transcript_srt());
    assert_eq!(u.clips.len(), 2);
    assert_eq!(u.total(), 120);
}

#[test]
fn branching_copies_only_the_selected_cut_and_preserves_its_origin() {
    let mut source = Project::new(timed());
    source.timeline.title = "海".repeat(120);
    let mut expected = source.timeline.clone();
    source
        .version(
            VersionEdit::Save {
                name: "片头".into(),
            },
            false,
        )
        .unwrap();
    source.edit(&[Op::Remove { clip: 1 }], None).unwrap();
    let before = serde_json::to_value(&source).unwrap();
    let copy = source.branch(1, None).unwrap();
    assert_ne!(copy.id, source.id);
    assert_eq!(copy.revision, 1);
    assert_eq!(copy.timeline.title.chars().count(), 120);
    assert!(copy.timeline.title.starts_with("片头 · 海"));
    expected.title.clone_from(&copy.timeline.title);
    assert_eq!(copy.timeline, expected);
    assert!(copy.versions.is_empty() && copy.undo.is_empty() && copy.redo.is_empty());
    assert_eq!(
        json!(copy.based_on),
        json!({"id":source.id,"revision":3,"version":1})
    );
    assert_eq!(
        source
            .branch(1, Some("  新片  ".into()))
            .unwrap()
            .timeline
            .title,
        "新片"
    );
    for invalid in ["".into(), " ".into(), "坏\n标题".into(), "海".repeat(121)] {
        assert!(source.branch(1, Some(invalid)).is_err());
    }
    assert!(source.branch(2, None).is_err());
    assert_eq!(serde_json::to_value(source).unwrap(), before);
}

#[test]
fn saved_versions_survive_history_and_restore_is_one_undo_step() {
    let mut p = Project::new(timed());
    let initial = p.timeline.clone();
    let save = || VersionEdit::Save {
        name: "  粗剪  ".into(),
    };
    p.edit(&[Op::Remove { clip: 1 }], None).unwrap();
    p.edit(&[], Some("undo")).unwrap();
    p.version(save(), false).unwrap();
    assert_eq!(p.versions[0].revision, 3);
    assert_eq!(p.versions[0].name, "粗剪");
    assert!(p.version(save(), false).is_err());
    assert!(
        p.version(VersionEdit::Restore { revision: 3 }, false)
            .is_err()
    );
    p.edit(&[], Some("redo")).unwrap();
    for i in 0..35 {
        p.edit(
            &[Op::Canvas {
                title: Some(format!("剪辑{i}")),
                aspect: None,
            }],
            None,
        )
        .unwrap();
    }
    let previous = p.timeline.clone();
    let mut p: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    p.version(VersionEdit::Restore { revision: 3 }, false)
        .unwrap();
    assert_eq!(p.timeline, initial);
    assert_eq!(p.undo.len(), HISTORY);
    p.edit(&[], Some("undo")).unwrap();
    assert_eq!(p.timeline, previous);
    p.version(VersionEdit::Forget { revision: 3 }, false)
        .unwrap();
    assert!(p.versions.is_empty());
    p.edit(&[], Some("redo")).unwrap();
    assert_eq!(p.timeline, initial);
}
