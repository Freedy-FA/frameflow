"use strict";

// A measured draft is deliberately limited to shot lengths, aspect and sound.
// The caller reviews the suggested direction before anything enters the library.
function measuredSkill(tasks,timing) {
  const analyses=tasks.map(t=>t.analysis);
  const aspectOf=a=>a.width===a.height?"square":a.width>a.height?"landscape":"vertical";
  const counts=new Map();
  for(const a of analyses){
    const value=aspectOf(a);
    counts.set(value,(counts.get(value)||0)+1);
  }
  const aspect=[...counts].sort((a,b)=>b[1]-a[1])[0][0];
  const orientation={square:"方形",landscape:"横屏",vertical:"竖屏"}[aspect];
  const total=secondsSum(timing), first=timing[0], last=timing.at(-1);
  const pace=total/timing.length<1.6?"快剪":total/timing.length>4?"慢叙事":"节奏剪辑";
  const shortest=Math.min(...timing), longest=Math.max(...timing);
  const hold=timing.indexOf(longest)+1;
  const sounds=analyses.filter(a=>a.has_audio);
  const pulses=sounds.map(a=>a.audio?.pulse_bpm).filter(Boolean);
  const lo=Math.min(...pulses), hi=Math.max(...pulses);
  let music="优先保留自然声或留白。需要配乐时，选择可授权使用的伴奏，避免盖过人声。";
  if(!sounds.length) music="以静音画面传达信息，靠切换画面形成节奏，配乐可留空。";
  else if(pulses.length) music="混音中检测到的脉冲约 "+(lo===hi?lo:lo+"–"+hi)+" BPM，可能包含口播和音效。选择授权配乐时，试听重拍与切点是否协调。";
  const single=timing.length===1;
  const structure=single?"用一个连续镜头完成呈现，让主体的变化带动叙事。":
    "开场用 "+first+" 秒交代主体，"+(timing.length>2?"中间用动作或视角变化推进，":"")+"结尾留 "+last+" 秒展示结果。";
  const rhythm=timing.length+" 镜共 "+total+" 秒。"+(shortest===longest?"每镜停留 "+first+" 秒。":
    "短镜头用 "+shortest+" 秒衔接动作，第 "+hold+" 镜停留 "+longest+" 秒，承载重点。");
  return {aspect,timing,level:"timing",references:tasks.map(t=>t.id),measured:true,
    rules:{name:orientation+pace+" · "+timing.length+" 镜",look:"natural",
      summary:single?"开场直接展示主体，在同一场景内完成一次变化。":"用第一个画面点明主题，按时长表安排信息密度，给重点画面留足时间。",
      structure,rhythm,visuals:"采用"+orientation+"构图，主体放在可见区域内，给字幕留出空间。"+(single?"":"相邻镜头保持动作或视线衔接。"),
      narration:shortest<1.5?"短镜头留白，将完整的一句话放在停留较久的画面上。":"让每个画面只表达一个重点，口播和字幕在画面切换前收束。",music}};
}

function secondsSum(times) {
  return Number(times.reduce((a,b)=>a+b,0).toFixed(3));
}

// Keep manual in-points. Adjacent pieces of one continuous take stay contiguous
// after retiming, even if the first piece starts in the middle of the file.
function recutScenes(scenes,times,itemById) {
  const result=[];
  for(const [i,scene] of scenes.entries()){
    const previous=scenes[i-1], item=itemById(scene.material_id);
    let start=scene.start;
    if(item?.duration_seconds!=null && previous?.material_id===scene.material_id &&
       Math.abs(previous.start+previous.seconds-scene.start)<.0005){
      start=Number((result[i-1].start+result[i-1].seconds).toFixed(3));
    }
    result.push({...scene,seconds:times[i],start});
  }
  return result;
}

// Only explicit preview requests create temporary movies. Changing selections,
// closing the dialog or cancelling the preview releases the decoders and URLs.
function openSkillAudition({draft,items,studio,skills,itemById,preferred,autoPreview,apply}) {
  const dialog=document.querySelector("#st-audition");
  const esc=escapeHtml;
  const select=q=>dialog.querySelector(q);
  const scenes=draft.plan.scenes;
  const aspectName={vertical:"9:16",landscape:"16:9",square:"1:1"};
  const oldLook=draft.report.rules?.look||"natural";
  const current={aspect:draft.aspect,look:oldLook,plan:draft.plan};
  const initial=items.find(t=>t.id===preferred)||items.find(t=>t.id!==draft.skill?.id&&t.timing.length)||items[0];
  const samples=scenes.filter(s=>itemById(s.material_id));
  const strip=samples.length?Array.from({length:Math.min(7,samples.length)},(_,i)=>{
    const j=Math.round(i*(samples.length-1)/Math.max(1,Math.min(6,samples.length-1)));
    return `<img alt="" src="/api/materials/${esc(samples[j].material_id)}/thumb">`;
  }).join(""):"";
  const card=(side,label)=>`<section data-side="${side}">
    <div class="sk-ab-title"><b>${side}</b><strong>${label}</strong></div>
    <div data-meter></div><div data-screen></div>${strip?`<div class="sk-ab-stills" aria-label="素材缩略图">${strip}</div>`:""}</section>`;
  dialog.innerHTML=`<header class="editor-heading"><div><h2 id="st-compare-title">换 Skill 试剪</h2>
    <small>${esc(draft.plan.title)} · 保留 ${scenes.length} 个镜头的素材、顺序和文案</small></div>
    <button class="icon-button" data-dismiss aria-label="关闭试剪">×</button></header>
    <div class="sk-ab-prefs"><label>试用的 Skill<select data-pick>
      ${items.map(t=>`<option value="${esc(t.id)}" ${t===initial?"selected":""}>${esc(t.rules.name)} · ${skills.lookName(t.rules.look)}${t.timing.length?" · "+t.timing.length+" 镜":""}</option>`).join("")}
      </select></label>
      <label>应用范围<select data-scope><option value="adapt">节奏和调色</option><option value="look">仅调色</option></select></label>
      <label>成片画幅<select data-frame><option value="keep">保留 ${aspectName[draft.aspect]}</option><option value="skill">使用 Skill 画幅</option></select></label></div>
    <div class="sk-ab-grid">${card("A","当前分镜")}${card("B","试剪分镜")}</div>
    <div class="sk-ab-note" data-explain></div>
    <details class="sk-diff"><summary>逐镜对比时长与入点</summary><div data-diff></div></details>
    <div class="st-warning" role="alert" hidden></div>
    <div class="st-row sk-ab-controls">
      <button class="mini-button" data-render>生成对照预览</button>
      <button class="mini-button" data-play hidden>▶ 同时播放</button>
      <small role="status">本机静音预览，仅显示画面，不生成成片任务。</small></div>
    <footer class="st-row"><button class="mini-button" data-dismiss>取消</button>
      <button class="st-main" data-apply disabled>应用到当前分镜</button></footer>`;
  const pick=select("[data-pick]"), scope=select("[data-scope]"), frame=select("[data-frame]");
  const render=select("[data-render]"), play=select("[data-play]"), commit=select("[data-apply]");
  const status=select("[role=status]"), warning=select("[role=alert]");
  const screens=[...dialog.querySelectorAll("[data-screen]")];
  let version=0, request=null, candidate=null, selected=null, previousUrl=null;
  const media=[null,null];

  function notice(msg=""){
    warning.textContent=msg;warning.hidden=!msg;
  }
  function stop(){
    request?.abort();request=null;
    for(const [i,el] of screens.entries()){
      const v=el.querySelector("video");
      if(v){v.pause();v.removeAttribute("src");v.load();}
      el.replaceChildren();
      if(media[i]&&media[i]!==previousUrl)URL.revokeObjectURL(media[i]);
      media[i]=null;
    }
    play.hidden=true;
    render.textContent="生成对照预览";
    status.textContent="本机静音预览，仅显示画面，不生成成片任务。";
  }
  function close(){
    version++;
    stop();
    if(previousUrl)URL.revokeObjectURL(previousUrl);
    previousUrl=null;
    dialog.replaceChildren();
    dialog.onclose=null;
  }
  dialog.onclose=close;
  dialog.querySelectorAll("[data-dismiss]").forEach(b=>b.onclick=()=>dialog.close());

  function meter(side,cut,title,scale){
    const t=cut.plan.scenes.map(s=>s.seconds);
    const sum=secondsSum(t);
    select(`[data-side=${side}] strong`).textContent=title;
    select(`[data-side=${side}] [data-meter]`).innerHTML=`
      <div class="sk-ab-total"><b>${sum} 秒</b><span>${aspectName[cut.aspect]} · ${skills.lookName(cut.look)}</span></div>
      <div class="sk-bar-track"><div style="width:${100*sum/scale}%">${rhythmBar(t,cut.look)}</div></div>`;
  }
  async function change(reset=false){
    const token=++version;
    stop();notice();
    selected=items.find(t=>t.id===pick.value);
    if(reset)scope.value=selected.timing.length?"adapt":"look";
    scope.options[0].disabled=!selected.timing.length;
    frame.options[1].textContent="使用 Skill · "+aspectName[selected.aspect];
    commit.disabled=render.disabled=true;
    candidate=null;
    select("[data-explain]").textContent="正在计算切点…";
    try{
      const n=scenes.length, m=selected.timing.length;
      const adapt=scope.value==="adapt";
      const timing=adapt?await studio("skills/rhythm",{skill:skills.selection(selected),shots:n}):scenes.map(s=>s.seconds);
      if(token!==version||!dialog.open)return;
      const next=adapt?recutScenes(scenes,timing,itemById):scenes.map(s=>({...s}));
      candidate={aspect:frame.value==="keep"?draft.aspect:selected.aspect,look:selected.rules.look,plan:{...draft.plan,scenes:next}};
      const max=Math.max(secondsSum(scenes.map(s=>s.seconds)),secondsSum(timing));
      meter("A",current,draft.report.rules?.name||"当前分镜",max);
      meter("B",candidate,selected.rules.name,max);
      const moves=next.filter((s,i)=>s.start!==scenes[i].start).length;
      const missing=[],short=[];
      const rows=next.map((s,i)=>{
        const item=itemById(s.material_id), old=scenes[i];
        const insufficient=item?.duration_seconds!=null && s.start+s.seconds>item.duration_seconds+.0005;
        if(!item)missing.push(i+1);
        if(insufficient)short.push(i+1);
        return `<tr ${insufficient?'class="sk-short"':""}><td>${i+1}</td><td>${esc(item?.name||"未选素材")}</td>
          <td>${old.seconds} → ${s.seconds}</td><td>${item?.duration_seconds!=null?old.start+" → "+s.start:"—"}</td></tr>`;
      }).join("");
      select("[data-diff]").innerHTML=`<table><thead><tr><th>镜头</th><th>素材</th><th>时长 / 秒</th><th>入点 / 秒</th></tr></thead><tbody>${rows}</tbody></table>`;
      let explanation=!adapt?(m?"保留时长与入点。":"这项 Skill 没有时长表，仅应用调色。"):
        n===m?"按 Skill 的时长表逐镜切换。":`将 Skill 的 ${m} 镜节奏适配到现有 ${n} 镜。`;
      if(adapt&&Math.abs(secondsSum(timing)-secondsSum(selected.timing))>.001)explanation+="已按每镜 0.25–30 秒限制调整总时长。";
      if(moves)explanation+=` 同一段视频的 ${moves} 个连续入点随切点调整。`;
      select("[data-explain]").textContent=explanation+" 保留台词，全程在本机完成。";
      if(short.length)notice("第 "+short.join("、")+" 镜素材不够长。可选「仅调色」，或先换较长的素材。");
      else if(missing.length)status.textContent="还有 "+missing.length+" 镜缺素材，可先应用，补齐后再预览。";
      commit.disabled=!!short.length;
      render.disabled=!!(short.length||missing.length);
    }catch(e){
      if(token===version){notice(e.message);select("[data-explain]").textContent="请重新选择 Skill 或刷新素材库。";}
    }
  }
  async function movie(cut,signal){
    const r=await fetch("/api/studio/skills/preview",{method:"POST",signal,
      headers:{"Content-Type":"application/json","X-Frameflow":"studio"},body:JSON.stringify(cut)});
    if(!r.ok)throw Error((await r.json().catch(()=>null))?.error||"试剪失败，请检查分镜和素材。");
    const blob=await r.blob();
    signal.throwIfAborted();
    return URL.createObjectURL(blob);
  }
  render.onclick=async()=>{
    if(request){stop();return;}
    stop();notice();
    const active=new AbortController();
    request=active;
    render.textContent="取消预览";
    status.textContent="FFmpeg 正在本机试剪…";
    try{
      await Promise.all([current,candidate].map(async(cut,i)=>{
        const url=i===0&&previousUrl?previousUrl:await movie(cut,active.signal);
        if(active.signal.aborted){if(url!==previousUrl)URL.revokeObjectURL(url);return;}
        if(!i)previousUrl=url;
        media[i]=url;
        const video=document.createElement("video");
        video.muted=video.controls=video.playsInline=true;
        video.setAttribute("aria-label",i?"试剪预览":"当前预览");
        video.src=url;
        screens[i].replaceChildren(video);
      }));
      if(request!==active)return;
      play.hidden=false;
      render.textContent="重新预览";
      status.textContent="静音预览 · 不含字幕和混音，按各自时长结束。";
    }catch(e){
      if(request===active){stop();notice(e.message);}
    }finally{if(request===active)request=null;}
  };
  play.onclick=()=>{
    const videos=screens.map(el=>el.querySelector("video"));
    for(const v of videos)v.currentTime=0;
    Promise.all(videos.map(v=>v.play())).catch(e=>{
      if(dialog.open&&videos.every(v=>v.isConnected))notice("当前浏览器不能同时播放，请分别预览。");
    });
  };
  pick.onchange=()=>change(true);
  frame.onchange=scope.onchange=()=>change();
  commit.onclick=()=>{
    if(!candidate||commit.disabled)return;
    apply(selected,candidate,scope.value);
    dialog.close();
  };
  dialog.showModal();
  dialog.scrollTop=0;
  change(true).then(()=>{
    if(autoPreview&&dialog.open&&version===1&&!render.disabled)render.click();
  });
}
