# 按改动找代码和测试

[开发入口](../../AGENTS.md) · [架构](ARCHITECTURE.md) · [时间线](EDITOR.md) · [交接](HANDOFF.md) · [运行环境](../DEVELOPMENT.md#验证)

先选一行，读对应测试里的断言，再沿入口追到状态写入处。表中 `studio/` 位于 `src/` 下，剪辑模块位于 `src/studio/editor/` 下。Rust 测试随源码组织，Python 测试在 `tests/` 下。用 `rg -n '关键字' src web tests` 跨端搜索，避免扫描素材和构建目录。

## 服务与客户端

| 要改什么 | 从哪追 | 先验证什么 |
| --- | --- | --- |
| 启动、端口、数据目录、旧配置 | [src/bin/frameflow.rs](../../src/bin/frameflow.rs) 的 `main` 和 `run` → [src/lib.rs](../../src/lib.rs) 的 `serve` → [src/config.rs](../../src/config.rs) | [entrypoint.py](../../tests/entrypoint.py) 验证无参数、`serve` 和目录优先级 |
| 任务字段、状态、等待、导出重试 | [src/models.rs](../../src/models.rs) 的 `output_summary` → [src/store.rs](../../src/store.rs) → [src/api.rs](../../src/api.rs) 的 `task_status`、`check_output`、`preview_video` → [src/client.rs](../../src/client.rs) 和 [web/app.js](../../web/app.js) | [src/workflow_tests.rs](../../src/workflow_tests.rs)、[agent_tasks.py](../../tests/agent_tasks.py) 核对原导出和后续转码，[mcp_session.py](../../tests/mcp_session.py) 核对旧服务回包 |
| CLI 参数、HTTP 序列化、错误 | [src/bin/frameflow.rs](../../src/bin/frameflow.rs) 的 `Command` / `Timeline` → [src/client.rs](../../src/client.rs)。下载和试剪比较另见 [src/client/download.rs](../../src/client/download.rs)、[src/client/trials.rs](../../src/client/trials.rs) | [entrypoint.py](../../tests/entrypoint.py)、[agent_tasks.py](../../tests/agent_tasks.py)、[agent_timeline.py](../../tests/agent_timeline.py) |
| MCP 参数、会话、取消、并发 | [src/bin/frameflow-mcp.rs](../../src/bin/frameflow-mcp.rs) 的 `tool_definitions`、`check_arguments`、`Session::call`、`call_tool` → [src/bin/frameflow-mcp/proposals.rs](../../src/bin/frameflow-mcp/proposals.rs)、[src/bin/frameflow-mcp/waits.rs](../../src/bin/frameflow-mcp/waits.rs) | [mcp_session.py](../../tests/mcp_session.py) 测模拟服务，[agent_timeline.py](../../tests/agent_timeline.py) 测真实本机工作台，[mcp_sdk.py](../../tests/mcp_sdk.py) 另需 Python MCP 包 |
| 剪片用的 Agent 指令 | [.agents/skills/frameflow/SKILL.md](../../.agents/skills/frameflow/SKILL.md) → [src/client.rs](../../src/client.rs) 的 `AGENT_SKILL` → CLI `agent-skill` 和 MCP `get_agent_skill` | 重建两个程序，[mcp_session.py](../../tests/mcp_session.py) 比对原文。示例在 [AGENT.md](../AGENT.md) |

## 选题和素材

新增外部来源前，先看 [providers/mod.rs](../../src/providers/mod.rs) 区分任务导入、在线素材和转码。热点榜单的来源单独在 `studio/trends/` 注册。

| 要改什么 | 从哪追 | 先验证什么 |
| --- | --- | --- |
| 热点来源、筛选、入榜时间 | [web/trends.js](../../web/trends.js) → [studio/trends/mod.rs](../../src/studio/trends/mod.rs) 的 `discover`、`compare_lists` → [studio/trends/sources.rs](../../src/studio/trends/sources.rs)、[studio/trends/topics.rs](../../src/studio/trends/topics.rs) | [studio/trends/tests.rs](../../src/studio/trends/tests.rs)、[trends.py](../../tests/trends.py)、[trends_ui.py](../../tests/trends_ui.py)。用离线快照，检查[缓存语义](../TRENDS.md) |
| 抖音作品检索、核验、页内预览 | [web/trends.js](../../web/trends.js) 的 `searchDouyin` → [trends/douyin.rs](../../src/studio/trends/douyin.rs) → [抖音分享页](../../src/providers/douyin.rs) 的 `MetadataClient`，客户端 `search-douyin`、`search_douyin_videos` | [trends.py](../../tests/trends.py)、[trends_ui.py](../../tests/trends_ui.py) 与模块单测。普通榜单只读已核验记录，注意核验时间与发布时间分开 |
| 导入、公开链接、拆镜、旋转、原声 | [web/app.js](../../web/app.js) → [src/api.rs](../../src/api.rs) 的 `import_media`、`resolve_link`、`start_analysis` → [src/providers/douyin.rs](../../src/providers/douyin.rs)、[src/analysis.rs](../../src/analysis.rs)、[src/audio.rs](../../src/audio.rs) | [analysis_revision.py](../../tests/analysis_revision.py)、[analysis_revision_ui.py](../../tests/analysis_revision_ui.py) 验证重新分析与双窗口冲突 |
| 素材检索、匹配、镜头方案、静音粗剪 | [web/materials.js](../../web/materials.js) → [src/api/materials.rs](../../src/api/materials.rs) → [src/materials.rs](../../src/materials.rs)、[src/providers/stock.rs](../../src/providers/stock.rs)、[src/montage.rs](../../src/montage.rs) | [analysis_revision.py](../../tests/analysis_revision.py)、[studio_smoke.py](../../tests/studio_smoke.py)、Rust `shot_plan_exports_a_separate_silent_cut`。见[来源与授权](../ONLINE_MATERIALS.md) |
| 分镜、模型配置、合成 | [web/studio.js](../../web/studio.js) → [studio/mod.rs](../../src/studio/mod.rs) 的 `plan`、`produce` → [studio/ai.rs](../../src/studio/ai.rs)、[studio/settings.rs](../../src/studio/settings.rs)、[studio/finish.rs](../../src/studio/finish.rs) | [studio_smoke.py](../../tests/studio_smoke.py)、[studio_ui.py](../../tests/studio_ui.py) 使用本机模拟模型 |
| 分镜草稿、参考片分析记录 | [web/drafts.js](../../web/drafts.js)、[web/studies.js](../../web/studies.js) → [studio/drafts.rs](../../src/studio/drafts.rs)、[studio/studies.rs](../../src/studio/studies.rs) | [studio_ui.py](../../tests/studio_ui.py)、[episodes.py](../../tests/episodes.py)。核对刷新与重新打开 |
| 视频 Skill、节奏与示例 | [web/skills.js](../../web/skills.js)、[web/rhythm.js](../../web/rhythm.js) → [studio/skills.rs](../../src/studio/skills.rs)、[studio/skills/measured.rs](../../src/studio/skills/measured.rs)、[studio/presets.json](../../src/studio/presets.json)、[studio/rhythm.rs](../../src/studio/rhythm.rs) | [skill_local_ui.py](../../tests/skill_local_ui.py)、[skill_exchange_ui.py](../../tests/skill_exchange_ui.py)、[skill_rhythm_ui.py](../../tests/skill_rhythm_ui.py)。见[创作流程](../CREATION.md) |
| 火柴人动画与海岸插画入库 | [web/materials.js](../../web/materials.js) 的 `installSkillMaterials`、CLI `skill-materials`、MCP `install_skill_materials` → [skills/packs.rs](../../src/studio/skills/packs.rs) → [Pending::bundled](../../src/materials.rs)。替换内置原件必须换素材编号，已有工程按编号引用原件 | [skill_materials.py](../../tests/skill_materials.py) 核对并发复用、中断恢复、原件保护和旧海岸接口。[skill_materials_ui.py](../../tests/skill_materials_ui.py) 核对[分镜、选材、动作标记和字幕成片](../CREATION.md#火柴人白板讲解) |
| 火柴人导演与两条制作路线 | [火柴人导演 Skill](../../.agents/skills/directing-stickman-videos/SKILL.md)、网页 [web/director/director.js](../../web/director/director.js) → [director/mod.rs](../../src/studio/editor/director/mod.rs)、[script.rs](../../src/studio/editor/director/script.rs)、[render.rs](../../src/studio/editor/director/render.rs)、客户端 `director` 和 MCP `stickman_director` | [director_cli.py](../../tests/director_cli.py) 覆盖目录、25 个画风、CLI 计划、提示词和模型配置缺失。 [director_ui.py](../../tests/director_ui.py) 覆盖 A/B 路线、样片、逐镜替换、成片、封面与时间线重连。接口约束见[火柴人导演](../CREATION.md#火柴人导演) |

## 时间线开发与交接

| 要改什么 | 从哪追 | 先验证什么 |
| --- | --- | --- |
| 建工程、编辑操作、撤销、命名版本 | [web/editor.js](../../web/editor.js) → [mod.rs](../../src/studio/editor/mod.rs) 的 `create` / `commit` → [seed.rs](../../src/studio/editor/seed.rs)、[timeline.rs](../../src/studio/editor/timeline.rs) | [tests.rs](../../src/studio/editor/tests.rs)、[editor_smoke.py](../../tests/editor_smoke.py)、[editor_ui.py](../../tests/editor_ui.py) |
| 字幕、口播压缩、必留、分组 | [captions.rs](../../src/studio/editor/captions.rs)、[dialogue.rs](../../src/studio/editor/dialogue.rs)、[grouping.rs](../../src/studio/editor/grouping.rs) | [editor_story.py](../../tests/editor_story.py)、[editor_story_ui.py](../../tests/editor_story_ui.py)、[editor_groups.py](../../tests/editor_groups.py)、[editor_groups_ui.py](../../tests/editor_groups_ui.py) |
| 剪词、逐词高亮、批量清理 | [web/editor-phrase.js](../../web/editor-phrase.js)、[web/editor-cleanup.js](../../web/editor-cleanup.js) → [phrase.rs](../../src/studio/editor/phrase.rs)、[cleanup.rs](../../src/studio/editor/cleanup.rs) | [editor_phrase.py](../../tests/editor_phrase.py)、[editor_highlights.py](../../tests/editor_highlights.py)、[editor_cleanup.py](../../tests/editor_cleanup.py)。交互看 [editor_phrase_ui.py](../../tests/editor_phrase_ui.py)、[editor_highlights_ui.py](../../tests/editor_highlights_ui.py)、[editor_cleanup_ui.py](../../tests/editor_cleanup_ui.py) |
| 录音、本机识别、节拍 | [web/editor-voice.js](../../web/editor-voice.js)、[speech.rs](../../src/studio/editor/speech.rs) 的 `subtitles`、[accents.rs](../../src/studio/editor/accents.rs) | `cargo test --locked --lib studio::editor::speech` 离线检查时间码、引号和坏行。[editor_precision.py](../../tests/editor_precision.py) 验证节拍，[editor_speech.py](../../tests/editor_speech.py) 另需模型和样片 |
| [导入旁白和配乐](../TIMELINE.md#导入旁白和配乐) | CLI `import-audio`、MCP `import_audio` → [src/client/audio.rs](../../src/client/audio.rs) → [studio/mod.rs](../../src/studio/mod.rs) 的 `narration` / `music` → [mod.rs](../../src/studio/editor/mod.rs) 的 `source` 和 [media.rs](../../src/studio/editor/media.rs) 的探测缓存 | [agent_timeline.py](../../tests/agent_timeline.py) 核对时长、参数类型、试剪和混音，[mcp_session.py](../../tests/mcp_session.py) 检查旧服务与异常回包 |
| 试剪、保存方案、两版对比 | [assistant.rs](../../src/studio/editor/assistant.rs) → [trials.rs](../../src/studio/editor/trials.rs)、[trials/comparison.rs](../../src/studio/editor/trials/comparison.rs) | [editor_trials.py](../../tests/editor_trials.py)、[editor_trials_ui.py](../../tests/editor_trials_ui.py)、[agent_timeline.py](../../tests/agent_timeline.py) |
| 批注、查旧版、抽帧 | [web/editor-reviews.js](../../web/editor-reviews.js) → [reviews.rs](../../src/studio/editor/reviews.rs)、[inspection.rs](../../src/studio/editor/inspection.rs) | [editor_review_flow.py](../../tests/editor_review_flow.py)、[editor_reviews_ui.py](../../tests/editor_reviews_ui.py)。核对过期、隐私和[跨剪口定位](../MOTIONHARNESS.md) |
| 画面、音轨、变速、联动、叠画 | [web/editor-live.js](../../web/editor-live.js) → [precision.rs](../../src/studio/editor/precision.rs)、[motion.rs](../../src/studio/editor/motion.rs)、[broll.rs](../../src/studio/editor/broll.rs) → [media.rs](../../src/studio/editor/media.rs)、[render.rs](../../src/studio/editor/render.rs) | [editor_precision.py](../../tests/editor_precision.py)、[editor_motion.py](../../tests/editor_motion.py)、[editor_cutaways.py](../../tests/editor_cutaways.py) 验证成片，[editor_precision_ui.py](../../tests/editor_precision_ui.py)、[editor_motion_ui.py](../../tests/editor_motion_ui.py) 验证交互 |
| [做下一期](../EPISODES.md)、常用起点、摘录 | [web/episodes.js](../../web/episodes.js)、[web/reuse.js](../../web/reuse.js) → [episode.rs](../../src/studio/editor/episode.rs)、[episode/starts.rs](../../src/studio/editor/episode/starts.rs)、[excerpts.rs](../../src/studio/editor/excerpts.rs) | [episodes.py](../../tests/episodes.py)、[episodes_ui.py](../../tests/episodes_ui.py)。独立试用包看 [episode_workshop.py](../../tests/episode_workshop.py) |
| 成片交接与附源素材 ZIP | [handoff.rs](../../src/studio/editor/handoff.rs) 的 `selected_response` → [web/editor.js](../../web/editor.js)、[src/client/download.rs](../../src/client/download.rs) 的 `save_handoff` 与 `validate_archive` | [editor_groups.py](../../tests/editor_groups.py) 验证空库重连，[episodes.py](../../tests/episodes.py) 和 [episodes_ui.py](../../tests/episodes_ui.py) 核对快照、任务与源素材范围，[agent_tasks.py](../../tests/agent_tasks.py) 验证交付，[mcp_session.py](../../tests/mcp_session.py) 模拟旧服务、损坏文件与混版 ZIP |
| 可编辑工程包、跨库重连 | [web/editor.js](../../web/editor.js) 的 `inspectPack` → [portable/package.rs](../../src/studio/editor/portable/package.rs) 的 `PackInventory` 和 `pack`、[portable.rs](../../src/studio/editor/portable.rs)、[src/client/download.rs](../../src/client/download.rs) | [editor_package.py](../../tests/editor_package.py) 验证预检、损坏回滚、重连后的音画，[editor_package_ui.py](../../tests/editor_package_ui.py) 验证换版或预检失败时清除旧清单、下载时核对版本 |

## 打包、分发与构建

| 要改什么 | 从哪追 | 先验证什么 |
| --- | --- | --- |
| 普通任务转码、封面、本地发布包 | [web/covers.js](../../web/covers.js) → [src/api.rs](../../src/api.rs) 的 `start_render`、`update_covers`、`publish_task` → [src/providers/ffmpeg.rs](../../src/providers/ffmpeg.rs)、[src/covers.rs](../../src/covers.rs)、[src/publish.rs](../../src/publish.rs) | Rust `covers_and_latest_copy_survive_local_export`、[studio_smoke.py](../../tests/studio_smoke.py) |
| 账号、分发队列、回执 | [web/distribution.js](../../web/distribution.js) → [studio/distribution/mod.rs](../../src/studio/distribution/mod.rs)、[studio/distribution/accounts.rs](../../src/studio/distribution/accounts.rs) → [studio/distribution/sites.rs](../../src/studio/distribution/sites.rs)、[studio/distribution/browser.rs](../../src/studio/distribution/browser.rs)、[studio/distribution/driver.rs](../../src/studio/distribution/driver.rs)、[studio/distribution/form.js](../../src/studio/distribution/form.js) | [distribution_ui.py](../../tests/distribution_ui.py)、[studio/distribution/tests.rs](../../src/studio/distribution/tests.rs) 的 `isolated_browser` 用[本机模拟页](../../tests/creator_fixture.html)。见[分发边界](../DISTRIBUTION.md) |
| 页面布局、主题、窄屏显示 | [web/app.css](../../web/app.css) 定义全局变量和外壳，按 [index.html](../../web/index.html) 顺序再加载 [studio.css](../../web/studio.css)、[editor.css](../../web/editor.css)、[trends.css](../../web/trends.css) | 检查样式是否影响其他面板。按受影响页面选择 `*_ui.py`，同时检查窄屏和桌面 |
| 新网页资源、发布包漏文件 | [web/index.html](../../web/index.html) → 对应模块的 `routes` 或 `assets` → [.github/workflows/ci.yml](../../.github/workflows/ci.yml)、[.github/workflows/release.yml](../../.github/workflows/release.yml) | `node --check` 检查 JS，再重建、请求资源并跑对应页面用例。压缩包需在解压目录另测 |
| 开发文档与测试索引 | [AGENTS.md](../../AGENTS.md) → 本目录。新增专题页要能从入口到达，CI 新增 Python 测试时补上对应的任务行 | 单独运行 `python tests/agent_context.py`，见 [agent_context.py](../../tests/agent_context.py)。也会检查各份 `.agents/skills/*/SKILL.md` 的本地链接，不需要构建程序 |
| 创作者调研与试剪包 | [复现命令](../research/2026-12-30/evidence.md#5-复现命令) → [audit.py](../research/2026-12-30/audit.py) | 默认只查仓库内记录和链接。另有试剪包时用 `--kit` 校验附件 |

## 怎么跑表里的测试

从[开发入口](../../AGENTS.md)构建两个程序并设置 `$server` 后，用表内文件名替换示例。业务测试脚本直接执行，首个参数是 **frameflow 可执行文件**。客户端用例会在旁边找 `frameflow-mcp`。Rust 过滤后看实际执行数，`0 passed` 可能是过滤词不匹配。

```powershell
cargo test --locked --lib studio::editor::reviews
python tests/editor_review_flow.py $server
$env:FRAMEFLOW_BROWSER = "msedge"
python tests/editor_reviews_ui.py $server
```

- 媒体验证需要 FFmpeg、FFprobe 和相应用例的 Python 包。`*_ui.py` 使用 Playwright。`editor_speech.py` 另需 [FFmpeg 的 whisper 滤镜](../TIMELINE.md#可选的离线语音识别)、多语种 GGML 模型和至少两句普通话的视频。`episode_workshop.py` 另需解压的试用包和**尚不存在**的输出目录。依赖及 Rust 忽略测试见[验证指南](../DEVELOPMENT.md#验证)。
- 复用 [editor_smoke.py](../../tests/editor_smoke.py) 的 `server`、`fixtures`、`check`、`color_at`，分别隔离服务、生成素材、解码检查和取样像素。修改导出时按实际影响检查帧数、画幅、音频或像素。涉及界面时另测保存、刷新和重新打开。
- CI 在 Windows 与 Linux 上运行的集合有差异。核对工作流中的操作系统条件，单次本机测试只能证明该用例和环境。
