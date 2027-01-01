// Shared by the shot picker, storyboard and timeline. Installing a pack
// never assigns a shot or creates a project on the server.
function installSkillMaterials(pack) {
  return api("/api/studio/skills/materials", {
    method:"POST", headers:{"X-Frameflow":"studio","Content-Type":"application/json"},
    body:JSON.stringify({pack})
  });
}

function montageInfo(task) {
  if (!task.montage) return "";
  const { clips, aspect } = task.montage;
  return `<details class="shot-details"><summary>静音粗剪 · ${clips.length} 个镜头 · ${({vertical:"9:16", landscape:"16:9", square:"1:1"})[aspect]} · 查看素材来源</summary>
    <ol>${clips.map(c => `<li>${c.start_seconds.toFixed(2)}–${c.end_seconds.toFixed(2)} 秒 · ${escapeHtml(c.name)} · 入点 ${c.in_seconds.toFixed(2)} 秒
      ${creditLine(c)}</li>`).join("")}</ol></details>`;
}

function creditLine(item) {
  const link = item.source_url && /^https:\/\//.test(item.source_url)
    ? `<a href="${escapeHtml(item.source_url)}" target="_blank" rel="noreferrer">核对来源 ↗</a>` : "";
  const credit = link ? item.credit.replace(/ https:\/\/\S+$/, "") : item.credit;
  return `<span class="credit-line" title="${escapeHtml(item.credit)}">${escapeHtml(credit || "本地素材")} ${link}</span>`;
}

async function openMaterials(initial, onSave, onCreate) {
  const dialog = document.querySelector("#material-editor");
  if (dialog.open) return;
  const $ = selector => dialog.querySelector(selector);
  const shots = initial.analysis.shots;
  let task = initial;
  let choices = shots.map((shot,i) => ({ index: shot.index, keyword: "", material_id: null, in_seconds: 0, ...task.shot_plan?.[i] }));
  const library = await api("/api/materials");
  const items = new Map(library.items.map(m => [m.id,m]));
  let animationPack = null;
  if (dialog.open) return;
  let current = 0, tab = "library", dirty = false, busy = false, hits = [], searched = false;
  const results = $("#material-results");
  const keyword = $("#shot-keyword");
  const source = $("#stock-source");
  const rights = $("#material-rights");
  const format = $("#cut-aspect");
  const editorBase = `/api/tasks/${encodeURIComponent(task.id)}`;
  const post = (path, data) => api(path, {method:"POST", headers:{"Content-Type":"application/json"}, body:JSON.stringify(data)});
  const choice = () => choices[current];
  const shot = () => shots[current];
  const selected = () => items.get(choice().material_id);
  const frame = s => `${editorBase}/shots/${s.index}/frame?v=${encodeURIComponent(initial.updated_at)}`;
  const enough = item => item.duration_seconds == null || item.duration_seconds + 0.0005 >= shot().duration_seconds;
  const missing = c => !items.has(c.material_id);
  const time = seconds => `${Number(seconds.toFixed(3))} 秒`;
  const thumb = item => `/api/materials/${item.id}/thumb`;
  const status = (text, error = false) => {
    $("#material-status").textContent = text;
    $("#material-status").classList.toggle("is-error",error);
  };
  function updateProgress() {
    const filled = choices.filter(c => !missing(c)).length;
    $("#assigned-count").textContent = `已配 ${filled} / ${shots.length}`;
    $("#assigned-progress").value = filled / shots.length;
    $('[data-do="create"]').disabled = filled < shots.length;
    $('[data-do="match"]').disabled = filled === shots.length || !items.size;
    $('[data-do="next"]').disabled = filled === shots.length;
    $('[data-do="save"]').textContent = dirty ? "保存方案 *" : "保存方案";
  }
  function change(message = "方案尚未保存。") {
    dirty = true;
    updateProgress();
    status(message);
  }
  function rail() {
    $("#rail-list").innerHTML = shots.map((s, i) => {
      const c = choices[i], item = items.get(c.material_id);
      return `<button data-shot="${i}" aria-current="${current === i}" class="${item ? "has-item" : ""}">
        <img loading="lazy" src="${frame(s)}" alt="">
        <span><b>${String(s.index).padStart(2,"0")} · ${time(s.duration_seconds)}</b><small>${item ? "✓ " + escapeHtml(item.name) : "待配素材"}</small></span>
      </button>`;
    }).join("");
    updateProgress();
  }
  function compare() {
    const item = selected(), s = shot();
    const media = !item ? '<span>从下方选择替代素材</span>' : item.duration_seconds
      ? `<video controls muted playsinline preload="metadata" poster="${thumb(item)}" src="/api/materials/${item.id}/preview" aria-label="预览素材"></video>`
      : `<img src="${thumb(item)}" alt="已选图片">`;
    $("#compare-shots").innerHTML = `<figure><figcaption>参考镜头 ${s.index} · ${s.start_seconds.toFixed(2)}–${s.end_seconds.toFixed(2)} 秒</figcaption>
      <div><img alt="参考关键帧" src="${frame(s)}"></div></figure>
      <figure><figcaption>替代画面 · ${escapeHtml(item?.name || "需 " + time(s.duration_seconds))}</figcaption><div>${media}</div></figure>`;
    const tools = $("#choice-tools");
    tools.innerHTML = item ? `${item.duration_seconds ? `
      <label>入点 <input aria-label="素材入点秒数" type="number" step="0.001" min="0" max="${Math.max(0,item.duration_seconds - s.duration_seconds).toFixed(3)}" value="${choice().in_seconds.toFixed(3)}"> 秒</label>
      <button class="text-button" data-do="mark">用播放位置</button>` : "图片铺满本镜头"}
      <span class="subtle">取 ${time(s.duration_seconds)}</span>
      <button class="text-button" data-do="clear">移除选择</button>` : "仅沿用剪辑节奏。粗剪不包含参考视频的画面、声音或封面。";
    const video = $("#compare-shots video");
    if (video) {
      const end = () => choice().in_seconds + shot().duration_seconds;
      video.onloadedmetadata = () => { video.currentTime = choice().in_seconds; };
      video.onplay = () => {
        if (video.currentTime >= end() - 0.02 || video.currentTime < choice().in_seconds) video.currentTime = choice().in_seconds;
      };
      video.ontimeupdate = () => { if (!video.paused && video.currentTime >= end()) video.pause(); };
      video.onerror = () => { if (video.isConnected) status("浏览器不支持此格式的播放，可使用缩略图核对，粗剪由 FFmpeg 解码。"); };
      tools.querySelector("input").onchange = e => mark(e.target.valueAsNumber);
    }
  }
  function mark(at) {
    const input = $("#choice-tools input");
    if (!Number.isFinite(at) || at < 0 || at > Number(input.max) + 0.00001) {
      input.value = choice().in_seconds.toFixed(3);
      return status(`入点范围为 0 到 ${input.max} 秒，请给镜头留足时长。`,true);
    }
    choice().in_seconds = Number(at.toFixed(3));
    input.value = at.toFixed(3);
    $("#compare-shots video").currentTime = choice().in_seconds;
    change();
  }
  function candidates() {
    const local = tab === "library";
    const online = tab === "stock";
    const pexels = source.value === "pexels";
    $('[data-tab="library"]').textContent = `素材库 · ${items.size}`;
    dialog.querySelectorAll("[data-tab]").forEach(b => b.setAttribute("aria-pressed",String(b.dataset.tab === tab)));
    $("#material-upload").hidden = local || online;
    $("#material-search").hidden = !(local || online);
    source.hidden = !online;
    const animations = $('[data-do="stickman"]');
    animations.hidden = !local;
    animations.textContent = animationPack ? "← 返回素材库" : "＋ 火柴人动画";
    animations.title = animationPack ? "恢复当前关键词筛选" : "把 6 段内置动画加入素材库，保留当前镜头选择";
    $('[data-do="search"]').hidden = !online;
    results.hidden = !(local || online);
    const guide = $("#material-guide");
    guide.hidden = !local && !online;
    if (guide.hidden) return;
    const query = keyword.value.trim().toLowerCase();
    if (animationPack) {
      guide.textContent = "正在预览 6 段火柴人动画。已保留本镜头的关键词和选材，返回素材库或编辑关键词可恢复筛选。";
    } else if (local) {
      guide.textContent = "关键词按文件名筛选并随镜头保存。自动匹配参考色彩、画幅和时长，不识别物体。";
    } else {
      guide.innerHTML = pexels && !library.pexels
        ? `配置 PEXELS_API_KEY 并重启后可站内搜索。也可 <a href="https://www.pexels.com/search/videos/${encodeURIComponent(query)}/" target="_blank" rel="noreferrer">前往 Pexels ↗</a> 下载后导入。`
        : `搜索仅发送关键词，建议使用英文。导入前请核对署名、修改与使用要求。 ${pexels ? '<a href="https://www.pexels.com/" target="_blank" rel="noreferrer">Videos by Pexels ↗</a>' : '<a href="https://commons.wikimedia.org/" target="_blank" rel="noreferrer">Wikimedia Commons ↗</a>'}`;
    }
    $('[data-do="search"]').disabled = pexels && !library.pexels;
    // Preview in story order even when this shot has a saved search term.
    const list = animationPack ? [...animationPack.values()] :
      local ? [...items.values()].filter(m => m.id === choice().material_id || m.name.toLowerCase().includes(query)) : hits;
    if (animationPack && selected() && !animationPack.has(choice().material_id)) list.unshift(selected());
    if (!list.length) {
      const text = local ? items.size ? "没有同名素材，试试清空关键词或在线查找。" : "还没有素材。批量导入自己的视频和图片，或在线找素材。"
        : searched ? "没有可用结果，试试英文关键词或切换图片与视频。" : "输入本镜头需要的画面，例如 waterfalls，点击搜索。";
      results.innerHTML = `<div class="material-empty">${text}</div>`;
      return;
    }
    const used = new Set(choices.map(c => c.material_id));
    if (!animationPack) list.sort((a,b) => Number(b.id === choice().material_id) - Number(a.id === choice().material_id) || Number(enough(b)) - Number(enough(a)));
    results.innerHTML = list.map(m => {
      const picked = choice().material_id === m.id;
      const label = !enough(m) ? "时长不足" : picked ? "✓ 已选" : !local ? "导入并选用" : used.has(m.id) ? "再次选用" : "选用";
      const specs = `${m.width}×${m.height} · ${m.duration_seconds ? time(m.duration_seconds) : "图片"}`;
      return `<article class="material-card ${picked ? "picked" : ""}">
        ${animationPack?.has(m.id)
          ? `<video controls muted playsinline preload="none" poster="${thumb(m)}" src="/api/materials/${m.id}/preview" aria-label="预览${escapeHtml(m.name)}"></video>`
          : `<img loading="lazy" referrerpolicy="no-referrer" src="${escapeHtml(local ? thumb(m) : m.thumbnail)}" alt="${escapeHtml(m.name)}">`}
        <b title="${escapeHtml(m.name)}">${escapeHtml(m.name)}</b>
        <small>${specs}${m.bytes ? " · " + (m.bytes / 1048576).toFixed(1) + " MiB" : ""}</small>
        ${creditLine(m)}
        <button class="mini-button" data-do="${local ? "select" : "download"}" data-id="${m.id}" ${!enough(m) || picked ? "disabled" : ""}>${label}</button></article>`;
    }).join("");
  }
  function show() {
    keyword.value = choice().keyword;
    rail();
    compare();
    candidates();
  }
  function go(index) {
    animationPack = null;
    current = index;
    hits = [];
    searched = false;
    show();
    $(".material-main").scrollTop = 0;
    $('[aria-current="true"]').scrollIntoView({block:"nearest",inline:"nearest"});
    status(dirty ? "方案尚未保存。" : "按参考时长居中裁切，生成独立任务。");
  }
  function select(item) {
    choice().material_id = item?.id || null;
    choice().in_seconds = 0;
    change(item ? "已选用，可调整入点或切换到下个镜头。" : "已移除选择，素材仍保留在库中。");
    show();
    $(".material-main").scrollTop = 0;
  }
  async function run(label, fn) {
    if (busy) return;
    busy = true;
    $(".material-layout").inert = true;
    $("footer").querySelectorAll("button, input, select").forEach(b => b.disabled = true);
    status(label);
    try { await fn(); }
    catch (error) { status(error.message,true); }
    finally {
      busy = false;
      $(".material-layout").inert = false;
      $("footer").querySelectorAll("button, input, select").forEach(b => b.disabled = false);
      updateProgress();
    }
  }
  function checkRights() {
    if (rights.checked) return true;
    status("请先核对素材来源和许可，并勾选下方确认框。",true);
    rights.focus();
    return false;
  }
  function plan() {
    return {expected_updated_at:task.updated_at, choices};
  }
  async function save() {
    task = await post(editorBase + "/shot-plan", plan());
    choices = task.shot_plan.map(c => ({...c}));
    dirty = false;
    onSave(task);
    status("方案已保存在参考任务中。");
  }
  function exportList() {
    const rows = shots.map((s,i) => {
      const c = choices[i], m = items.get(c.material_id);
      return {...s, ...c, name:m?.name || null, credit:m?.credit || null, source_url:m?.source_url || null};
    });
    const url = URL.createObjectURL(new Blob([JSON.stringify({title:task.title,reference_id:task.id,shots:rows},null,2)], {type:"application/json"}));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = `shot-plan-${task.id.slice(0,8)}.json`;
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url),1000);
  }
  function close() {
    if (busy || (dirty && !confirm("放弃本次未保存的镜头方案？已导入的素材仍会留在素材库中。"))) return;
    dialog.close();
  }
  dialog.oncancel = event => { event.preventDefault(); close(); };
  dialog.onclose = () => {
    $("#compare-shots").replaceChildren();
    $("#rail-list").replaceChildren();
    results.replaceChildren();
    dialog.onclick = dialog.oncancel = dialog.onclose = keyword.oninput = keyword.onkeydown = source.onchange = $("#material-files").onclick = $("#material-files").onchange = null;
  };
  source.onchange = () => { hits = []; searched = false; candidates(); };
  keyword.oninput = () => {
    animationPack = null;
    choice().keyword = keyword.value;
    change();
    source.onchange();
  };
  keyword.onkeydown = event => {
    if (event.key === "Enter" && !event.isComposing && tab === "stock") $('[data-do="search"]').click();
  };
  $("#material-files").onclick = event => { if (!checkRights()) event.preventDefault(); };
  $("#material-files").onchange = event => {
    const files = [...event.target.files];
    event.target.value = "";
    if (!files.length || !checkRights()) return;
    run("正在导入素材…", async () => {
      const errors = [];
      for (const [i,file] of files.entries()) {
        status(`正在导入 ${i+1} / ${files.length} · ${file.name}`);
        const form = new FormData();
        form.append("rights_confirmed","true");
        form.append("credit",$("#material-credit").value);
        form.append("file",file);
        try {
          const item = await api("/api/materials",{method:"POST",body:form});
          items.set(item.id,item);
          if (files.length === 1 && missing(choice()) && enough(item)) select(item);
        } catch(error) { errors.push(file.name + " · " + error.message); }
      }
      const count = files.length - errors.length;
      if (count) {
        tab = "library";
        $("#material-credit").value = "";
      }
      show();
      status(`已导入 ${count} / ${files.length} 项。` + (errors.length ? errors[0] : "可以逐个选用或自动匹配。"), !!errors.length);
    });
  };
  dialog.onclick = event => {
    const button = event.target.closest("button");
    if (!button || busy) return;
    const {tab:nextTab,shot:index,do:action,id} = button.dataset;
    if (nextTab) { animationPack = null; tab = nextTab; candidates(); return; }
    if (index != null) return go(Number(index));
    if (action === "close") return close();
    if (action === "export") return exportList();
    if (action === "next") {
      const next = choices.findIndex((c,i) => i > current && missing(c));
      return go(next < 0 ? choices.findIndex(missing) : next);
    }
    if (action === "mark") return mark($("#compare-shots video").currentTime);
    if (action === "clear") return select(null);
    if (action === "stickman" && animationPack) {
      animationPack = null;
      candidates();
      return status("已返回素材库，动画可按「火柴人」搜索。");
    }
    if (action === "stickman") return run("正在载入火柴人动画…", async () => {
      const pack = await installSkillMaterials("stickman");
      animationPack = new Map(pack.items.map(m => [m.id,m]));
      for (const item of pack.items) items.set(item.id, item);
      candidates();
      status(`火柴人动画已入库 · ${pack.items.length} 段。当前选材已保留。`);
    });
    if (action === "select") return select(items.get(id));
    if (action === "match") return run("正在比较画面和可用时长…",async () => {
      const before = choices.filter(missing).length;
      choices = await post(editorBase + "/match-materials",plan());
      const after = choices.filter(missing).length;
      show();
      if (before > after) change(`新增 ${before-after} 个匹配，剩余 ${after} 个空镜头。请核对并保存。`);
      else status("没有合适的空闲素材。请检查关键词、时长或导入更多素材。");
    });
    if (action === "search") {
      if (!keyword.value.trim()) { keyword.focus(); return status("请先输入当前镜头的画面关键词。",true); }
      return run("正在搜索…", async () => {
        hits = await post("/api/stock/search",{source:source.value,query:keyword.value.trim()});
        searched = true;
        candidates();
        $("#material-search").scrollIntoView({block:"start"});
        status(`找到 ${hits.length} 项。请核对来源与使用条件。`);
      });
    }
    if (action === "download" && checkRights()) return run("正在下载并检查素材…", async () => {
      const hit = hits.find(h => h.id === id);
      const existing = [...items.values()].find(m => m.source_url === hit.source_url);
      const item = existing || await post("/api/stock/import",{id,rights_confirmed:true});
      items.set(item.id,item);
      tab = "library";
      if (enough(item)) select(item);
      else { show(); status("已入库，但实际时长不足，请为这个镜头另选素材。",true); }
    });
    if (action === "save") return run("正在保存…",save);
    if (action === "create" && checkRights()) return run("正在创建粗剪任务…",async () => {
      if (dirty) await save();
      const child = await post(editorBase + "/montage",{expected_updated_at:task.updated_at,rights_confirmed:true,aspect:format.value});
      dialog.close();
      await onCreate(child);
    });
  };
  $("#material-title").textContent = `${task.title} · ${shots.length} 个镜头 · ${time(task.analysis.duration_seconds)}`;
  rights.checked = false;
  source.value = "commons_video";
  $("#material-credit").value = "";
  const ratio = task.analysis.width / task.analysis.height;
  format.value = ratio > 1.15 ? "landscape" : ratio < 0.87 ? "vertical" : "square";
  for (const c of choices) {
    if (c.material_id && !items.has(c.material_id)) {
      c.material_id = null;
      c.in_seconds = 0;
      dirty = true;
    }
  }
  dialog.showModal();
  go(Math.max(0,choices.findIndex(missing)));
  if (dirty) status("部分已保存的素材文件找不到，已标记为空镜头，请重新选用。",true);
}
