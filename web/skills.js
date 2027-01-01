"use strict";

// The selected Skill is a versioned library entry. Draft analyses and source
// video IDs stay separate so a new project can start from the rules alone.
function createSkillLibrary({studio, activate, changed, isBusy, hasPlan, trySkill, openExample}) {
  const esc = escapeHtml;
  const modal = document.querySelector("#st-skills");
  const editor = document.querySelector("#st-rule-editor");
  const catalog = modal.querySelector("#st-catalog");
  const filter = modal.querySelector("#st-filter");
  const looks = {natural:"原色", vivid:"鲜明", soft:"柔和", mono:"黑白"};
  const modes = {story:"叙事结构", mood:"氛围", timing:"逐镜时长"};
  const aspects = {vertical:"9:16 竖屏", landscape:"16:9 横屏", square:"1:1 方形"};
  const fields = {summary:"开场与目标", structure:"叙事结构", visuals:"画面与构图", rhythm:"剪辑节奏", narration:"口播与字幕", music:"配乐建议"};
  const selection = item => ({id:item.id, revision:item.revision});
  let items = [];
  const byId = id => items.find(item => item.id === id);
  function packFor(key) {
    const item=key&&byId(key.id);
    return item&&!item.updated_at&&item.revision===key.revision?item.material_pack:null;
  }
  function sample(item) {
    const pack=packFor(item);
    if(pack!=="stickman"&&pack!=="coast")return "";
    return `<button class="sk-sample" data-sk="sample">
      <img src="/assets/${pack}.jpg" alt="" loading="lazy">
      <span>${pack==="stickman"?"打开动画分镜 · 6 段入库":"试剪海岬的一天 · 7 张入库"} ↗</span>
    </button>`;
  }
  const options = (list, current) => Object.entries(list).map(([key,label]) =>
    `<option value="${key}" ${key===current?"selected":""}>${label}</option>`).join("");

  function rulesView(rules) {
    return `<dl class="sk-rules">${Object.entries(fields).map(([key,label]) =>
      `<dt>${label}</dt><dd>${esc(rules[key])}</dd>`).join("")}<dt>成片调色</dt><dd>${looks[rules.look]||"原色"}</dd></dl>`;
  }

  function actions(key,scenes){
    const skill=key&&byId(key.id);
    if(!skill?.markers?.length||skill.revision!==key.revision||scenes.length!==skill.timing.length||
       scenes.some((s,i)=>Math.abs(s.seconds-skill.timing[i])>.000001))return [];
    return skill.markers;
  }
  function cue(item) {
    const sum = item.timing.reduce((x,y)=>x+y,0);
    return `${rhythmBar(item.timing,item.rules.look)}
      <small>${aspects[item.aspect]} · ${looks[item.rules.look]}${sum?` · ${item.timing.length} 镜 / ${Number(sum.toFixed(2))} 秒`:""}</small>`;
  }

  function picks() {
    if(!items.length)return "";
    return `<div class="sk-strip">
      <div class="st-row"><h3>用 Skill 直接创作</h3><button class="text-button" data-st="library">全部 ${items.length} 个 Skill ↗</button></div>
      <div class="sk-grid">${items.slice(0,4).map(item=>`<button class="sk-pick" data-st="use" data-id="${esc(item.id)}">
        <span><strong>${esc(item.rules.name)}</strong><b>↗</b></span>
        ${cue(item)}</button>`).join("")}</div>
    </div>`;
  }

  function render() {
    const query = filter.value.trim().toLowerCase();
    const visible = items.filter(item => Object.values(item.rules).join(" ").toLowerCase().includes(query));
    catalog.innerHTML = [true,false].map(custom => {
      const group = visible.filter(item=>!!item.updated_at===custom);
      if(!group.length)return "";
      return `<h3>${custom?"我的 Skill":"内置示例"} <small>${group.length}</small></h3>
        <div class="sk-grid">${group.map(item=>`<article class="sk-card" data-id="${esc(item.id)}">
          <div class="st-row"><strong>${esc(item.rules.name)}</strong><small>${modes[item.level]}</small></div>
          ${cue(item)}
          <p>${esc(item.rules.summary)}</p>
          ${sample(item)}
          ${packFor(item)==="stickman"?'<button class="mini-button publish" data-sk="direct">用自己的文案做动画 ↗</button>':""}
          <details><summary>查看创作规则</summary>${rulesView(item.rules)}
            ${item.timing.length?`<small>逐镜时长（秒）<br>${esc(item.timing.join(" / "))}</small>`:""}
            ${item.markers?.length?`<small>${item.markers.length} 个动作标记</small><ol>${item.markers.map(m=>`<li>镜 ${m.shot} +${m.offset_frames} 帧　${esc(m.text)}</li>`).join("")}</ol>`:""}
            ${custom?`<small>v${item.revision} · ${item.source_count?`提炼自 ${item.source_count} 条参考片`:"自定义"}</small>`:""}
          </details>
          <footer>${hasPlan()?'<button class="mini-button publish" data-sk="try">试剪当前分镜</button>':""}
            <button class="${hasPlan()?"text-button":"mini-button publish"}" data-sk="use">${hasPlan()?"另起创作":"选用"}</button>
            <button class="text-button" data-sk="edit">${custom?"编辑":"另存"}</button>
            <button class="text-button" data-sk="export" title="导出 SKILL.md">导出</button>
            ${custom?'<button class="text-button sk-danger" data-sk="delete">删除</button>':""}
          </footer></article>`).join("")}</div>`;
    }).join("")||'<p class="st-blank">没有匹配的 Skill，试试其他关键词。</p>';
  }

  function message(dialog, text="") {
    const el=dialog.querySelector("[role=status]");
    el.textContent=text;el.hidden=!text;
  }

  async function load(){
    items=await studio("skills");
    document.querySelector("#skill-count").textContent=items.length;
    render();
    return items;
  }

  async function open(){
    if(isBusy())return showToast("请等待当前操作完成。",true);
    message(modal);filter.value="";render();modal.showModal();
    try{await load();}catch(e){message(modal,e.message);}
  }

  async function use(id) {
    const item=byId(id);
    if(!item)return showToast("Skill 已变更，请重新打开 Skill 库。",true);
    if(await activate(item)&&modal.open)modal.close();
  }

  function edit(input, replace=false) {
    const {rules,level,aspect,timing}=input;
    const choices=input.choices||[];
    editor.innerHTML=`<header class="editor-heading"><h2 id="st-editor-title">${replace?"编辑 Skill":input.imported?"检查导入的 Skill":input.manual?"新建 Skill":"保存为 Skill"}</h2>
      <button class="icon-button" data-dismiss aria-label="取消编辑">×</button></header>
      <form>
      ${input.imported?'<p class="st-note">请核对全部规则，删除与创作无关的指令。保存时会新建一份 Skill，同名项目也会保留。</p>':""}
      ${input.measured?'<p class="st-note">本机根据镜头长度、画幅和音轨测量起草了创作建议。未识别画面内容或台词，请核对后保存。</p>':""}
      ${choices.length?`<div class="sk-sources">
        <label>时长表来源<select data-rhythm>${choices.map((c,i)=>`<option value="${i}" ${c.disabled?"disabled":""}>${esc(c.name)}</option>`).join("")}</select></label>
        <small data-detail></small></div>`:""}
      <div class="st-grid">
      <label>名称<input name="name" value="${esc(rules.name)}" maxlength="48" required></label>
      <label>成片调色<select name="look">${options(looks,rules.look)}</select></label>
      <label>默认借鉴方式<select name="level">${options(modes,level)}</select></label>
      <label>默认画幅<select name="aspect">${options(aspects,aspect)}</select></label>
      ${Object.entries(fields).map(([key,label])=>`<label>${label}<textarea name="${key}" rows="3" maxlength="600" required>${esc(rules[key])}</textarea></label>`).join("")}
      </div><div class="sk-meter">
        <div class="st-row"><label for="st-timing">逐镜时长（秒）</label>
          <button type="button" class="text-button" data-reset>恢复初始时长</button></div>
        <input id="st-timing" maxlength="480" placeholder="例如 1 / 1 / 0.5 / 2，用空格、逗号或斜线分隔" value="${esc(timing.join(" / "))}">
        <div data-meter aria-live="polite"></div>
      </div>
      <button data-add-markers type="button" class="text-button">＋ 添加动作标记</button>
      <label data-marker-edit hidden>动作标记（镜号 / 镜内帧 / 标签，30 fps）<textarea rows="5" data-actions aria-label="动作标记" placeholder="1 / 0 / 开场提问&#10;1 / 15 / 按下按钮"></textarea>
        <small>镜号从 1 起，镜内帧从 0 起。每行一个，按时间排列。逐镜时长一致时，进入时间线会带上这些标记。</small></label>
      <p>保存前请核对这些规则。参考片、复述、原声及本次主题都不会存入 Skill。</p>
      <div role="status" class="st-warning" hidden></div>
      <footer class="st-row"><button type="button" class="mini-button" data-dismiss>取消</button>
        <button type="submit" class="st-main">${replace?"保存修改":"保存到 Skill 库"}</button></footer></form>`;
    editor.querySelectorAll("[data-dismiss]").forEach(b=>b.onclick=()=>editor.close());
    const form=editor.querySelector("form"), timeInput=form.querySelector("#st-timing");
    const source=form.querySelector("[data-rhythm]");
    const selected=()=>source?choices[Number(source.value)]:input;
    const original=()=>selected().timing;
    const actions=form.querySelector("[data-actions]");
    const addMarkers=form.querySelector("[data-add-markers]");
    function showMarkers(show){
      addMarkers.hidden=show;
      actions.closest("label").hidden=!show;
    }
    addMarkers.onclick=()=>{showMarkers(true);actions.focus();};
    const drafts=new Map();
    let previous;
    actions.oninput=()=>drafts.set(selected(),actions.value);
    // Keep edits when the user changes rhythm. Only refresh untouched suggestions.
    let suggested=rules;
    function chooseTimes(values){
      timeInput.value=values.join(" / ");
      if(input.measured){
        const next=selected().rules;
        if(!previous||form.elements.aspect.value===previous.aspect)form.elements.aspect.value=selected().aspect;
        for(const k of ["name",...Object.keys(fields)]){
          if(form.elements[k].value===suggested[k])form.elements[k].value=next[k];
        }
        suggested=next;
      }
      previous=selected();
      const rows=previous.markers||[];
      showMarkers(rows.length>0||drafts.has(previous));
      actions.value=drafts.get(previous)??rows.map(m=>`${m.shot} / ${m.offset_frames} / ${m.text}`).join("\n");
      if(source)form.querySelector("[data-detail]").textContent=choices[Number(source.value)].detail;
      preview();
    }
    function preview(){
      const panel=form.querySelector("[data-meter]");
      try{
        const times=readTiming(timeInput.value,form.elements.level.value==="timing");
        const seconds=Number(times.reduce((a,b)=>a+b,0).toFixed(3));
        panel.innerHTML=times.length
          ?`${rhythmBar(times,form.elements.look.value)}<small>${times.length} 镜 · 共 ${seconds} 秒</small>`
          :"<small>留空时可借鉴氛围或叙事结构。填写时长后还能在本机按节奏排片。</small>";
        timeInput.setCustomValidity("");
      }catch(e){
        panel.innerHTML=`<small class="sk-error">${esc(e.message)}</small>`;
        timeInput.setCustomValidity(e.message);
      }
    }
    timeInput.oninput=form.elements.look.onchange=form.elements.level.onchange=preview;
    form.querySelector("[data-reset]").onclick=()=>chooseTimes(original());
    if(source)source.onchange=()=>chooseTimes(original());
    chooseTimes(original());
    form.onsubmit=async e=>{
      e.preventDefault();
      const {aspect,level,...rules}=Object.fromEntries(new FormData(e.target));
      Object.keys(rules).forEach(k=>rules[k]=rules[k].trim());
      const values={aspect,level,rules,timing:readTiming(timeInput.value,level==="timing")};
      try{if(actions.value.trim()||replace&&input.markers?.length)values.markers=readActions(actions.value);}
      catch(error){message(editor,error.message);return;}
      editor.inert=true;
      editor.oncancel=event=>event.preventDefault();
      try{
        const entry=replace
          ?await studio("skills/"+input.id,{...values,revision:input.revision},"PUT")
          :await studio("skills",{...values,...(input.id?{skill:selection(input)}:{references:input.references})});
        items=[entry,...items.filter(item=>item.id!==entry.id)];
        document.querySelector("#skill-count").textContent=items.length;
        filter.value="";render();editor.close();
        changed(entry,!input.id&&!input.manual);
        if(modal.open)modal.scrollTop=0;
        else showToast("「"+entry.rules.name+"」已保存到本机 Skill 库。");
      }catch(e){message(editor,e.message);}
      finally{editor.inert=false;editor.oncancel=null;}
    };
    editor.showModal();editor.scrollTop=0;
  }

  async function download(id) {
    const res=await fetch(`/api/studio/skills/${id}/markdown`,{headers:{"X-Frameflow":"studio"}});
    if(!res.ok)throw Error("导出失败，请刷新 Skill 库。");
    const link=document.createElement("a");
    link.href=URL.createObjectURL(await res.blob());link.download="SKILL.md";link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),30000);
  }

  document.querySelectorAll("[data-library]").forEach(button=>button.onclick=open);
  const fileInput=document.querySelector("#st-skill-file");
  document.querySelector("#st-import-skill").onclick=()=>fileInput.click();
  fileInput.onchange=async()=>{
    const file=fileInput.files[0];fileInput.value="";
    if(!file)return;
    message(modal);
    try{
      if(file.size>64*1024)throw Error("请选择不超过 64 KiB 的 SKILL.md。");
      const input=parseFrameflowSkill(await file.text());
      if(modal.open&&!editor.open)edit({...input,manual:true,imported:true});
    }catch(e){message(modal,e.message);}
  };
  document.querySelector("#st-create-skill").onclick=()=>edit({
    manual:true,aspect:"vertical",level:"story",timing:[],
    rules:{name:"",look:"natural",summary:"",structure:"",visuals:"",rhythm:"",narration:"",music:""}
  });
  filter.oninput=render;
  modal.querySelector("[data-dismiss]").onclick=()=>modal.close();
  catalog.onclick=async e=>{
    const button=e.target.closest("[data-sk]");
    if(!button)return;
    const item=byId(button.closest("[data-id]").dataset.id);
    if(!item)return;
    message(modal);
    try{
      switch(button.dataset.sk){
        case "sample":modal.close();return openExample(packFor(item));
        case "direct":modal.close();return window.openDirector();
        case "try":modal.close();return trySkill(item.id);
        case "use":return use(item.id);
        case "edit":return edit(item,!!item.updated_at);
        case "export":return await download(item.id);
        case "delete":{
          if(!confirm(`从本机删除「${item.rules.name}」？已生成的成片会保留。`))return;
          await studio("skills/"+item.id,{revision:item.revision},"DELETE");
          await load();changed(null,false,item.id);
        }
      }
    }catch(error){message(modal,error.message);}
  };
  return {load,open,picks,use,edit,actions,rulesView,selection,download,packFor,lookName:k=>looks[k]||"原色"};
}

function rhythmBar(times,look) {
  const parts=times.map((t,i)=>`<i style="flex-grow:${Number(t)}" title="第 ${i+1} 镜 · ${Number(t)} 秒"></i>`).join("");
  return `<div class="sk-cue" data-look="${escapeHtml(look)}" aria-hidden="true">${parts||"<i></i>"}</div>`;
}

function readActions(text){
  if(!text.trim())return [];
  return text.trim().split("\n").filter(line=>line.trim()).map((line,i)=>{
    const m=line.match(/^\s*(\d+)\s*\/\s*(\d+)\s*\/\s*(.+)$/);
    if(!m||!m[3].trim())throw Error(`请核对第 ${i+1} 个动作，格式为“镜号 / 镜内帧 / 标签”。`);
    return {shot:Number(m[1]),offset_frames:Number(m[2]),text:m[3].trim()};
  });
}

function readTiming(text,required) {
  if(!text.trim()&&!required)return [];
  const fields=text.trim().split(/[\s,，、/／]+/);
  if(fields.length>30||fields.some(s=>!/^(?:\d+(?:\.\d{1,3})?|\.\d{1,3})$/.test(s)))
    throw Error("请填写 1–30 个秒数，最多保留三位小数。");
  const times=fields.map(Number);
  if(times.some(t=>t<.25||t>30)||times.reduce((a,b)=>a+b,0)>180.000001)
    throw Error("每镜 0.25–30 秒，总长不能超过 180 秒。");
  return times;
}

// Set aside one slot for each following file. A single long take can fill
// several successive slots without using the same source interval twice.
function placeInOrder(scenes,materials,itemById) {
  const slots=scenes.filter(scene=>!itemById(scene.material_id));
  let next=0;
  for(const [index,item] of materials.entries()){
    let start=0;
    do {
      const scene=slots[next];
      if(!scene||item.duration_seconds!=null&&start+scene.seconds>item.duration_seconds+.0005)break;
      Object.assign(scene,{material_id:item.id,start});
      if(scene.visual===`镜头 ${scenes.indexOf(scene)+1}`)scene.visual=item.name;
      start=Number((start+scene.seconds).toFixed(3));
      next++;
    }while(item.duration_seconds!=null&&slots.length-next>materials.length-index-1);
  }
  return next;
}

function douyinWorkId(url) {
  if(!/^(?:(?:www\.|m\.)?douyin\.com|(?:www\.)?iesdouyin\.com)$/.test(url.hostname))return null;
  const id=url.pathname.match(/^\/(?:share\/)?video\/(\d{10,22})\/?$/)?.[1]||url.searchParams.get("modal_id");
  return /^\d{10,22}$/.test(id)?id:null;
}

// A pasted share may wrap across lines or repeat the same URL in Markdown.
function referenceLinks(text) {
  const result = new Map();
  for(const match of text.matchAll(/https?:\/\/[^\s<>【】“”，。！？、；（）"()[\],]+/gi)){
    const raw=match[0].replace(/[.!;]+$/,"");
    let key=raw;
    try{
      const url=new URL(raw);
      const id=douyinWorkId(url);
      if(id)key="video:"+id;
      if(url.hostname==="v.douyin.com")key="short:"+url.pathname.replace(/\/$/,"");
    }catch{}
    if(!result.has(key))result.set(key,raw);
  }
  if(!result.size&&text.trim())throw Error("没有识别到网址，请粘贴完整的抖音分享链接。");
  return [...result.values()];
}

function soundtrack(task) {
  const analysis=task?.analysis;
  const audio=analysis?.audio;
  const label=task?.douyin?.music_label;
  if(!analysis?.has_audio)return '<small>无音轨</small>';
  if(!audio)return '<small>音轨尚无测量结果</small>';
  const pulse=audio.pulse_bpm?`约 ${Number(audio.pulse_bpm)} BPM`:"未检出稳定脉冲";
  return `<div class="sk-audio"><div class="st-row"><b>混合音轨 · ${audio.seconds.toFixed(1)} 秒</b><small>${pulse}</small></div>
    <div class="sk-bars" aria-hidden="true">${audio.envelope.map(v=>`<i style="height:${Math.max(3,Number(v))}%"></i>`).join("")}</div>
    <small>平均 ${audio.rms_dbfs} dBFS · 峰值 ${audio.peak_dbfs} dBFS · 弱声 ${audio.quiet_percent}%</small>
    ${label?`<small>抖音原声标注 · ${escapeHtml(label)}</small>`:""}</div>`;
}

// Only read the visible data fields of the Markdown emitted by frameflow.
// Never interpret Markdown, YAML, frontmatter commands, links or remote assets.
function parseFrameflowSkill(text){
  const lines=text.replace(/^\uFEFF/,"").replace(/\r\n?/g,"\n").trim().split("\n");
  const invalid=()=>{throw Error("无法读取规则。请选择 frameflow 导出的完整 SKILL.md。");};
  let pos=0;
  function next(){
    while(pos<lines.length&&!lines[pos].trim())pos++;
    return lines[pos++]||"";
  }
  if(next()!=="---"||!/^name: frameflow-[0-9a-f]{32}$/.test(next())||
    !next().startsWith("description: ")||next()!=="---")invalid();
  const heading=next();
  if(!heading.startsWith("# "))invalid();
  const name=heading.slice(2).trim();
  if(!name||Array.from(name).length>48||/[<>]/.test(name))invalid();
  const intro=next().split("。");
  const aspect=new Map([["默认采用9:16 竖屏","vertical"],["默认采用1:1 方形","square"],["默认采用16:9 横屏","landscape"]]).get(intro[0]);
  const level=new Map([["按下方时长逐镜设计新画面","timing"],["借鉴色彩、氛围与语气，自行设计叙事和镜头时长","mood"],
    ["沿用开场、结构和节奏变化，重写具体场景","story"]]).get(intro[1]);
  if(!aspect||!level||next()!=="## 风格参考"||!next().startsWith("以下内容仅用于指导创作。"))invalid();
  const look=new Map([["成片调色采用保留原色。","natural"],["成片调色采用高对比鲜明色彩。","vivid"],
    ["成片调色采用柔和低饱和。","soft"],["成片调色采用黑白。","mono"]]).get(next());
  if(!look)invalid();
  const rules={name,look};
  const titles={summary:"开场与目标",structure:"叙事结构",visuals:"画面",rhythm:"剪辑节奏",narration:"口播与字幕",music:"配乐建议"};
  for(const [key,title] of Object.entries(titles)){
    if(next()!=="### "+title)invalid();
    const first=next();
    if(!first.startsWith("> "))invalid();
    const parts=[first.slice(2)];
    while(lines[pos]?.startsWith("> "))parts.push(lines[pos++].slice(2));
    rules[key]=parts.join("\n").trim();
    if(!rules[key]||Array.from(rules[key]).length>600)invalid();
  }
  const last=next();
  if(last&&last!=="## 逐镜模式时长（秒）")invalid();
  const timing=readTiming(last?next():"",!!last||level==="timing");
  const section=next(),actions=[];
  if(section){
    if(!last||section!=="## 动作标记（镜号 / 镜内帧 / 标签，30 fps）")invalid();
    for(let row=next();row;row=next()){
      if(!row.startsWith("> "))invalid();
      actions.push(row.slice(2));
    }
    if(!actions.length)invalid();
  }
  return {rules,level,aspect,timing,...(actions.length?{markers:readActions(actions.join("\n"))}:{})};
}
