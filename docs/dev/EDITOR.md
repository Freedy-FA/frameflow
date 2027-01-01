# 改时间线时怎样保住已有剪法

[开发入口](../../AGENTS.md) · [按功能选回归测试](MAP.md#时间线开发与交接) · [用户操作与接口](../TIMELINE.md) · [任务存储和导出重试](ARCHITECTURE.md#写入与恢复)

本页 Rust 文件均在 `src/studio/editor/` 下。先读 [mod.rs](../../src/studio/editor/mod.rs) 的 `routes`，再按下面的处理函数找实现。路由后缀以 `/api/studio/timelines/{id}` 为起点。

## 读取、试剪和写入的边界

| 请求 | 入口与状态变化 |
| --- | --- |
| `GET` 工程 | `open` → `load` 核验 ID、时间线与可选 `revision`。小范围读取走 `inspection.rs`，完整视图还会解析媒体。查命名版本时用当前 `revision` 固定工程，用 `saved_revision` 选历史剪法 |
| `POST /suggest` | `suggest` 先重放 `prior`，用草稿中的行号生成操作，再从原版重放完整操作并检查媒体和工程版本。返回的 `ops` 已含前序操作，不要重复拼接 |
| `POST /inspect`、`/preview` 或 `/mix` | `inspection::proposed` 在副本应用操作，`render_file` 按指定版本合成。返回视频、混音或抽帧前再核对工程版本。选命名版本时不要混用试剪或批注。[并发预览用例](../../tests/agent_timeline.py) 在创建合成目录后从另一个客户端保存工程 |
| `POST` 工程 | `commit` → `Project::edit` 或 `Project::version` → 媒体校验。`dry_run` 返回基准版本和预期内容。正式提交才调用 `save`，同一批操作只占一次撤销 |
| `POST /reviews` | `reviews::write` 单独写批注。成功写入后工程版本递增，批注不进入剪辑撤销栈。预检不落盘 |
| `POST /export` | `export` → `start_export` 用已保存的剪法创建带 `Snapshot` 的新视频任务。改画幅只改变导出副本，任务等待和冲突处理见[架构](ARCHITECTURE.md#写入与恢复) |

[保存逻辑](../../src/studio/editor/mod.rs)在媒体探测、试剪和渲染之外持有短时写锁，写文件前在锁内重查旧版本，再用临时文件替换。若另一个窗口已经写入，返回冲突，重新读取并复核操作。只更新请求里的版本号会让旧行号作用在新内容上。

### 批注编号和时间线分组

`load` 调用 `reviews::prepare_numbers`，在内存中按原存储顺序补齐旧批注的 `number`。工程的 `review_sequence` 记录已分配的最大编号。即使删光批注也要保留它，新工程和另存副本则从零开始计数。`review_number` 仅用于查询，写入已有批注依旧校验 UUID、批注要求版本和工程版本。

[layoutReviewPins](../../web/editor-reviews.js) 按轨道实际宽度排列编号，点击合并标签时传递组成它的全部 UUID。缩放只影响分组，保留原始区间和处理状态。浏览器测试应在点击后等批注列表挂载，再核对组内编号，避免把请求中的空列表当成最终结果。

## 一个改动范例

假设要改“粘贴运镜后，适配整段”的行为。先跑下面的检索，从同一操作串起 UI、Rust、MCP 和测试。

```sh
rg -n 'PasteKeys|paste_keys|paste-keys|pasted_keys_schema' src web tests
```

1. 在 [web/editor.js](../../web/editor.js) 查 `action`、`reviewCut`、`change`。网页保存选择、播放头和预览状态，发送 `op: "paste_keys"` 后采用服务返回的工程。提交后检查旧预览、选区和待用建议是否失效，异步回包不能覆盖后来打开的工程。
2. 在 [timeline.rs](../../src/studio/editor/timeline.rs) 看 `Op::PasteKeys` 和 `Timeline::change`，再到 [precision.rs](../../src/studio/editor/precision.rs) 的 `Clip::paste_keys`。`apply_observed` 在副本上逐项修改和验证，任一项失败整批不写入。最后还要检查结果确实改变。
3. 调整操作含义时检查 [assistant.rs](../../src/studio/editor/assistant.rs) 的本机建议、[trials/comparison.rs](../../src/studio/editor/trials/comparison.rs) 的台词来源追踪和 [src/bin/frameflow-mcp.rs](../../src/bin/frameflow-mcp.rs) 的操作枚举与 `pasted_keys_schema`。CLI 也能直接读操作文件。改字段时核对旧试剪能否重放。
4. 从 [tests.rs](../../src/studio/editor/tests.rs) 的边界用例起步，跑 [editor_motion.py](../../tests/editor_motion.py) 核对建议与实际像素，[editor_review_flow.py](../../tests/editor_review_flow.py) 核对 CLI/MCP，[editor_reviews_ui.py](../../tests/editor_reviews_ui.py) 核对复制、预览、应用和撤销。复现脚本与执行方式见[任务索引](MAP.md#怎么跑表里的测试)。

## 时间与位置

- `Timeline::total` 为主轨片段帧数之和。30 fps 下第一个 2 秒片段占 `[0, 60)`。第 59 帧属于第一段，第 60 帧是第二段片内第 0 帧。`idx` 将外部从 1 起的编号转成数组下标。不要把片内偏移、工程绝对帧、素材入点和秒混用。
- 变速时沿用 `Clip::source_span` 的舍入。批量剪除和重排看 `precision.rs` 的 `retained`、`remap` 和 `timeline.rs` 的 `Clip::slice`，按原区间一次投影。`ripple` 关闭时保留附加轨位置，开启时保留锁定层。跨剪口需核对字幕分组、词时间、关键帧、标记和独立原声是否仍同步。
- [web/editor-live.js](../../web/editor-live.js) 的实时监看与 [render.rs](../../src/studio/editor/render.rs) 的 FFmpeg 合成要分别检查。`render_file` 区分完整预览、混音和取样。抽帧按最后一个请求帧限制合成长度，运镜和转场仍按原剪法计时。用 `sample_frames: [59, 60]` 检查剪口两侧的像素和 `frame_context`。

## 哪些信息可以跨版本或跨库

| 对象 | 范围和恢复方法 |
| --- | --- |
| MCP 的 `proposal_id` | [会话缓存](../../src/bin/frameflow-mcp/proposals.rs)保存已核对的操作，绑定工程和基准版本。会话重启或淘汰后不能复用。预检 SRT 后用同一引用提交，避免重新读取已变化的文件 |
| 试剪方案 | [trials.rs](../../src/studio/editor/trials.rs)独立保存原输入、操作和提示词轮次。`compatible` 比较基础时间线与当前时间线。换会话读取兼容方案后使用新引用和当前版本。不能只凭版本号相近判断 |
| 命名版本 | `SavedCut` 保存时间线。`Project::branch` 从旧版新建工程并保留来源，共用媒体，私有批注和撤销历史留在原工程。做下一期还要核对 `episode.rs` 的复用字段，避免带入旧文案 |
| 批注 | [reviews.rs](../../src/studio/editor/reviews.rs)用工程内短编号定位，写已有批注带 UUID、`request_version` 与工程 `revision`。画布区域用千分比。`stale` 和 `source_matches` 只核对画幅与原片区间，不能证明字幕、叠画或构图一致。保留全部候选，重新看画面后再确认 |
| 成片交接 | [handoff.rs](../../src/studio/editor/handoff.rs)按导出任务的快照生成文件，后续改工程不能改变旧交接。普通交接默认不含源媒体。附源素材可能包含未剪入内容、原声和隐藏层 |
| 可编辑工程包 | [portable/package.rs](../../src/studio/editor/portable/package.rs)按当前或命名版本选取完整源文件。网页先预检素材范围，再按所选版本下载。`timeline relink --dry-run` 由客户端调用 `inspect_project_archive` 离线验包。实际重连时 [portable.rs](../../src/studio/editor/portable.rs) 校验条目、快照和媒体，再映射新 ID、保存新工程。用 [editor_package.py](../../tests/editor_package.py) 和 [editor_package_ui.py](../../tests/editor_package_ui.py) 验证换库、失败回滚和隐私 |
