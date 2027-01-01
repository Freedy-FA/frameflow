"use strict";

(() => {
  const $ = q => document.querySelector(q);
  const esc = escapeHtml;
  const body = $("#st-body"), steps = $("#st-steps"), settings = $("#st-settings");
  const form = $("#st-settings-form"), status = $("#st-status");
  const key = "frameflow.studio.v1";
  const initial = () => ({references:[], links:"", report:null, plan:null, topic:"", notes:"",
    level:"story", aspect:"vertical", step:0, voice:false, subtitles:true, transcribe:false,
    music:null, musicName:"", source:"local", output:null, skill:null, skillTiming:[],
    originalAudio:false,listen:false, studyId:null, studyTitles:[], quick:false});
  let d = initial(), cfg = {}, library = [], tasks = [], locked = false;
  let monitor = 0, approved = false, uploadRights = false, found = {};
  try { Object.assign(d, JSON.parse(localStorage.getItem(key) || "{}")); } catch {}
  if(!d.batch)d.transcribe=d.listen=false;
  const persist = () => {
    try { localStorage.setItem(key,JSON.stringify(d)); }
    catch { showToast("本机浏览器未保存草稿，请保持当前页面打开。",true); }
  };
  const post = (url,data) => api(url,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(data)});
  function studio(path,data,method="POST") {
    const headers = {"X-Frameflow":"studio"};
    if (data === undefined) return api("/api/studio/"+path,{headers});
    if (data instanceof FormData) return api("/api/studio/"+path,{method:"POST",headers,body:data});
    headers["Content-Type"]="application/json";
    return api("/api/studio/"+path,{method,headers,body:JSON.stringify(data)});
  }
  const drafts=createDraftLibrary({studio,current:()=>d,persist,busy:()=>locked,
    restore:async(data,ref)=>{
      await loadData();
      d={...initial(),...data,step:2,draft:ref,output:null};
      found={};approved=uploadRights=false;
      go(2);
      const missing=d.plan.scenes.filter(v=>v.material_id&&!itemById(v.material_id)).length;
      if(missing)say(`有 ${missing} 镜缺少本机素材，请重新选择。`,true);
    },next:nextBoard});
  const save=()=>{drafts.track();persist();};
  $("#draft-library").onclick=drafts.open;
  $("[data-start=example]").onclick=()=>run("正在载入示例…",example);
  async function nextBoard(data,group){
    const title=prompt("本期主题或标题。将沿用逐镜时长、调色和画幅，清空上期素材、台词、入点、声音、简介与话题。","");
    if(!title?.trim())return false;
    if(Array.from(title.trim()).length>120)throw Error("标题最多 120 字。");
    const times=data.plan.scenes.map(s=>s.seconds);
    if(times.some(n=>!Number.isFinite(n)||n<.25||n>30)||times.reduce((a,b)=>a+b,0)>180.0001)throw Error("请先修正原分镜时长，每镜 0.25–30 秒，总长不超过 180 秒。");
    await drafts.protect();
    const clean=title.trim(), rules={name:"本机续作",look:data.report.rules?.look||"natural",
      summary:"沿用上期剪法",structure:"按原镜头顺序排片",visuals:"使用本期素材",rhythm:"逐镜时长可调",narration:"本期填写",music:"按需添加"};
    d={...initial(),topic:clean,quick:true,aspect:data.aspect,level:"story",
      report:{summary:rules.summary,visuals:rules.visuals,rhythm:rules.rhythm,narration:rules.narration,differences:"",question:"",rules},
      plan:{title:clean,description:"",tags:[],scenes:times.map((seconds,i)=>({
        seconds,start:0,visual:"镜头 "+(i+1),keyword:"",line:"",material_id:null}))},
      draft:{id:crypto.randomUUID(),group},step:2};
    found={};approved=uploadRights=false;
    go(2);return true;
  }
  const skills = createSkillLibrary({studio,activate:useSkill,changed:skillChanged,isBusy:()=>locked,
    openExample:pack=>run("正在载入内置素材…",()=>example(pack)),
    hasPlan:()=>!!d.plan,trySkill:id=>run("正在读取 Skill…",()=>audition(id))});
  const studies = createStudyLibrary({studio,restore:restoreStudy,isBusy:()=>locked,removed:id=>{
    if(d.studyId===id){d.studyId=null;draw();}
  }});
  const limit=24;
  createTrends({studio,skills:()=>skills.load(),measure:files=>run("正在导入参考片…",async()=>{
    // Consent here is only for the requested import and local measurements.
    approved=true;
    try{
      if(files.length)await addRefs(files);
      if(await analyze(true)&&location.hash==="#workspace")await editReferenceSkill(true);
    }finally{
      approved=false;
      const consent=body.querySelector('[data-bind="rights"]');
      if(consent)consent.checked=false;
    }
  }),start:async({origin,topic,notes,skill,links})=>{
    if(locked)throw Error("工作台还在处理当前任务，请稍后再试。");
    if((d.plan||d.report||d.references.length||d.links.trim()||d.batch||d.topic||d.notes||d.music)&&
      !confirm("用这条选题开启新创作？当前分镜会保存到「分镜草稿与版本」，尚未保存的复述、主题和待导入链接会被替换。"))return false;
    locked=true;
    body.inert=steps.inert=true;
    try{
      if(d.plan)await drafts.protect();
      d={...initial(),topic,notes,links,trend:origin};
      approved=uploadRights=false;
      found={};
      if(skill){
        d.report={summary:skill.rules.summary,rules:skill.rules};
        d.skill=skills.selection(skill);d.skillTiming=skill.timing;
        d.level=skill.level;d.aspect=skill.aspect;
      }
      go(skill?1:0);
      return true;
    }finally{locked=false;body.inert=steps.inert=false;}
  }});
  function replaceDraft(){
    if(d.plan||d.batch||d.report?.recaps?.length&&!d.studyId){
      return confirm("继续将切换创作草稿。分镜可在「分镜草稿与版本」找回，未保存的复述或分组进度会被替换。");
    }
    return true;
  }
  async function restoreStudy(row){
    if(locked||!replaceDraft())return false;
    if(d.plan)await drafts.protect();
    await loadData();
    d={...initial(),report:row.report,references:row.references,studyTitles:row.titles,studyId:row.id};
    approved=uploadRights=false;found={};
    go(1);return true;
  }
  async function saveStudy(){
    if(d.studyId)return;
    const report=d.studyRules?{...d.report,rules:d.studyRules}:d.report;
    const card=await studio("studies",{references:d.references,report});
    d.studyId=card.id;d.studyTitles=card.titles;
    const button=body.querySelector("[data-st=save-study]");
    button.textContent="已保存 · 查看记录";button.dataset.st="studies";
    showToast("逐片复述已保存到本机。");
  }
  async function useSkill(item){
    if(locked||!replaceDraft())return false;
    if(d.plan){
      try{await drafts.protect();}catch{return false;}
    }
    if(d.output){d.topic="";d.notes="";d.music=null;d.musicName="";d.trend=null;}
    d.batch=null;d.studyId=null;d.studyTitles=[];d.quick=false;d.studyRules=null;
    d.report={summary:item.rules.summary,rules:item.rules};
    d.skill=skills.selection(item);d.skillTiming=item.timing;
    d.level=item.level;d.aspect=item.aspect;d.plan=null;d.output=null;found={};
    d.voice=!!(cfg.speech&&cfg.voice);
    go(1);return true;
  }
  function skillChanged(item,fromAnalysis,deleted){
    if(deleted&&d.undoSkill?.skill?.id===deleted)d.undoSkill=null;
    if(deleted&&d.skill?.id===deleted){
      if(d.plan){
        showToast("已保留原分镜。合成前请换用其他 Skill。");
      }else{
        d.skill=null;d.skillTiming=[];d.step=0;
        d.report=d.report?.recaps?.length?{...d.report,rules:d.studyRules||d.report.rules}:null;
      }
    }
    if(item&&fromAnalysis&&d.step===0){
      useSkill(item);
      return;
    }
    if(item&&(fromAnalysis||d.skill?.id===item.id)&&!d.plan){
      if(d.report.recaps?.length)d.studyRules??=d.report.rules;
      d.skill=skills.selection(item);d.skillTiming=item.timing;
      d.report={...d.report,rules:item.rules};d.level=item.level;d.aspect=item.aspect;
    }
    draw();
  }
  function say(msg="",error=false) {
    status.hidden=!msg; status.textContent=msg; status.dataset.error=error;
    status.dataset.busy=locked&&!error;
    if (msg && !error && locked && status.getBoundingClientRect().top > innerHeight) {
      status.scrollIntoView({block:"nearest"});
    }
  }
  async function run(message,fn) {
    if(locked) return;
    locked=true; body.inert=steps.inert=true; say(message);
    try { await fn(); if (status.dataset.busy==="true") say(""); }
    catch(e) { say(e.message,true); status.scrollIntoView({block:"nearest"}); }
    finally { locked=false; body.inert=steps.inert=false; status.dataset.busy=false; save(); }
  }
  const checked = v => v ? "checked" : "";
  const option = (code,title,value) => `<option value="${esc(code)}" ${code===value?"selected":""}>${esc(title)}</option>`;
  const field = (name,title,value,props="") => `<label>${esc(title)}<input data-bind="${name}" value="${esc(value)}" ${props}></label>`;
  const check = (name,title,v=false) => `<label class="st-check"><input type="checkbox" data-bind="${name}" ${checked(v)}>${esc(title)}</label>`;
  const btn = (id,title,main=false) => `<button class="${main?"st-main":"mini-button"}" data-st="${id}">${esc(title)}</button>`;
  const taskById = id => tasks.find(t=>t.id===id);
  const itemById = id => library.find(t=>t.id===id);

  async function loadData() {
    const [list,media]=await Promise.all([api("/api/tasks"),api("/api/materials")]);
    tasks=list; library=media.items;
  }
  function markSettings(c) {
    cfg=c; $("#st-config").classList.toggle("ready",!!(c.vision&&c.base_url));
    $("#st-config").title=c.vision||"尚未设置模型";
  }
  function setForm(){
    form.reset();
    for(const el of form.elements){
      if(el.name && typeof cfg[el.name]==="string") el.value=cfg[el.name];
    }
    form.elements.api_key.placeholder=cfg.has_api_key?"已保存，留空保持":"本机无鉴权时可留空";
  }
  function openConfig() {
    setForm(); $("#st-setting-msg").textContent="";
    settings.showModal();
  }
  document.querySelectorAll("[data-settings]").forEach(b=>b.onclick=()=>{
    if(locked)return showToast("请等待当前操作完成后再修改设置。",true);
    openConfig();
  });
  settings.querySelector("[data-dismiss]").onclick=()=>settings.close();
  settings.onclose=()=>{form.reset();};
  async function applySettings(mode) {
    if(!form.reportValidity())return;
    const msg=$("#st-setting-msg");
    const values=Object.fromEntries(new FormData(form));
    values.clear_api=form.elements.clear_api.checked;
    msg.dataset.error=false; msg.textContent=mode==="test"?"正在发送一张纯色测试图…":"正在保存…";
    form.inert=true;
    try{
      if(mode==="test"){
        await studio("test",values);
        msg.textContent="视觉模型识别测试通过。点击保存设置后生效。";
        return;
      }
      markSettings(await studio("settings",values));setForm();
      settings.close();showToast("设置已保存在本机。");
      if(!locked) draw();
    }catch(e){msg.textContent=e.message;msg.dataset.error=true;}
    finally{form.inert=false;}
  }
  form.onsubmit=e=>{e.preventDefault();applySettings("save");};
  $("#st-test").onclick=()=>applySettings("test");

  function invalidate(){
    d.studyId=null;d.studyTitles=[];d.quick=false;d.studyRules=null;
    d.batch=null;d.report=null;d.plan=null;d.output=null;d.skill=null;d.skillTiming=[];d.step=0;found={};save();
  }
  function listRefs(){
    const other=tasks.filter(t=>t.file_path&&!busyStage(t.stage)&&!d.references.includes(t.id));
    return `<div class="st-row"><b>已选参考片 · ${d.references.length} / ${limit}</b>${btn("reload","刷新")}</div>
      <div class="st-list">${d.references.map((id,i)=>{
        const t=taskById(id);
        return `<div class="st-ref">${t?.analysis?`<img alt="" src="/api/tasks/${encodeURIComponent(id)}/shots/1/frame">`:`<span>${String(i+1).padStart(2,"0")}</span>`}
          <div><strong>${esc(t?.title||"任务已丢失")}</strong><small>${t?.analysis ? `${t.analysis.shots.length} 镜 · ${t.analysis.duration_seconds.toFixed(1)} 秒` : "待分析"} ${t?.douyin?`<a href="/api/tasks/${encodeURIComponent(id)}/source" download>下载播放版</a>`:""}</small>
          ${t?.edit?`<small>原工程 ${t.edit.timeline.clips.length} 段 · ${t.edit.timeline.clips.reduce((n,c)=>n+(c.markers?.length||0),0)} 个动作标记</small>`:""}${t?.analysis?`<details><summary>声音与镜头</summary>${soundtrack(t)}<a href="/api/tasks/${encodeURIComponent(id)}/analysis/report" target="_blank" rel="noopener">逐镜查看 ↗</a></details>`:""}</div>
          ${i?`<button data-st="first" data-id="${esc(id)}" title="设为逐镜参考首片">↑</button>`:""}
          <button data-st="remove" data-id="${esc(id)}" aria-label="移除参考片 ${i+1}">×</button></div>`;
      }).join("")||`<button data-st="example" class="sk-coast">
        <img src="/assets/coast.jpg" alt="海岬的一天，从清晨到夜色" width="896" height="260">
        <span><strong>用示例试剪</strong><span>海岬的一天 · 9 秒 ↗</span></span>
        <small>将 7 张插画加入本机素材库，无需模型</small></button>`}</div>
      <select id="st-local-ref" aria-label="从已有任务添加参考片"><option value="">＋ 从已有任务选择</option>${other.map(t=>option(t.id,t.title)).join("")}</select>`;
  }
  function ingest(){
    const localReady=d.references.length&&d.references.every(id=>taskById(id)?.analysis||taskById(id)?.edit);
    return `<div class="st-split">
      <div><div class="st-row sk-learn"><h3>从参考片学习</h3><button class="text-button" data-st="studies">复述记录 ↗</button></div>
        <p>批量粘贴抖音公开链接或分享文案。AI 会逐条复述，再提炼出可复用的拍摄和剪辑规则。</p>
        <textarea rows="4" maxlength="98304" aria-label="参考视频链接" data-bind="links" placeholder="https://v.douyin.com/…&#10;https://www.douyin.com/video/…">${esc(d.links)}</textarea>
        <div class="st-row sk-import"><label class="st-upload">＋ 导入本机原片<input type="file" data-upload="refs" accept=".mp4,.mov,.webm,.mkv,.m4v,.avi" multiple></label>${btn("import","仅导入链接")}</div>
      </div>
      <aside class="st-side">${listRefs()}</aside></div>
      ${check("rights","我有权处理这些参考片。使用 AI 时，同意发送采样画面、镜头时长、混音测量和原声标注。",approved)}
      ${check("transcribe","同时转写口播，向语音模型发送每片前 3 分钟内的音频。",d.transcribe)}
      ${check("listen","听辨 BGM 和人声层次。向音频模型发送每片前 3 分钟内最多 24 秒的混音。",d.listen)}
      <div id="st-batch" class="st-note" ${d.batch?.groups.length?"":"hidden"}>${batchNote()}</div>
      <div class="st-actions"><small>${cfg.vision?`视觉模型 · ${esc(cfg.vision)}`:'<button class="text-button" data-st="settings">设置视觉模型 ↗</button>'} · 每 6 条一组，模型调用可能收费</small>
      <div class="st-row">${btn("local","本机拆镜与测音")}${btn("analyze","AI 复述并提炼 Skill →",true)}</div></div>
      ${localReady?`<div class="st-note st-row"><span>${d.references.length>1?"从 "+d.references.length+" 条参考片提炼共同节奏，也可单独选一条。":"从工程分段、画面切点或动作标记起草规则。"}全程在本机完成。</span>${btn("local-skill","用本机分析创建 Skill")}</div>`:""}
      ${skills.picks()}`;
  }

  async function addRefs(files=null) {
    if(!approved)throw Error("请先勾选参考视频处理授权。");
    const rows=files?[...files]:referenceLinks(d.links);
    if(rows.length+d.references.length>limit)throw Error(`参考视频共限 ${limit} 条，请减少数量。`);
    if(!rows.length)return;
    const failed=[], errors=[];
    for(const [i,row] of rows.entries()){
      say(`正在导入第 ${i+1} / ${rows.length} 条参考片…`);
      try{
        let t;
        if(files){
          const fd=new FormData();fd.set("rights_confirmed","true");fd.set("file",row);
          t=await api("/api/import",{method:"POST",body:fd});
        }else{
          const id=douyinWorkId(new URL(row));
          if(id){
            t=d.references.map(taskById).find(task=>task?.douyin?.video_id===id);
          }
          if(!t)t=await post("/api/resolve",{link:row,selected:d.references,rights_confirmed:true});
          if(!t.file_path)throw Error("视频未能保存，请换用本机原片。");
        }
        const duplicate=d.references.includes(t.id)||t.douyin&&d.references.some(id=>taskById(id)?.douyin?.video_id===t.douyin.video_id);
        if(!taskById(t.id))tasks.unshift(t);
        if(!duplicate){d.references.push(t.id);invalidate();}
      }catch(e){failed.push(row);errors.push(`第 ${i+1} 条 · ${e.message}`);}
      if(!files)d.links=[...failed,...rows.slice(i+1)].join("\n");
      save();draw();
    }
    await refreshTasks();
    if(errors.length)throw Error(errors.join(" ｜ ")+"。已保留成功项，可重试失败项或清空待导入链接后继续。");
  }
  async function analyze(localOnly=false){
    if(!approved)throw Error("请先确认参考片处理授权。");
    if(!localOnly){
      if(!cfg.vision||!cfg.base_url){openConfig();throw Error("请先设置视觉模型，或仅在本机拆镜与测音。");}
      if(d.transcribe&&!cfg.asr)throw Error("请配置语音转写模型，或取消转写。");
      if(d.listen&&!cfg.listening)throw Error("请配置 BGM 听辨模型，或取消听辨。");
    }
    await addRefs();
    if(!d.references.length)throw Error("请先添加至少一条参考视频。");
    const errors=[];
    for(const [i,id] of d.references.entries()){
      say(`正在拆镜并测量音轨 · 第 ${i+1} / ${d.references.length} 条…`);
      try{
        const url="/api/tasks/"+encodeURIComponent(id);
        let t=await api(url);
        if((!t.analysis||t.stage==="failed"||(t.analysis.has_audio&&!t.analysis.audio))&&t.stage!=="analyzing"){
          if(t.shot_plan?.length&&!confirm(`「${t.title}」需重新分析。镜头边界变化会清空已保存的配素材方案，继续吗？`))return;
          t=await post(url+"/analyze",{expected_updated_at:t.updated_at,
            scene_threshold:t.analysis?.scene_threshold,min_shot_seconds:t.analysis?.min_shot_seconds});
        }
        while(t.stage==="analyzing"){
          await new Promise(resolve=>setTimeout(resolve,800));t=await api(url);
        }
        if(!t.analysis||t.stage==="failed")throw Error(t.last_error||"镜头分析失败，请检查参考片。");
        tasks=tasks.map(v=>v.id===id?t:v);draw();
      }catch(e){errors.push(`第 ${i+1} 条 · ${e.message}`);}
    }
    if(errors.length)throw Error(errors.join(" ｜ ")+"。请移除失败项或重试。");
    if(localOnly){
      showToast("拆解完成。展开参考片下的「声音与镜头」查看结果。");
      body.querySelector(".st-ref details")?.setAttribute("open","");
      await refreshTasks();
      return true;
    }
    if(d.plan){
      if(!confirm("新复述会切换创作方向。当前分镜将保存在「分镜草稿与版本」，继续吗？"))return;
      await drafts.protect();
    }
    const report=await analyzeGroups();
    d.batch=null;d.studyId=null;d.studyTitles=[];d.quick=false;d.studyRules=null;
    d.report=report;d.skill=null;d.skillTiming=[];d.plan=null;d.output=null;d.voice=!!(cfg.speech&&cfg.voice);
    d.step=1;draw(true);
  }
  function batchNote(){
    return `已暂存 ${d.batch?.groups.length||0} 组复述。保持参考片和模型设置不变，再点 AI 复述可继续。${btn("reset-batch","放弃暂存")}`;
  }
  async function analyzeGroups(){
    const count=Math.ceil(d.references.length/6);
    const token=JSON.stringify([d.references.map(id=>[id,taskById(id)?.updated_at]),d.transcribe,d.listen,
      cfg.base_url,cfg.vision,cfg.text,cfg.asr,cfg.listening,cfg.reasoning_effort]);
    if(d.batch?.token!==token)d.batch={token,groups:[]};
    const groups=d.batch.groups;
    try{
      for(let i=groups.length;i<count;i++){
        say(`正在复述第 ${i+1} / ${count} 组 · 请保留此页…`);
        const references=d.references.slice(i*6,i*6+6);
        const report=await studio("style",{references,transcribe:d.transcribe,listen:d.listen,consent:true});
        groups.push(report);
        save();
      }
      if(count===1)return groups[0];
      say(`正在将 ${count} 组分析提炼成一份 Skill…`);
      const merged=await studio("style/combine",{
        consent:true,groups:groups.map(({recaps,...summary})=>summary)
      });
      merged.recaps=groups.flatMap(group=>group.recaps).map((r,i)=>({...r,index:i+1}));
      return merged;
    }catch(e){
      if(!groups.length)d.batch=null;
      draw();
      const step=groups.length===count?"汇总失败":`第 ${groups.length+1} / ${count} 组未完成`;
      throw Error(step+"。"+e.message);
    }
  }
  function referenceTiming(id=d.references[0]){
    const shots=taskById(id)?.analysis?.shots||[];
    const values=shots.map(s=>s.duration_seconds);
    return values.length<=30 && values.every(v=>v>=.25&&v<=30) && values.reduce((a,b)=>a+b,0)<=180.000001 ? values : [];
  }
  function timing(){return d.skill?d.skillTiming:referenceTiming();}
  async function editReferenceSkill(local){
    const refs=d.references.map(taskById);
    if(local){
      const draft=await studio("skills/measure",{references:d.references,choices:true});
      return skills.edit(draft);
    }
    if(refs.some(t=>!t?.analysis)){
      return skills.edit({rules:d.report.rules,references:[],timing:[],aspect:d.aspect,level:"story"});
    }
    const choices=refs.map((t,i)=>{
      const timing=referenceTiming(t.id);
      return {timing,disabled:!timing.length,
        name:`第 ${i+1} 条 · ${t.title} · ${timing.length?timing.length+" 镜 / "+secondsSum(timing)+" 秒":"超出逐镜限制"}`,
        detail:"按这条参考片的原始切点排片，其他规则仍参考整批视频。"};
    });
    if(refs.length>1||!choices[0].timing.length){
      const timing=await studio("skills/rhythm",{references:d.references});
      const combined={timing,name:(refs.length===1?"适配逐镜限制":`综合 ${refs.length} 条参考片`)+` · ${timing.length} 镜 / ${secondsSum(timing)} 秒`,
        detail:(refs.length>1?"对齐每条视频的镜头顺序，用中位数估计总长和相对切点。":"原始时长超出范围，已重新分配。")+"最多 30 镜、180 秒，每镜 0.25–30 秒。"};
      choices.splice(d.level==="timing"&&!choices[0].disabled?1:0,0,combined);
    }
    const timing=choices[0].timing;
    const draft={rules:d.report.rules,references:d.references,timing,aspect:d.aspect,level:d.level};
    skills.edit({...draft,choices:choices.length>1?choices:[]});
  }
  function studyView(){
    const report=d.report;
    const recaps=report.recaps||[];
    if(!recaps.length)return "";
    return `<section class="sk-study"><div class="st-row"><h3>逐片复述</h3>
      <div class="st-row"><small>点击时间回看原片</small>
        ${d.studyId?btn("studies","已保存 · 查看记录"):btn("save-study","保存复述")}</div></div>
      <div class="sk-tabs">${recaps.map((r,i)=>`<button data-st="recap" data-index="${i}" aria-pressed="${i===0}">第 ${i+1} 条</button>`).join("")}</div>
      <div id="sk-recap">${recapView(0)}</div>
      <details class="sk-observations"><summary>查看全部样片的风格分析</summary>
        <div class="st-report">${observations(report)}</div></details>
      </section>`;
  }
  function observations(report){
    return [["summary","整体风格"],["visuals","构图与色彩"],["rhythm","剪辑与结构"],["narration","叙述方式"],["differences","样片差异"]]
      .map(([key,label])=>`<b>${label}</b><p>${esc(report[key])}</p>`).join("");
  }
  function recapView(i){
    const r=d.report.recaps[i], task=taskById(d.references[i]);
    const url=task?"/api/tasks/"+encodeURIComponent(task.id):"";
    return `<div class="sk-review">
      <div>${task?`<video id="sk-preview" controls preload="metadata" playsinline poster="${url}/shots/1/frame" src="${url}/preview?original=true"></video>`:""}
        ${task?soundtrack(task):""}</div>
      <div><strong>${esc(task?.title||d.studyTitles[i]||"参考片已移除")}</strong>
        <small> · ${r.transcribed?"采样画面与口播转写":"采样画面"}${!task?" · 原片不可用":""}</small><p>${esc(r.retelling)}</p>
        <div class="sk-moments">${r.moments.map(m=>`<button data-st="seek" data-time="${Number(m.seconds)}" ${task?"":"disabled"}><b>▶ ${Number(m.seconds).toFixed(2)}s</b>${esc(m.caption)}</button>`).join("")}</div>
        <p><b>声音观察</b>　${esc(r.sound)}</p>
        ${r.listening?`<p><b>BGM 听辨</b>　${esc(r.listening)}</p>`:""}
        <small>混音脉冲可能来自口播或音效。弱声指低于 −50 dBFS 的片段。曲目信息仅取自分享页标注。</small>
      </div></div>`;
  }
  function style(){
    const anchor=timing(), strict=anchor.length>0;
    if(!strict&&d.level==="timing")d.level="story";
    const rules=d.report.rules;
    if(d.quick&&!d.skill&&!d.references.length&&d.plan)return `<h3>本机续作</h3><p>画幅可随时切换。进入分镜后，可逐镜调整时长、填写台词和换素材。</p>
      <label>成片画幅<select data-bind="aspect">${[["vertical","9:16 竖屏"],["landscape","16:9 横屏"],["square","1:1 方形"]].map(([k,n])=>option(k,n,d.aspect)).join("")}</select></label>
      <div class="st-actions">${btn("back","← 创作起点")}${btn("resume","继续编辑 "+d.plan.scenes.length+" 镜",true)}</div>`;
    return `${studyView()}<div class="st-split sk-direction">
      <div>${rules?`<div class="st-row"><h3>${d.skill?"已选 Skill":"AI 提炼的 Skill"}</h3>
        ${d.skill?btn("library","更换 Skill"):btn("save-skill","编辑并保存为 Skill")}</div>
        <div class="sk-sheet"><div class="st-row"><strong>${esc(rules.name)}</strong>
          ${d.skill?btn("export-skill","导出 SKILL.md"):""}</div>
          ${skills.rulesView(rules)}
          ${strict?`<div class="sk-meter"><b>逐镜节奏</b>${rhythmBar(anchor,rules.look)}<small>${esc(anchor.join(" / "))} 秒</small></div>`:""}</div>
        ${skills.packFor(d.skill)==="stickman"?`<button class="sk-sample" data-st="stickman-example">
          <img src="/assets/stickman.jpg" alt="红围巾火柴人从犹豫到举起花朵画作">
          <span>打开《从一个点开始》· 6 段动画入库，含可编辑台词 ↗</span></button>
          <button class="mini-button publish" data-st="direct">火柴人导演 · 按主题重新创作 ↗</button>`:""}
        <p>${d.skill?"创作时使用已保存的规则，无需重新读取原片。":"可以直接试用，也可以先编辑并保存到本机，供其他主题使用。"}</p>`:
        `<h3>参考片的风格总结</h3><div class="st-report">${observations(d.report)}</div><p>重新执行 AI 复述即可提炼 Skill。</p>`}
      </div>
      <div><h3>这次想拍什么？</h3>
      ${field("topic","新视频主题",d.topic,'maxlength="300" placeholder="例如：周末骑行穿过老城区"')}
      ${d.report.question?`<div class="st-question">${esc(d.report.question)}</div>`:""}
      <label style="margin-top:12px">补充要求<textarea rows="3" data-bind="notes" maxlength="1500" placeholder="受众、时长、希望保留或避开的细节">${esc(d.notes)}</textarea></label>
      <div class="st-choice">${[["mood","只借鉴氛围","保留色调和语气，重做结构与节奏"],["story","沿用叙事结构","借鉴开头、转折和收尾，重写场景"],["timing",d.skill?"按 Skill 时长逐镜对齐":"逐镜对齐首片",strict?`${anchor.length} 个镜头，共 ${Number(anchor.reduce((a,b)=>a+b,0).toFixed(3))} 秒`:"要求首片 ≤ 30 镜、≤ 180 秒，每镜 0.25–30 秒"]].map(([k,n,h])=>`<label><input type="radio" data-bind="level" name="st-level" value="${k}" ${checked(d.level===k)} ${k==="timing"&&!strict?"disabled":""}><span>${n}<small>${esc(h)}</small></span></label>`).join("")}</div>
      <label>成片画幅<select data-bind="aspect">${[["vertical","9:16 竖屏"],["landscape","16:9 横屏"],["square","1:1 方形"]].map(([k,n])=>option(k,n,d.aspect)).join("")}</select></label></div></div>
      ${d.plan?`<div class="st-note st-row"><span>改画幅不动分镜。新主题和要求会另存草稿，重新排片后才替换内容。</span>${btn("resume","继续编辑 "+d.plan.scenes.length+" 镜")}</div>`:""}
      <div class="st-actions">${btn("back","← 返回创作起点")}
        <div class="st-row">${strict?btn("quick","按节奏排片 · 本机"):""}${btn("plan","AI 生成原创分镜 →",true)}</div>
      </div>`;
  }
  function brief(){
    const {references,report,topic,notes,level,aspect,skill}=d;
    const source=skill?{skill,references:[]}:{references,report:{...report,recaps:[]}};
    return {...source,topic,notes,level,aspect};
  }
  async function makePlan(){
    if(!d.topic.trim())throw Error("请填写这次创作的新主题。");
    if(!cfg.base_url||!(cfg.text||cfg.vision)){openConfig();throw Error("请先设置分镜用的文本或视觉模型。");}
    if(d.plan&&!confirm(`将另起一版，重新生成 ${d.plan.scenes.length} 镜的画面、素材选择、台词和文案。原版保存在「分镜草稿与版本」。继续吗？`))return;
    if(d.plan)await drafts.protect();
    const plan=await studio("plan",brief());
    await loadData();
    drafts.fork();
    if(!library.length&&d.source==="local") d.source="commons_photo";
    d.plan=plan; d.output=null; d.step=2; d.quick=false; d.undoSkill=d.remix=null; found={}; draw(true);
  }

  async function quickPlan(){
    const times=timing();
    if(!times.length)return;
    if(d.plan&&!confirm("将新建空白分镜，重新选择素材、填写台词与文案。原版保存在「分镜草稿与版本」。继续吗？"))return;
    if(d.plan){await drafts.protect();drafts.fork();}
    d.topic=d.topic.trim()||d.report.rules?.name||"节奏试剪";
    d.plan={title:Array.from(d.topic).slice(0,120).join(""),description:"",tags:[],
      scenes:times.map((seconds,i)=>({seconds,start:0,visual:`镜头 ${i+1}`,line:"",keyword:"",material_id:null}))};
    d.output=null;d.level="timing";d.voice=false;d.source="local";d.quick=true;d.undoSkill=d.remix=null;
    found={};uploadRights=false;go(2);
  }


  function addPack(items){
    const ids=new Set(items.map(m=>m.id));
    library=[...items,...library.filter(m=>!ids.has(m.id))];
  }
  async function example(pack="coast"){
    if((d.plan||d.report&&!d.skill||d.references.length||d.links.trim()||d.batch||d.topic||d.notes||d.music)&&
       !confirm("将打开示例。分镜会保存到本机，未保存的复述或分组进度会被替换。继续吗？"))return;
    if(d.plan)await drafts.protect();
    const items=await skills.load();
    const {skill:key,items:media,plan}=await installSkillMaterials(pack);
    const skill=items.find(s=>s.id===key.id&&s.revision===key.revision&&s.material_pack===pack);
    if(!skill)throw Error("找不到配套的内置 Skill，请刷新页面。");
    addPack(media);
    d={...initial(),plan,topic:plan.title,quick:true,subtitles:plan.scenes.some(s=>s.line),level:skill.level,aspect:skill.aspect,
      report:{summary:skill.rules.summary,rules:skill.rules},skill:skills.selection(skill),skillTiming:skill.timing};
    found={};approved=uploadRights=false;
    go(2);
    if(pack==="coast")await audition(null,true);
  }

  async function fillStickman(){
    const {items,skill}=await installSkillMaterials("stickman");
    if(d.skill?.id!==skill.id||d.skill.revision!==skill.revision)throw Error("Skill 已更新，请重新选择。");
    addPack(items);
    let count=0;
    for(const [i,s] of d.plan.scenes.entries()){
      if(s.material_id||!items[i]||items[i].duration_seconds+.0005<s.seconds)continue;
      Object.assign(s,{material_id:items[i].id,start:0});
      count++;
    }
    draw();
    showToast(`已按镜号填入 ${count} 段动画，原选材与台词已保留。`);
  }

  async function audition(preferred=null,autoPreview=false){
    if(d.plan.scenes.some(s=>!Number.isFinite(s.seconds)||s.seconds<.25||s.seconds>30||!Number.isFinite(s.start)||s.start<0))
      throw Error("请先检查每镜的时长和素材入点。");
    const items=await skills.load();
    openSkillAudition({draft:d,items,studio,skills,itemById,preferred,autoPreview,apply(item,cut,mode){
      const {skill,skillTiming,level,aspect,remix}=d;
      d.undoSkill={skill,skillTiming,level,aspect,remix:remix||null,rules:d.report.rules||null,
        clips:d.plan.scenes.map(({material_id,seconds,start})=>({material_id,seconds,start}))};
      if(d.report.recaps?.length)d.studyRules??=d.report.rules;
      d.report.rules=item.rules;
      d.skill=skills.selection(item);d.skillTiming=item.timing;d.level=item.level;
      d.remix=mode;d.aspect=cut.aspect;d.plan=cut.plan;d.output=null;
      go(2);
    }});
  }

  function undoAudition(){
    const previous=d.undoSkill;
    if(!previous)return;
    const {clips,rules,...values}=previous;
    Object.assign(d,values);d.report.rules=rules;
    for(const [i,scene] of d.plan.scenes.entries()){
      scene.seconds=clips[i].seconds;
      if(scene.material_id===clips[i].material_id)scene.start=clips[i].start;
    }
    d.output=null;d.undoSkill=null;
    go(2);
  }

  function sceneRow(s,i){
    const m=itemById(s.material_id);
    const hits=found[i]||[];
    return `<section class="st-slide" data-index="${i}">
      <div>${m?(m.duration_seconds?`<video class="${m.height>m.width&&skills.packFor(d.skill)==="stickman"?"st-animation":""}" aria-label="预览镜头 ${i+1}" src="/api/materials/${m.id}/preview" preload="metadata" controls muted playsinline poster="/api/materials/${m.id}/thumb"></video>`:`<img src="/api/materials/${m.id}/thumb" alt="镜头 ${i+1}">`):`<div class="st-placeholder">${String(i+1).padStart(2,"0")}</div>`}
        <label class="st-upload">换素材<input type="file" data-upload="material" accept=".jpg,.png,.jpeg,.mp4,.webm,.mov,.mkv,.m4v,.avi,.ogg,.ogv"></label>
        ${m?`<small>${esc(m.credit||"本机素材")} ${m.source_url&&m.source_url.startsWith("https://")?`<a href="${esc(m.source_url)}" target="_blank" rel="noreferrer">来源 ↗</a>`:""}</small>`:""}</div>
      <div><label>镜头 ${i+1} · 画面提示<textarea data-scene="visual" rows="3">${esc(s.visual)}</textarea></label>
        <label>配音与字幕<textarea data-scene="line" maxlength="120" rows="2">${esc(s.line)}</textarea></label>
        <div class="st-row"><label>时长（秒）<input data-scene="seconds" type="number" step="0.001" min="0.25" max="30" value="${s.seconds}" ${(d.remix?d.remix==="adapt":d.level==="timing")?"readonly":""}></label>
        ${m?.duration_seconds?`<label>入点（秒）<input data-scene="start" type="number" step="0.001" min="0" value="${s.start}"></label>`:""}</div></div>
      <div><label>检索词<input data-scene="keyword" maxlength="100" value="${esc(s.keyword)}"></label>
        <label>本机素材库<select data-scene="material_id"><option value="">尚未选用素材</option>${library.map(item=>option(item.id,item.name+(item.duration_seconds?` · ${item.duration_seconds.toFixed(1)} 秒`:""),s.material_id)).join("")}</select></label>
        <div class="st-row" style="margin-top:10px">${btn("fetch",m?"重新获取":"获取此镜素材")}</div>
        ${hits.length?`<label>在线候选<select data-hit><option value="">选择并入库</option>${hits.map(item=>option(item.id,item.name)).join("")}</select></label>`:""}
        <small>${m?.duration_seconds && s.seconds+s.start>m.duration_seconds+.0005?"素材时长不足，请更换或提前入点。":""}</small></div>
    </section>`;
  }
  const publisher = createDistribution({studio, sync:async task=>{
    tasks=tasks.map(v=>v.id===task.id?task:v);
    if(d.output===task.id&&d.step===3)draw();
    await refreshTasks();
  }});
  const {receipts,targets} = publisher;
  window.studioDelivery=publisher.open;
  window.distributionCard=publisher.card;
  function panel(){
    const total=d.plan.scenes.reduce((n,s)=>n+s.seconds,0);
    const count=d.plan.scenes.filter(s=>itemById(s.material_id)).length;
    const sources=[["local","本机素材库 · 文件名"],["commons_video","Commons 视频"],["commons_photo","Commons 图片"],["pexels","Pexels 视频"],["image","AI 生图"],["video","AI 生成视频"]];
    return `<div class="st-row"><h3>${d.quick?"本机排片":"原创分镜"} · ${d.plan.scenes.length} 镜 / ${Number(total.toFixed(3))} 秒</h3><div class="st-row">${btn("next-board","按这版做下一期")}${btn("reload","刷新素材库")}</div></div>
      <div class="st-note st-row sk-try"><div><b>${esc(d.report.rules?.name||"自定义分镜")}</b> · ${skills.lookName(d.report.rules?.look)}调色
        ${d.remix==="adapt"?" · 已适配节奏":d.remix==="look"?" · 保留原时长":""}</div>
        <div class="st-row">${d.undoSkill?btn("undo-skill","撤销换风格"):""}${btn("audition","换 Skill 试剪")}</div></div>
      <div class="st-grid">${field("title","成片标题",d.plan.title,'maxlength="120"')}${field("tags","发布话题",d.plan.tags.join(", "))}</div>
      <label style="margin:12px 0">简介<textarea data-bind="description" rows="2">${esc(d.plan.description)}</textarea></label>
      <div class="st-side"><div class="st-row"><b>已选素材 ${count} / ${d.plan.scenes.length}</b>
        <select class="st-narrow" data-bind="source" aria-label="自动获取方式">${sources.map(([k,n])=>option(k,n,d.source)).join("")}</select>
        <label class="st-upload">${d.quick?"选素材排片":"批量入库"}<input type="file" data-upload="batch" multiple accept=".jpg,.png,.jpeg,.mp4,.webm,.mov,.mkv,.m4v,.avi"></label>
        ${btn("fill","自动补齐素材")}</div>
        ${skills.packFor(d.skill)==="stickman"&&d.plan.scenes.some(s=>!s.material_id)?
          `<div class="st-row"><small>内置的 6 段动画只补时长足够的对应空镜，保留台词和已选素材。</small>${btn("stickman-fill","按镜号补入火柴人动画")}</div>`:""}
        ${d.quick?`<p class="sk-quick">本机排片仅套用时长和调色。先勾选授权，再选一段长视频连续切分，或按文件顺序填入多份素材。保留已选镜头，素材原声默认静音。</p>`:""}
        <small>自动补齐只处理空镜头。在线检索会导入时长足够的首个候选，使用前请核对来源与许可。AI 生成按所配服务计费。</small>
        ${check("uploadRights","我有权导入所选素材，同意按所选方式检索或生成。",uploadRights)}</div>
      ${d.plan.scenes.map(sceneRow).join("")}
      <div class="st-grid st-side"><div><h3>声音与字幕</h3>
      ${d.report.rules?`<p>配乐建议 · ${esc(d.report.rules.music)}</p>`:""}
        ${check("subtitles","将字幕写入画面",d.subtitles)}${check("voice","逐镜 AI 配音 · "+(cfg.speech||"需设置语音模型"),d.voice)}
        <div class="st-row"><label class="st-upload">＋ 背景音乐<input type="file" data-upload="music" accept=".mp3,.wav,.m4a,.flac,.aac,.ogg"></label>${d.music?btn("remove-music","移除音乐"):""}</div>
        <small>${esc(d.musicName||"可选 · MP3、WAV、M4A，最多 32 MB")}</small></div>
        <div><h3>分发</h3>${publisher.controls()}</div></div>
      <div class="st-note st-row"><div><b>进入时间线</b> · <span id="story-captions">${d.subtitles?"逐镜台词作为字幕":"不带入台词"}</span>${d.music?" · 保留背景音乐":""} · 不生成配音</div>
      ${check("originalAudio","保留视频素材原声（仅时间线）",d.originalAudio)}</div>
      <label class="st-check"><input type="checkbox" id="st-final-rights">我已确认所选素材、音乐和文案可用于成片。若仍缺素材，将按上面选定的方式自动获取。</label>
      <div class="st-actions">${btn("back","← 修改创作方向")}${btn("timeline","进入时间线剪辑")}${btn("produce",count<d.plan.scenes.length?"补齐素材并合成 →":"开始合成 →",true)}</div>`;
  }

  function assign(i,m){
    if(!library.some(v=>v.id===m.id))library.unshift(m);
    Object.assign(d.plan.scenes[i],{material_id:m.id,start:0});save();
  }
  async function upload(file){
    const fd=new FormData();fd.append("file",file);fd.append("rights_confirmed","true");
    return api("/api/materials",{method:"POST",body:fd});
  }
  const fetchStock = id => post("/api/stock/import",{id,rights_confirmed:true});
  async function getScene(i){
    if(!uploadRights)throw Error("请先确认素材导入或生成授权。");
    const s=d.plan.scenes[i];
    const fits=m=>m.duration_seconds==null||m.duration_seconds+.0005>=s.seconds;
    let item;
    if(["image","video"].includes(d.source)){
      if(!cfg[d.source])throw Error("请先设置所选画面生成模型。");
      item=await studio("generate",{kind:d.source,prompt:s.visual,seconds:s.seconds,aspect:d.aspect});
    }else if(d.source==="local"){
      const used=new Set(d.plan.scenes.map(v=>v.material_id));
      const words=s.keyword.toLowerCase().trim().split(/\s+/).filter(Boolean);
      const candidates=library.filter(m=>fits(m)&&!used.has(m.id)).map(m=>({
        m,score:words.filter(w=>m.name.toLowerCase().includes(w)).length
      })).filter(h=>h.score>0||!words.length).sort((a,b)=>b.score-a.score);
      item=candidates[0]?.m;
    }else{
      const hits=await post("/api/stock/search",{source:d.source,query:s.keyword});
      const used=new Set(d.plan.scenes.map(v=>itemById(v.material_id)?.source_url));
      found[i]=hits.filter(fits);
      const candidate=found[i].find(m=>!used.has(m.source_url));
      if(candidate)item=library.find(m=>m.source_url===candidate.source_url)||await fetchStock(candidate.id);
    }
    if(!item||!fits(item))throw Error(`第 ${i+1} 镜没有合适素材，请修改检索词、换来源或手动选用。`);
    assign(i,item);
  }
  async function fill(){
    if(!uploadRights)throw Error("请先确认素材导入或生成授权。");
    const errors=[];
    for(const [i,s] of d.plan.scenes.entries()){
      if(itemById(s.material_id))continue;
      say(`正在获取镜头 ${i+1} / ${d.plan.scenes.length} 的素材，请保留此页…`);
      try{await getScene(i);}
      catch(e){errors.push(e.message);if(["image","video"].includes(d.source))break;}
    }
    if(errors.length){draw();throw Error(errors.join(" "));}
  }
  async function produce(){
    if(!$("#st-final-rights").checked)throw Error("请确认素材、音乐和文案授权。");
    const dest=targets(body);
    if(!d.plan.title.trim())throw Error("请填写成片标题。");
    if(d.voice&&(!cfg.speech||!cfg.voice))throw Error("请先配置配音模型和音色。");
    for(const [i,s] of d.plan.scenes.entries()){
      if(!s.visual.trim()||s.seconds<.25||s.seconds>30||!Number.isFinite(s.seconds))throw Error(`请检查第 ${i+1} 镜的画面与时长。`);
    }
    const missing=d.plan.scenes.filter(s=>!itemById(s.material_id)).length;
    if(missing&&dest.targets.length&&["commons_video","commons_photo","pexels"].includes(d.source)){
      await fill();draw();throw Error("已补齐在线素材，请核对各镜头来源及许可，再确认分发。");
    }
    if(missing)await fill();
    say("正在创建独立的成片任务…");
    let task;
    try{
      task=await studio("produce",{production:{...brief(),trend:d.trend,level:d.quick&&!d.skill&&!d.references.length?"episode":d.remix||d.level,local_only:d.quick,plan:d.plan,subtitles:d.subtitles,voice:d.voice,music:d.music},rights_confirmed:true,...dest});
    }catch(e){draw();throw e;}
    d.output=task.id;d.step=3;tasks.unshift(task);save();draw(true);await refreshTasks();
  }
  function result(t){
    if(!t)return `<p>找不到这条成片记录，可返回分镜重新合成。</p>${btn("back","返回分镜")}`;
    const ready=!!t.file_path;
    return `<div class="st-finish">
      <div>${ready?`<video controls playsinline preload="metadata" src="/api/tasks/${encodeURIComponent(t.id)}/preview"></video>`:`<div class="st-placeholder">${esc(stageNames[t.stage])}</div>`}</div>
      <div><div class="eyebrow">${esc(stageNames[t.stage])}</div>
        <h3>${esc(t.title)}</h3><p>${esc(t.description)}</p>
        ${t.last_error?`<div class="st-warning">${esc(t.last_error)}</div>`:""}
        ${receipts(t)||'<p>仅保存在本机，尚未分发。</p>'}
          ${ready&&!busyStage(t.stage)?`<div class="st-row"><a href="/api/tasks/${encodeURIComponent(t.id)}/preview" download="${esc(t.title)}.mp4">下载成片 ↓</a>${btn("cut-result","时间线剪辑")}${btn("send","选择平台分发",true)}</div>`:""}
        ${t.deliveries?.length&&!busyStage(t.stage)?btn("receipts","查看分发记录"):""}</div></div>
      <div class="st-actions">${btn("back","← 回到分镜")}${btn("next-board","按这版做下一期")}<a href="#tasks">查看任务队列</a>${btn("new","新建创作")}</div>`;
  }


  function draw(scroll=false){
    clearTimeout(monitor);
    if(!d.plan)d.undoSkill=d.remix=null;
    const max=d.output?3:d.plan?2:d.report?1:0;
    d.step=Math.max(0,Math.min(d.step,max));
    steps.innerHTML=["创作起点",d.report?.recaps?.length?"复述与 Skill":"风格与主题","分镜与素材","成片与分发"].map((name,i)=>`<button data-step="${i}" ${i===d.step?'aria-current="step"':""} ${i>max?"disabled":""}><b>${i<d.step?"✓":"0"+(i+1)}</b>${name}</button>`).join("");
    body.innerHTML=trendCredit(d.trend,true)+[ingest,style,panel,()=>result(taskById(d.output))][d.step]();
    if(d.step===3&&busyStage(taskById(d.output)?.stage)){
      const poll=async()=>{
        try{
          const id=d.output,t=await api("/api/tasks/"+encodeURIComponent(id));
          if(d.output!==id||d.step!==3)return;
          const old=taskById(id);
          tasks=tasks.map(row=>row.id===id?t:row);
          if(t.updated_at!==old?.updated_at)draw();
          else if(busyStage(t.stage))monitor=setTimeout(poll,2000);
        }catch(e){say(e.message,true);}
      };
      monitor=setTimeout(poll,1600);
    }
    if(scroll)$("#studio").scrollIntoView({block:"start"});
    save();
  }
  function go(to){say();d.step=to;draw(true);}
  steps.onclick=e=>{const b=e.target.closest("button");if(b&&!b.disabled)go(Number(b.dataset.step));};
  function edit(e){
    const el=e.target, k=el.dataset.bind, s=el.dataset.scene, i=Number(el.closest("[data-index]")?.dataset.index);
    if(k){
      const value=el.type==="checkbox"?el.checked:el.value;
      if(k==="rights")approved=value;
      else if(k==="uploadRights")uploadRights=value;
      else if(["title","description","tags"].includes(k)){
        d.plan[k]=k==="tags"?value.split(/[,，#＃]/).map(t=>t.trim()).filter(Boolean):value;
      }else{
        if(d[k]!==value && ["links","transcribe","listen"].includes(k)){
          invalidate();steps.querySelectorAll("button").forEach((b,i)=>b.disabled=i>0);
          $("#st-batch").hidden=true;
        }
        if(d.plan&&d[k]!==value&&["topic","level","notes","aspect"].includes(k)){
          if(k!=="aspect"&&!el.dataset.forked){
            drafts.fork(); el.dataset.forked="1";
          }
          d.output=null;
          steps.querySelectorAll("button").forEach((b,i)=>b.disabled=i>2);
        }
        d[k]=value;
        if(k==="subtitles")$("#story-captions").textContent=value?"逐镜台词作为字幕":"不带入台词";
      }
    }
    if(s){
      const scene=d.plan.scenes[i];
      scene[s]=el.type==="number"?el.valueAsNumber:el.value;
      if(s==="material_id"){scene.start=0;draw();}
      if(s==="keyword")delete found[i];
    }
    save();
  }
  body.oninput=edit;
  body.onchange=e=>{
    const el=e.target, idx=Number(el.closest("[data-index]")?.dataset.index);
    if(el.id==="st-local-ref"&&el.value) {
      if(d.references.length>=limit)return say(`最多选择 ${limit} 条参考视频。`,true);
      d.references.push(el.value);invalidate();draw();
    }
    if(d.step===2)publisher.changed(body,el);
    if(el.hasAttribute("data-hit")&&el.value)run("正在下载素材…",async()=>{
      if(!uploadRights)throw Error("请先确认素材导入授权。");
      assign(idx,await fetchStock(el.value)); draw();
    });
    if(el.dataset.upload&&el.files.length){
      const files=[...el.files];el.value="";
      run("正在导入本机素材…",async()=>{
        if(el.dataset.upload==="refs")return addRefs(files);
        if(!uploadRights)throw Error("请先确认素材导入授权。");
        if(el.dataset.upload==="music"){
          const fd=new FormData();fd.append("file",files[0]);
          d.music=(await studio("music",fd)).id;d.musicName=files[0].name;
        }else{
          const added=[],errors=[];
          for(const file of files){
            try {
              const item=await upload(file);
              if(el.dataset.upload==="material")assign(idx,item);
              else { library.unshift(item);added.push(item); }
            }catch(error){errors.push(`${file.name} · ${error.message}`);}
          }
          if(d.quick&&added.length){
            const count=placeInOrder(d.plan.scenes,added,itemById);
            const n=d.plan.scenes.filter(s=>!itemById(s.material_id)).length;
            showToast(`已填入 ${count} 镜。${n?`还缺 ${n} 镜，请补充时长足够的素材。`:"素材已配齐。"}`);
          }
          if(errors.length){draw();throw Error(errors.join(" ｜ "));}
        }
        draw();
      });
    }
  };
  body.onclick=e=>{
    const b=e.target.closest("[data-st]");if(!b)return;
    const id=b.dataset.id;
    say();
    switch(b.dataset.st){
      case "reload":return run("正在刷新…",async()=>{await Promise.all([loadData(),skills.load()]);draw();});
      case "library":return skills.open();
      case "audition":return run("正在读取 Skill…",audition);
      case "example":return run("正在载入示例插画…",example);
      case "stickman-example":return run("正在载入火柴人分镜…",()=>example("stickman"));
      case "direct":return window.openDirector(d.topic);
      case "stickman-fill":return run("正在载入火柴人动画…",fillStickman);
      case "undo-skill":return undoAudition();
      case "studies":return studies.open();
      case "save-study":return run("正在保存复述…",saveStudy);
      case "reset-batch":d.batch=null;return draw();
      case "use":return skills.use(id);
      case "local":return run("正在检查参考片…",()=>analyze(true));
      case "local-skill":return run("正在提炼本机镜头节奏…",()=>editReferenceSkill(true));
      case "save-skill":return run("正在整理时长表…",()=>editReferenceSkill(false));
      case "export-skill":return run("正在导出…",()=>skills.download(d.skill.id));
      case "recap":{
        body.querySelectorAll("[data-st=recap]").forEach(tab=>tab.setAttribute("aria-pressed",String(tab===b)));
        $("#sk-recap").innerHTML=recapView(Number(b.dataset.index));return;
      }
      case "seek":{
        const video=$("#sk-preview");if(!video)return;
        video.currentTime=Number(b.dataset.time);
        video.play().catch(()=>say("浏览器无法播放这条视频，请在任务队列查看关键帧。",true));return;
      }
      case "settings":return openConfig();
      case "manage-accounts":return publisher.accounts();
      case "remove":d.references=d.references.filter(t=>t!==id);invalidate();return draw();
      case "first":d.references=[id,...d.references.filter(t=>t!==id)];invalidate();return draw();
      case "import":return run("正在获取视频…",async()=>{if(!d.links.trim())throw Error("请先粘贴抖音视频链接。");await addRefs();});
      case "analyze":return run("正在检查参考片…",analyze);
      case "plan":return run("正在生成新主题的分镜与台词…",makePlan);
      case "quick":return run("正在准备分镜…",quickPlan);
      case "resume":return go(2);
      case "next-board":return run("正在保留原分镜…",()=>nextBoard(d,d.draft.group));
      case "fill":return run("正在匹配素材…",async()=>{await fill();draw();});
      case "fetch":return run("正在获取素材…",async()=>{try{await getScene(Number(b.closest("[data-index]").dataset.index));}finally{draw();}});
      case "remove-music":d.music=null;d.musicName="";return draw();
      case "produce":return run("正在校验分镜与素材…",produce);
      case "cut-result":return window.openTimeline({kind:"task",id:d.output});
      case "timeline":return run("正在打开本机时间线…",async()=>{
        if(d.plan.scenes.some(s=>!itemById(s.material_id)))throw Error("请先补齐分镜素材。");
        if(d.voice&&!confirm("直接剪辑将使用现有素材，不会生成 AI 配音。如要保留配音，请先合成后再剪。继续打开时间线？"))return;
        const markers=skills.actions(d.skill,d.plan.scenes);
        await window.openTimeline({kind:"storyboard",markers,plan:d.plan,aspect:d.aspect,look:d.report.rules?.look||"natural",subtitles:d.subtitles,music:d.music,original_audio:d.originalAudio});
      });
      case "receipts":return run("正在查询发布记录…",()=>window.studioDelivery(taskById(d.output),"receipts"));
      case "send":return window.studioDelivery(taskById(d.output),"dispatch");
      case "back":return go(d.step-1);
      case "new":return run("正在保存分镜…",async()=>{await drafts.protect();d=initial();found={};approved=uploadRights=false;go(0);});
    }
  };
  window.studioCard=t=>`<div class="material-entry"><div><strong>${t.production.local_only?"本机排片":"AI 原创成片"} · ${t.production.plan.scenes.length} 镜</strong>
    <span>${t.production.level==="episode"?"本机续作":t.production.skill?`Skill · ${esc(t.production.report.rules?.name)} v${t.production.skill.revision}`:`${t.production.references.length} 条参考片`} · ${t.production.voice?"已选配音":"无配音"} · ${t.production.subtitles?"已选字幕":"无字幕"}</span></div>
    </div>
    <details class="shot-details"><summary>创作方案与素材来源</summary>
    ${trendCredit(t.production.trend)}
    ${t.production.report.rules?skills.rulesView(t.production.report.rules):`<p>${esc(t.production.report.summary)}</p>`}<ol>${t.production.plan.scenes.map((s,i)=>`<li>${s.seconds} 秒 · ${esc(s.visual)}<br>${esc(s.line)} · ${esc(t.montage?.clips[i]?.name)} ${creditLine(t.montage?.clips[i]||{})}</li>`).join("")}</ol></details>`;
  Promise.allSettled([studio("settings").then(markSettings),loadData(),skills.load()]).then(results=>{
    draw();
    const failed=results.find(r=>r.status==="rejected");
    if(failed)say(failed.reason.message,true);
  });
})();
