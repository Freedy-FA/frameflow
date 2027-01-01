"use strict";

// Rust owns every edit, timing calculation, history entry and export. The
// browser keeps ephemeral selection, a scrub view and one preview per revision.
(() => {
  const dialog=document.createElement("dialog");
  dialog.id="timeline-editor";
  dialog.setAttribute("aria-label","时间线剪辑");
  document.body.append(dialog);
  const $=q=>dialog.querySelector(q);
  const esc=escapeHtml;
  const fps=30, root="/api/studio/timelines";
  const headers={"X-Frameflow":"studio"};
  const studio=(url,body)=>api(url,body===undefined?{headers}:body instanceof FormData?
    {headers,method:"POST",body}:{method:"POST",headers:{...headers,"Content-Type":"application/json"},body:JSON.stringify(body)});
  const request=(suffix="",body)=>studio(root+suffix,body);
  const route=(part="")=>"/"+project.id+part;
  const aspect={vertical:"9:16 竖屏",square:"1:1 方形",landscape:"16:9 横屏"};
  const looks={natural:"自然",vivid:"鲜明",soft:"柔和",mono:"黑白"};
  const fits={cover:"裁满画布",contain:"完整画面 · 黑边",blur:"完整画面 · 模糊背景"};
  const transitions={cut:"直切",dissolve:"叠化",wipe:"擦除",slide:"左推",smooth_up:"上推",fade_black:"黑场",fade_white:"闪白",pixelize:"像素化",circle:"圆形展开"};
  const styles={classic:"经典白字",gold:"金色描边",box:"黑底白字",mint:"薄荷绿"};
  const layers={text:"标题",overlay:"画中画",sound:"音频"};
  const titles={opening:"片头标题",chapter:"章节标题",lower_third:"人物条",highlight:"重点标注"};
  const plates={plain:"透明",ink:"墨黑",moss:"松绿",sun:"明黄"};
  const effects={none:"无",fade:"淡化",left:"从左侧",right:"从右侧",top:"从上方",bottom:"从下方"};
  const seconds=n=>Number((n/fps).toFixed(3));
  const frame=v=>Math.round(Number(v)*fps);
  const pad=n=>String(n).padStart(2,"0");
  const time=n=>`${pad(Math.floor(n/1800))}:${pad(Math.floor(n/30)%60)}:${pad(n%30)}`;
  const choices=(map,k)=>Object.entries(map).map(([v,t])=>`<option value="${v}" ${v===k?"selected":""}>${t}</option>`).join("");
  const btn=(a,text,extra="",cls="")=>`<button type="button" data-ed="${a}" class="${cls}" ${extra}>${text}</button>`;
  const file=(action,label,accept,multiple="")=>`<label class="ed-file">${label}<input type="file" data-file="${action}" accept="${accept}" ${multiple}></label>`;
  const mediaId=m=>m.task||m.material||m.music;
  const url=m=>m.task?`/api/tasks/${encodeURIComponent(m.task)}/preview?original=true`:`/api/materials/${encodeURIComponent(m.material)}/preview`;
  const asset=m=>project.assets.find(a=>mediaId(a.media)===mediaId(m));
  const doc=()=>project.timeline;
  const total=()=>project.frames;
  const clip=()=>doc().clips[chosen];
  const base=i=>doc().clips.slice(0,i).reduce((v,c)=>v+c.frames,0);
  const focused=()=>layerIndex>=0?doc().layers[layerIndex]:clip();
  const selected=()=>chosen+1;
  const mutedBtn=(a,t,disabled)=>btn(a,t,disabled?"disabled":"");
  let project=null,items=[],tasks=[],chosen=0,layerIndex=-1,head=0,scale=1;
  let tab="properties",sourceTab="library",query="",busy=false,dirty=false,proposal=null,question="",useModel=false;
  let previewUrl=null,controller=null,drag=null,observer=null,showResult=false,epoch=0;
  let playing=false,animation=0;
  let monitor=null,precise=false,ripple=true,loop=false,rangeIn=null,rangeOut=null;
  let speechGroups=[],mustKeep=new Set(),cutUnit="speech";
  let selectedLines=new Set(),draftView=null,assembly=null,compare=null;
  let silence={min_ms:500,edge_ms:100,threshold_db:-45};
  let prior=[],priorCount=0,priorRounds=[],savedTrials=[],includeDialogue=false;
  let pendingSource=null,sourceScan=null,recording=null;
  let keyClipboard=[];
  const pickedMedia=new Map();
  const locked=()=>layerIndex>=0&&focused()?.locked;
  const clamp=(v,a,b)=>Math.max(a,Math.min(b,v));
  const range=()=>rangeIn!=null||rangeOut!=null?{start:rangeIn??0,end:rangeOut??total()}:null;
  const inside=n=>n>=base(chosen)&&n<base(chosen+1);
  const point=(c,at)=>c.markers?.find(m=>m.at===at);
  const points=()=>doc().clips.flatMap((c,i)=>(c.markers||[]).map(m=>({...m,i,frame:base(i)+m.at})));
  const current=()=>{let a=0;for(const [i,c] of doc().clips.entries()){if(head<a+c.frames)return {i,at:head-a,c};a+=c.frames;}return null;};
  let lineFilter="",lineDraft=null;
  let phrase=null,batchWords=null;
  let speechLanguage="zh";
  const transcript=()=>project.transcript;
  const lineAt=at=>transcript().findIndex(l=>l.start<=at&&at<l.end);
  const waves=new Map();
  let waveRequest=null;
  function message(msg="",err=false){
    const el=$("#ed-message");
    if(el){el.textContent=msg;el.classList.toggle("ed-error",err);}
    else if(msg)showToast(msg,err);
  }
  async function run(msg,fn){
    if(busy)return;
    busy=true;
    dialog.setAttribute("aria-busy","true");
    message(msg);
    const gen=epoch;
    try{await fn(); if(gen===epoch && $("#ed-message")?.textContent===msg)message();}
    catch(e){if(e.name!=="AbortError"&&gen===epoch)message(e.message,true);}
    finally{if(gen===epoch){busy=false;dialog.removeAttribute("aria-busy");}}
  }
  function discard(){
    if(dirty&&!confirm("有未应用的修改。放弃这些修改？"))return false;
    if(draftView){draftView=null;scrub();}
    dirty=false;
    lineDraft=null;
    return true;
  }
  function stop(){
    cancelAnimationFrame(animation);
    monitor?.stop();
    $("#ed-movie")?.pause();
    playing=false;
    if($("#ed-play"))$("#ed-play").textContent="▶ 播放";
  }
  function clearPreview(){
    stop();
    if(previewUrl)URL.revokeObjectURL(previewUrl);
    previewUrl=null;
    showResult=false;
    $("#ed-movie")?.removeAttribute("src");
  }
  function cleanup(){
    batchWords?.close();
    phrase?.close();
    recording?.close();
    compare?.close();
    clearStrips();
    closeSource();
    pickedMedia.clear();
    controller?.abort();
    closeAudition();
    waveRequest?.abort();
    waves.clear();
    monitor?.close();monitor=null;
    clearPreview();
    observer?.disconnect();
    project=proposal=null;
    busy=dirty=false;
    dialog.removeAttribute("aria-busy");
    epoch++;
    dialog.replaceChildren();
  }
  function close(){
    if(discard()){
      cleanup();dialog.close();
      if(location.hash.startsWith("#timeline"))window.history.replaceState(null,"",location.pathname+location.search);
    }
  }
  dialog.addEventListener("cancel",e=>{e.preventDefault();close();});
  window.openTimeline=async(seed=null)=>{
    if(dialog.open)return;
    dialog.showModal();
    dialog.innerHTML=`<div class="ed-lobby">${btn("close","关闭")}<p id="ed-message" role="status"></p></div>`;
    await run("正在打开剪辑工程…",()=>seed?load(seed):lobby());
  };
  document.querySelectorAll("[data-editor]").forEach(b=>b.onclick=()=>window.openTimeline());
  async function openLinkedCut(){
    if(dialog.open)return;
    const match=location.hash.match(/^#timeline(?:\/([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}))?$/i);
    if(!match)return;
    await window.openTimeline(match[1]?{project:match[1]}:null);
    if(!project&&match[1]&&dialog.open){
      const reason=$("#ed-message")?.textContent;
      await run("正在读取工程库…",lobby);
      if(reason)message(reason,true);
    }
  }
  window.addEventListener("hashchange",openLinkedCut);
  window.addEventListener("DOMContentLoaded",openLinkedCut);
  const exportName=t=>`${t.edit.timeline.title} · v${t.edit.revision} · ${aspect[t.edit.timeline.aspect].split(" ")[1]}`;
  const sidecars=t=>{
    const subtitle=t.edit.timeline.clips.some(c=>c.caption?.trim()||c.cues?.length);
    const files=[...(subtitle?[["subtitles.srt","字幕 SRT"]]:[]),["shots.tsv","镜头表"],["markers.tsv","动作标记"],["audio.tsv","音轨映射"],["review.txt","核对单"],["project.json","工程 JSON"]];
    return `<details class="ed-handoff"><summary>交接文件 · v${t.edit.revision}</summary><div class="ed-row">
      <button type="button" class="mini-button" data-handoff="zip" data-job="${t.id}">MP4 与交接文件 ZIP ↓</button>
      <button type="button" class="mini-button" data-handoff="portable" data-job="${t.id}">附源素材 ZIP ↓</button>
      ${files.map(([file,label])=>`<button type="button" class="mini-button" data-handoff="${file}" data-job="${t.id}">${label} ↓</button>`).join("")}
      </div><small>与本次剪辑 MP4 同版。换机继续剪，请选择附源素材 ZIP。${subtitle?"字幕仅含主轨台词。":"本版没有主轨台词。"}</small></details>`;
  };
  document.addEventListener("click",async e=>{
    const b=e.target.closest("button[data-handoff]");
    if(!b||b.disabled)return;
    b.disabled=true;
    try{
      const file=b.dataset.handoff,name=b.closest("[data-export-name]").dataset.exportName;
      const portable=file==="portable",zip=file==="zip"||portable;
      if(portable&&!confirm("将附上工程引用的完整素材，包括未剪入的画面、原声、隐藏轨道。请确认有权分享全部素材。继续下载到本机？"))return;
      const res=zip?await fetch("/api/studio/edits/handoff.zip",{
        method:"POST",headers:{...headers,"Content-Type":"application/json"},
        body:JSON.stringify({tasks:b.dataset.job.split(","),include_sources:portable})
      }):await fetch("/api/studio/edits/"+encodeURIComponent(b.dataset.job)+"/handoff/"+encodeURIComponent(file),{headers});
      if(!res.ok)throw Error((await res.json()).error||"无法下载交接文件");
      const mime=zip?"application/zip":file.endsWith(".tsv")?"text/tab-separated-values":
        file==="subtitles.srt"?"application/x-subrip":file==="project.json"?"application/json":"text/plain";
      if(res.status!==200||res.headers.get("content-type")?.split(";")[0].trim().toLowerCase()!==mime||
         res.headers.get("x-frameflow-handoff-tasks")!==b.dataset.job||
         res.headers.get("x-frameflow-include-sources")!==String(portable)){
        await res.body?.cancel();
        throw Error("交接文件与所选任务或源素材范围不符，请重新加载后核对。");
      }
      const blob=await res.blob();
      if(!blob.size)throw Error("交接文件为空，请核对原始成片。");
      download(blob,portable?"zip":file,portable?name+" · 含源素材":name);
    }catch(error){if(dialog.open)message(error.message,true);else showToast(error.message,true);}
    finally{b.disabled=false;}
  });
  function cutSources(t){
    const clips=t.edit.timeline.clips,shots=t.analysis?.shots||[],markers=[];
    let start=0;
    const parts=clips.map((c,i)=>{
      const a=start;start+=c.frames;
      for(const m of c.markers||[])markers.push(`<li>${time(a+m.at)}　${esc(m.text)} · 镜 ${i+1} +${m.at} 帧</li>`);
      return `<li>${time(a)} – ${time(start)}　${seconds(c.frames)} 秒</li>`;
    });
    const visual=shots.map(s=>`<li>${s.start_seconds.toFixed(3)} – ${s.end_seconds.toFixed(3)} 秒</li>`);
    return `<details class="shot-details ed-sources"><summary>分段来源 · 原工程 ${clips.length} 段 · ${markers.length} 个标记</summary>
      <select aria-label="分段来源" data-cut-source><option>原工程分段 · ${clips.length} 段</option><option>画面切点 · ${shots.length?shots.length+" 镜":"待分析"}</option><option>动作标记 · ${markers.length} 个</option></select>
      <ol>${parts.join("")}</ol><ol hidden>${visual.join("")||"<li>请先运行本机拆镜。</li>"}</ol><ol hidden>${markers.join("")||"<li>此版暂无动作标记。</li>"}</ol></details>`;
  }
  document.addEventListener("change",e=>{
    if(e.target.matches("[data-cut-source]"))e.target.closest("details").querySelectorAll("ol").forEach((list,i)=>{list.hidden=i!==e.target.selectedIndex;});
  });
  window.timelineCard=t=>`<div class="material-entry" data-export-name="${esc(exportName(t))}"><div><strong>时间线成片 · ${t.edit.timeline.clips.length} 段</strong>
    <span>版本 ${t.edit.revision} · ${aspect[t.edit.timeline.aspect]} · ${t.edit.timeline.layers.length} 个附加片段</span></div>
    ${t.file_path?`<a class="ed-link" href="/api/tasks/${encodeURIComponent(t.id)}/preview?original=true" download="${esc(exportName(t))}.mp4">下载剪辑 MP4 ↓</a>${sidecars(t)}`:""}
    <button type="button" class="mini-button" data-action="open-project">打开工程</button>
    ${t.file_path&&!busyStage(t.stage)?'<button class="mini-button" type="button" data-action="next-episode">按成片做下一期</button>':""}
    ${t.stage==="rendering"?'<button type="button" class="mini-button" data-action="cancel-edit">取消导出</button>':""}</div>
    ${cutSources(t)}<details class="shot-details"><summary>剪辑素材来源</summary><ul>${t.edit.assets.map(a=>`<li>${esc(a.name)} · ${esc(a.credit||a.source_url||"本机")}</li>`).join("")}</ul></details>`;
  window.cancelTimeline=async id=>{
    const res=await studio("/api/studio/edits/"+id,{});
    showToast(res.cancelled?"已请求取消，工程已保留。":"任务已结束。");
    await refreshTasks();
  };
  async function library(){
    const [materials,all]=await Promise.all([api("/api/materials"),api("/api/tasks")]);
    items=materials.items;
    tasks=all.filter(t=>t.file_path&&!busyStage(t.stage));
  }
  const reuse=createReuseTools({studio,seconds,esc,time,frame,btn,doc,url,project:()=>project,
    stop,change,plan:reviewOps,review:()=>proposal.after});
  async function reviewOps(ops,summary,at,together=false){
    stop();
    const cut=project;
    const next=await request(route(),{revision:cut.revision,ops,dry_run:true});
    if(cut!==project)return;
    proposal={fromLines:true,project_id:project.id,revision:project.revision,ops,summary,before:total(),after:next.frames,
      count:next.timeline.clips.length,at,all:ops.map(op=>({locked:together,
        label:op.op==="edit_line"?`第 ${op.line} 句 · ${transcript()[op.line-1].text} → ${op.text}`:describe(op)}))};
    tab="transcript";fields();
  }
  const episodes=createEpisodeTools({studio,request,stop,url,aspect,styles,looks,seconds,time,esc,
    library:()=>({tasks,items}),refreshLibrary:library,activate:async p=>{
      if(!dialog.open)dialog.showModal();
      try{await library();}catch{showToast("工程已保留，素材库刷新失败。",true);}
      if(!dialog.open)return;
      window.history.replaceState(null,"","#timeline/"+p.id);
      try{display(p,"transcript");}
      catch(error){
        message("工程已保存，打开失败，请刷新页面重试。"+error.message,true);
        console.error(error);
        return;
      }
      message("已新建独立工程 · 可按句试听、校对专名和配画面");
    }});
  window.episodeFromTask=task=>episodes.open({task});
  window.episodeFromTrend=title=>episodes.open({title});
  document.querySelector("[data-start=episode]").onclick=()=>episodes.open();
  document.querySelector("[data-start=speech]").onclick=()=>episodes.open({speech:true});
  async function lobby(){
    stop();
    clearStrips();
    const gen=epoch;
    const [projects]=await Promise.all([request(),library()]);
    if(!dialog.open||gen!==epoch)return;
    clearPreview();
    monitor?.close();monitor=null;
    project=null;
    if(location.hash.startsWith("#timeline/"))window.history.replaceState(null,"","#timeline");
    observer?.disconnect();
    dialog.innerHTML=`<div class="ed-lobby">
      <header><div><div class="eyebrow">frameflow / edit</div><h2>时间线剪辑</h2></div>${btn("close","×",'aria-label="关闭剪辑"',"ed-close")}</header>
      <section class="ed-create"><div><h3>从本机开始</h3><p>可以混剪视频和图片，原文件会保留。所有工程自动保存到本机。</p></div>
      <div class="ed-row">${btn("episode","做下一期")}${btn("speech","剪口播")}${btn("blank","＋ 新建工程","","ed-go")}${file("json","导入工程",".json")}${file("relink","重连工程或交接 ZIP",".zip")}</div></section>
      <div class="ed-lists"><section><h3>最近工程 <small>${projects.length}</small></h3>
        ${projects.map(p=>`<div class="ep-project"><button data-ed="open" data-id="${p.id}"><b>${esc(p.title)}</b><small>${shortDate(p.updated_at)} · ${p.count} 段 · ${time(p.frames)} · v${p.revision}</small></button>${btn("episode","做下一期",`data-from="${p.id}"`)}</div>`).join("")||"<p>新建工程，或从已有任务开始剪辑。</p>"}</section>
        <section><h3>从任务创建 <small>${tasks.length}</small></h3>
        ${tasks.map((t,i)=>`<button data-ed="task" data-n="${i}"><b>${esc(t.title)}</b><small>${shortDate(t.updated_at)} · ${t.edit?"还原导出版本":t.montage?"还原分镜与素材":t.analysis?.shots.length<=120?"按分析结果分镜":"原始视频"}</small></button>`).join("")||"<p>也可以在新工程里直接导入本机素材。</p>"}</section></div>
      <p role="status" id="ed-message"></p></div>`;
  }
  async function load(seed){
    stop();
    const version=epoch;
    await library();
    if(version!==epoch)return;
    const p=seed.project?await request("/"+seed.project):await request("",seed);
    if(version!==epoch)return;
    display(p);
  }
  function display(p,startTab="properties"){
    if(location.hash==="#timeline"||location.hash.startsWith("#timeline/"))window.history.replaceState(null,"","#timeline/"+p.id);
    clearPreview();
    monitor?.close();monitor=null;
    project=p;
    speechGroups=p.speech_groups;mustKeep.clear();cutUnit="speech";
    assembly=null;
    clearStrips();
    pickedMedia.clear();
    prior=[];priorRounds=[];savedTrials=[];selectedLines.clear();draftView=null;includeDialogue=false;
    rangeIn=rangeOut=null;loop=false;
    chosen=head=0;layerIndex=-1;scale=1;dirty=false;
    query=question=lineFilter="";lineDraft=null;tab=startTab;sourceTab=items.length||!tasks.length?"library":"tasks";
    proposal=null;useModel=false;
    shell();
    draw();
    message("空格播放 · S 分割 · I / O 设选区 · M 标记 · Ctrl + Z 撤销");
  }
  function shell(){
    dialog.innerHTML=`<div class="ed-shell">
      <header class="ed-bar">
        ${btn("home","‹ 工程库")}<input id="ed-title" aria-label="工程标题" maxlength="120">
        <small id="ed-version"></small>
        <select id="ed-aspect" aria-label="剪辑画幅"></select>
        ${btn("undo","↶ 撤销",'title="Ctrl + Z"')}${btn("redo","↷ 重做",'title="Ctrl + Shift + Z"')}
        ${btn("versions","版本",'title="保存、比较或恢复命名版本"')}${btn("refresh","重载",'title="从本机重新读取此工程"')}
        ${btn("deliver","导出成片 ↗","","ed-go")}${btn("close","×",'aria-label="关闭剪辑"',"ed-close")}
      </header>
      <div class="ed-work">
        <aside class="ed-bank"><div class="ed-tabs">${btn("library","素材库")}${btn("tasks","任务原片")}</div>
          <div class="ed-tools">${file("materials","＋ 导入视频或图片",".mp4,.m4v,.avi,.mov,.mkv,.webm,.ogv,.ogg,.jpg,.jpeg,.png","multiple")}
          ${btn("stickman","＋ 火柴人动画 · 6 段",'title="载入内置动画，保留时间线和已选素材"')}
          <input id="ed-search" aria-label="搜索剪辑素材" placeholder="搜索名称">
          <div class="ed-row ed-source-actions" hidden>${btn("batch-add","加入主轨","","ed-go")}${btn("batch-reset","清空")}${btn("cutaways","配画面")}</div></div>
          <div id="ed-media"></div></aside>
        <section class="ed-monitor">
          <div class="ed-strip"><select id="ed-quality" aria-label="预览方式">${choices({live:"实时播放",precise:"精确合成"},precise?"precise":"live")}</select>
            ${btn("reviews","画面批注",'title="在当前帧或选区留下批注 (R)"')}
            <span id="ed-mode"></span><span id="ed-res"></span></div>
          <div id="ed-screen"><div id="ed-stage"><div id="ed-raw"></div><div id="ed-pip"></div><div id="ed-letters"></div>
          <video id="ed-movie" playsinline hidden></video></div></div>
          <div class="ed-player">${btn("prev","◀|",'aria-label="上一帧"')}${btn("play","▶ 播放",'id="ed-play" title="播放或暂停（空格）"')}${btn("next","|▶",'aria-label="下一帧"')}
            <span id="ed-clock"></span>${btn("loop","循环",'title="循环播放选区或整片" aria-pressed="false"')}${btn("abort","取消预览","hidden")}</div>
          <input id="ed-range" type="range" min="0" value="0" aria-label="播放位置">
        </section>
        <aside class="ed-inspector"><nav class="ed-tabs">${btn("properties","片段属性")}${btn("add","叠加轨道")}${btn("transcript","文字稿")}${btn("assistant","剪辑助手")}</nav><div id="ed-fields"></div></aside>
      </div>
      <footer class="ed-cut">
        <div id="ed-resize" role="separator" tabindex="0" aria-label="拖动调整时间线高度" aria-orientation="horizontal"></div>
        <div class="ed-actions">
          ${btn("split","✂ 分割",'title="在播放头分割 (S)"')}${btn("left","前移")}${btn("right","后移")}${btn("duplicate","复制")}${btn("delete","删除")}
          <span class="ed-divider"></span>${btn("text","＋ 文字")}${file("sound","＋ 音频",".wav,.mp3,.m4a,.flac,.aac,.ogg")}
          <span class="ed-divider"></span>
          ${btn("mark","⚑ 标记",'title="在播放头添加或编辑标记 (M)"')}${btn("prev-mark","‹",'title="上一标记"') }${btn("next-mark","›",'title="下一标记"')}
          ${btn("range-in","入点 I",'title="以当前帧为首帧"')}${btn("range-out","出点 O",'title="以当前帧为最后一帧"')}
          ${btn("ripple","联动剪除",`aria-pressed="${ripple}" title="剪句、选区、去静音和删除主轨片段时一起剪除未锁定的附加片段"`)}
          <span id="ed-region-tools" hidden>${btn("range-play","▶ 选区")}${btn("range-cut","剪掉")}${btn("range-keep","仅保留")}${btn("range-clear","×",'aria-label="清除选区"')}</span>
          <span class="ed-space"></span><span id="ed-total"></span>
          ${btn("out","−",'aria-label="缩小时间线"')}${btn("fit","适配")}${btn("in","＋",'aria-label="放大时间线"')}
        </div>
        <div class="ed-timeline"><div id="ed-labels"></div><div id="ed-scroll"><div id="ed-tracks"></div></div></div>
        <div class="ed-bottom"><span id="ed-message" role="status"></span><span>30 FPS · 分 : 秒 : 帧</span></div>
      </footer>
    </div>`;
    monitor=new FrameflowMonitor({stage:$("#ed-stage"),asset,url,musicUrl:id=>root+route("/music/"+id),error:msg=>message(msg,true)});
    observer?.disconnect();
    observer=new ResizeObserver(entries=>{
      if(!project||!$("#ed-screen"))return;
      if(entries.some(e=>e.target.id==="ed-screen"))fitScreen();
      if(entries.some(e=>e.target.id==="ed-tracks"))layoutReviewPins($(".ed-reviews"),project.review_pins,total(),time);
    });
    observer.observe($("#ed-screen"));
    observer.observe($("#ed-tracks"));
    $("#ed-movie").addEventListener("ended",()=>{if(playing&&loop){$("#ed-movie").currentTime=(range()?.start||0)/fps;$("#ed-movie").play().catch(()=>stop());}else{stop();seek(total()-1,true);}});
    $("#ed-movie").addEventListener("error",()=>{if(previewUrl){stop();message("浏览器无法播放 H.264，可直接导出后用本机播放器打开。",true);}});
  }
  const source=(item,isTask)=>isTask?{task:item.id}:{material:item.id};
  function thumb(m,at=0){
    if(m.material)return "/api/materials/"+encodeURIComponent(m.material)+"/thumb";
    const t=tasks.find(t=>t.id===m.task);
    const shot=t?.analysis?.shots?.find(s=>frame(s.start_seconds)<=at&&frame(s.end_seconds)>at);
    return shot?`/api/tasks/${encodeURIComponent(t.id)}/shots/${shot.index}/frame`:"";
  }
  function bank(){
    $(".ed-bank .ed-tabs [data-ed=library]").classList.toggle("active",sourceTab==="library");
    $(".ed-bank .ed-tabs [data-ed=tasks]").classList.toggle("active",sourceTab==="tasks");
    const isTask=sourceTab==="tasks";
    $(".ed-tools [data-ed=stickman]").hidden=isTask;
    $("#ed-media").innerHTML=(isTask?tasks:items).map((it,i)=>{
      const name=(isTask?it.title:it.name)||"未命名";
      if(!name.toLowerCase().includes(query.toLowerCase()))return "";
      const m=source(it,isTask),poster=thumb(m),duration=isTask?it.analysis?.duration_seconds:it.duration_seconds;
      return `<article data-source="${i}" draggable="true"><div class="ed-thumb">${poster?`<img loading="lazy" src="${poster}" alt="">`:`<video muted playsinline preload="metadata" src="${url(m)}#t=0.1"></video>`}
        ${btn("pick-source","＋",`title="按点击顺序多选素材" aria-label="选择素材 ${esc(name)}" data-pick="${mediaId(m)}"`)}
        ${isTask||duration?btn("source-range","选段",'title="在原片中设置入出点或识别镜头"'):""}
        <small>${duration?duration.toFixed(1)+" s":isTask?"视频":"图片"}</small></div>
        <b title="${esc(name+" "+(it.credit||""))}">${esc(name)}</b>
        <div class="ed-row">${btn("append","＋ 主轨")}${btn("pip","画中画",clip()?"":"disabled")}${btn("replace","替换",clip()?"":"disabled")}</div></article>`;
    }).join("")||`<p class="ed-note">${query?"没有匹配结果":"暂无素材。可导入本机文件，或从任务原片中选择。"}</p>`;
    highlightMedia();
  }
  function highlightMedia(){
    const ordered=[...pickedMedia.keys()];
    $(".ed-source-actions").hidden=!ordered.length;
    $(".ed-source-actions [data-ed=cutaways]").hidden=!transcript().length&&!points().length;
    if($("#ed-footage"))updateFootage();
    $('[data-ed="batch-add"]').textContent="按顺序添加 "+ordered.length+" 段";
    $$("[data-pick]").forEach(el=>{
      const i=ordered.indexOf(el.dataset.pick);
      el.setAttribute("aria-pressed",i>=0);
      el.textContent=i<0?"＋":String(i+1);
    });
  }
  function fitScreen(){
    const el=$("#ed-screen"),box=$("#ed-stage");
    const ratio={vertical:9/16,square:1,landscape:16/9}[doc().aspect];
    const w=Math.min(el.clientWidth,el.clientHeight*ratio);
    box.style.width=w+"px";
    box.style.height=w/ratio+"px";
    box.style.setProperty("--unit",w/(doc().aspect==="landscape"?1920:1080)+"px");
  }
  const pct=n=>100*n/Math.max(1,total())+"%";
  const strips=new Map(),stripJobs=new Map();
  let stripObserver=null,stripWorker=null;
  const waveKey=c=>[c.mix?.task||mediaId(c.mix?.source||c.media),c.mix?.in_frame??c.in_frame,c.frames,c.speed].join("/");
  function clearStrips(){
    stripObserver?.disconnect();
    stripJobs.clear();
    stripWorker?.abort();
    for(const src of strips.values())URL.revokeObjectURL(src);
    strips.clear();
  }
  function paintPeaks(canvas,data){
    const ctx=canvas.getContext("2d");
    ctx.fillStyle="#275741";
    data.forEach((amp,x)=>{
      const h=Math.max(1,Math.round(amp*16/255));
      ctx.fillRect(x,8-h/2,1,h);
    });
    canvas.hidden=false;
  }
  // Never block playback or an edit on thumbnail generation. Decode only
  // visible clips, one request at a time. Survive timeline redraws on zoom.
  async function loadStrip(row,signal){
    const i=Number(row.dataset.clip),c=doc().clips[i],revision=project.revision;
    const key=[mediaId(c.media),c.in_frame,c.frames,c.speed].join("/");
    const fetchPart=name=>fetch(root+route("/"+name+"/"+(i+1)),{method:"POST",headers:{...headers,"Content-Type":"application/json"},
      body:JSON.stringify({revision}),signal});
    const picture=row.querySelector(".ed-images");
    if(picture&&row.clientWidth>=155){
      if(!strips.has(key)){
        const response=await fetchPart("filmstrip");
        if(response.ok){
          const data=await response.blob();
          signal.throwIfAborted();
          if(strips.size>=120){const first=strips.keys().next().value;URL.revokeObjectURL(strips.get(first));strips.delete(first);}
          strips.set(key,URL.createObjectURL(data));
        }
      }
      if(strips.has(key)){
        picture.src=strips.get(key);picture.hidden=false;
        row.classList.add("has-frames");
      }
    }
    const canvas=row.querySelector("canvas");
    if(!canvas||!row.isConnected||row.clientWidth<70||c.frames*c.speed>1800000)return;
    const audio=waveKey(c);
    if(!waves.has(audio)){
      const response=await fetchPart("waveform");
      if(!response.ok)return;
      const data=await response.json();
      signal.throwIfAborted();
      if(waves.size>=120)waves.clear();
      waves.set(audio,data);
    }
    paintPeaks(canvas,waves.get(audio));
    row.classList.add("has-peaks");
  }
  async function stripsNext(){
    if(stripWorker)return;
    while(stripJobs.size){
      const row=stripJobs.keys().next().value;
      stripJobs.delete(row);
      if(!row.isConnected)continue;
      stripWorker=new AbortController();
      try{await loadStrip(row,stripWorker.signal);}
      catch{/* The static poster and clip labels stay usable without FFmpeg. */}
      finally{stripWorker=null;}
    }
  }
  function watchStrips(){
    stripObserver?.disconnect();stripJobs.clear();
    if(!window.IntersectionObserver)return;
    stripObserver=new IntersectionObserver(entries=>{
      for(const {target,isIntersecting} of entries){
        if(isIntersecting)stripJobs.set(target,true);else stripJobs.delete(target);
      }
      stripsNext();
    },{root:$("#ed-scroll"),rootMargin:"80px"});
    for(const row of $$(".ed-part"))stripObserver.observe(row);
  }
  function tracks(){
    const d=doc(),n=total(),contain=$("#ed-tracks");
    contain.style.width=scale*100+"%";
    const interval=n/Math.max(2,Math.floor(contain.clientWidth/90));
    const step=[1,2,5,10,15,30,60,90,150,300,450,900,1800,3600,5400,9000,18000,27000].find(v=>v>=interval)??54000;
    let ruler="";
    for(let i=0;i<n;i+=step)ruler+=`<i style="left:${pct(i)}">${time(i)}</i>`;
    const region=range();
    if(region)ruler+=`<span class="ed-region" style="left:${pct(region.start)};width:${pct(region.end-region.start)}"></span>`;
    ruler+=points().map(m=>btn("goto-mark","⚑",`data-frame="${m.frame}" title="${esc(time(m.frame)+" "+m.text)}" style="left:${pct(m.frame)}"`,"ed-flag")).join("");
    $("#ed-region-tools").hidden=!region;
    if(region)$('[data-ed="range-play"]').textContent=`▶ ${seconds(region.end-region.start)} 秒`;
    let pos=0;
    const rows=d.clips.map((c,i)=>{
      const a=asset(c.media);
      const poster=thumb(c.media,c.in_frame);
      const at=pos;pos+=c.frames;
      return `<button draggable="true" data-clip="${i}" style="left:${pct(at)};width:${pct(c.frames)}" class="ed-part ${i===chosen&&layerIndex<0?"picked":""}" title="${esc(a.name)} · ${seconds(c.frames)} 秒">
        ${poster?`<img class="ed-poster" src="${poster}" alt="" loading="lazy">`:""}
        ${a.frames!=null?'<img class="ed-images" alt="" hidden>':""}
        ${c.volume&&(c.mix||a.has_audio)?'<canvas hidden width="600" height="16" class="ed-peaks"></canvas>':""}
        <span>${pad(i+1)}　${esc(a.name)}<small>${seconds(c.frames)}s　${i&&c.transition!=="cut"?transitions[c.transition]:""} ${c.motion?"运镜":""} ${c.speed===100?"":c.speed/100+"×"} ${c.volume?"":"静音"}</small></span>
        ${(c.keys||[]).map(k=>`<b class="ed-key-dot" data-knot="${k.at}" title="关键帧 · ${time(at+k.at)} · ${k.camera.zoom}%" style="left:${100*k.at/c.frames}%"></b>`).join("")}
        <i data-trim="left"></i><i data-trim="right"></i></button>`;
    }).join("");
    const captions=transcript().map((l,i)=>btn("locate-line",esc(l.text),
      `data-line="${i+1}" title="${esc(l.text)}" style="left:${pct(l.start)};width:${pct(l.end-l.start)}"`)).join("");
    let title='<div class="ed-rule">时间</div><div class="ed-mainrow">主轨</div><div>字幕</div>';
    let extra="";
    const pins=project.review_pins||[];
    const reviews=$('[data-ed="reviews"]');
    reviews.textContent="画面批注"+(pins.length?" · "+pins.filter(r=>!r.resolved).length:"");
    reviews.disabled=!n&&!pins.length;
    if(pins.some(r=>!r.stale)){
      title+="<div>批注</div>";
      extra+='<div class="ed-lane ed-reviews"></div>';
    }
    // Stack overlaps rather than obscuring selectable regions.
    for(const [kind,name] of Object.entries(layers)){
      const levels=[];
      d.layers.map((l,i)=>({l,i})).filter(({l})=>l.content.kind===kind).sort((a,b)=>a.l.start-b.l.start).forEach(({l,i})=>{
        let lane=l.start<n&&levels.find(r=>r.end<=l.start);
        if(!lane){lane={end:0,html:""};levels.push(lane);}
        const c=l.content;
        const label=c.text||c.audio_role||(c.voice?"旁白":(c.cover?"配画 · ":"")+asset(c.media)?.name);
        const hidden=l.start>=n;
        const partial=l.start+l.frames>n;
        lane.end=l.start+l.frames;
        lane.html+=`<button data-layer="${i}" class="${i===layerIndex?"picked":""} ${partial?"ed-over":""} ${l.locked?"pinned":""} ${l.hidden?"ed-inactive":""}"
          style="left:${hidden?"0":pct(l.start)};width:${hidden?"100%":pct(Math.min(n-l.start,l.frames))}" title="${esc(label)}">
          ${l.locked?"锁定 · ":""}${l.hidden?"已关闭 · ":""}${partial?(hidden?"超出主轨 · ":"截至片尾 · "):""}${esc(label)}${c.duck?" · 避让":""}
          ${animationBands(l,n)}
          ${l.locked||hidden?"":'<i data-edge="left"></i><i data-edge="right"></i>'}</button>`;
      });
      levels.forEach(l=>{title+=`<div>${name}</div>`;extra+=`<div class="ed-lane ed-${kind}">${l.html}</div>`;});
    }
    $("#ed-labels").innerHTML=title;
    contain.innerHTML=`<div class="ed-rule">${ruler}</div>
      <div class="ed-mainrow">${rows||"<span>从左侧添加视频或图片，也可以拖入素材</span>"}</div>
      <div class="ed-lane ed-text">${captions}</div>${extra}<div id="ed-needle"></div>`;
    $("#ed-scroll").onscroll=()=>{$("#ed-labels").style.transform=`translateY(-${$("#ed-scroll").scrollTop}px)`;};
    layoutReviewPins($(".ed-reviews"),pins,n,time);
    $("#ed-scroll").onscroll();
    $("#ed-total").textContent=d.clips.length+" 段 · "+seconds(n)+" 秒";
    watchStrips();
    position();
    buttons();
  }
  function buttons(){
    const no=!clip(),layer=layerIndex>=0;
    const at=head-(layer?focused().start:base(chosen));
    const disabled={undo:!project.undo,redo:!project.redo,delete:!focused()||locked(),duplicate:no||locked(),split:no||locked()||at<=0||at>=focused()?.frames,
      left:no||locked()||(layer?layerIndex:chosen)===0,right:no||locked()||(layer?layerIndex>=doc().layers.length-1:chosen>=doc().clips.length-1),play:no,prev:no||head<=0,next:no||head>=total()-1,
      in:scale>=64,out:scale<=1,deliver:no,text:no,mark:no,"prev-mark":!points().length,"next-mark":!points().length,
      "range-in":no,"range-out":no};
    $('[data-ed="left"]').textContent=layer?"下移一层":"前移";
    $('[data-ed="right"]').textContent=layer?"上移一层":"后移";
    Object.entries(disabled).forEach(([action,state])=>{const b=$(`[data-ed="${action}"]`);if(b)b.disabled=state;});
  }
  function position(){
    $("#ed-clock").textContent=time(head)+" / "+time(total());
    $("#ed-range").max=Math.max(0,total()-1);
    $("#ed-range").value=head;
    $("#ed-needle").style.left=pct(head);
    if($("#ed-key-at")&&clip()){
      const at=head-base(chosen);
      const current=clip().keys?.some(k=>k.at===at);
      $("#ed-key-at").textContent=inside(head)?time(at):"段外";
      const save=$('[data-ed="save-key"]');
      save.disabled=!inside(head);
      save.textContent=current?"更新关键帧":"写入关键帧";
      $('[data-ed="remove-key"]').disabled=!current;
      const form=$("#ed-key-form");
      if(!dirty&&inside(head)&&form.dataset.at!==String(at)){
        const cam=FrameflowMonitor.camera(clip(),at);
        for(const k of ["zoom","x","y"])form.querySelector('[name="key_'+k+'"]').value=Math.round(cam[k]);
        form.dataset.at=at;
      }
    }
    if($("#ed-lines")){
      const active=lineAt(head)+1;
      const list=$("#ed-lines");
      if(list.dataset.now!==String(active)){
        list.dataset.now=active;
        list.querySelector("[aria-current]")?.removeAttribute("aria-current");
        const row=list.querySelector(`[data-row="${active}"]`);
        if(row){
          row.setAttribute("aria-current","true");
          if(playing&&row.offsetHeight>0&&(row.offsetTop<list.scrollTop||row.offsetTop+row.offsetHeight>list.scrollTop+list.clientHeight))
            list.scrollTop=Math.max(0,row.offsetTop-30);
        }
      }
    }
    if($("#ed-wave-head")&&clip())$("#ed-wave-head").style.left=Math.max(0,Math.min(100,100*(head-base(chosen))/clip().frames))+"%";
    const scroll=$("#ed-scroll"),x=scroll.scrollWidth*head/Math.max(1,total());
    if(x>scroll.scrollLeft+scroll.clientWidth||x<scroll.scrollLeft)scroll.scrollLeft=Math.max(0,x-scroll.clientWidth*.33);
  }
  function scrub(){
    $("#ed-mode").textContent=showResult?"合成 · 含混音":precise?"播放时合成":"即时取景";
    $("#ed-mode").title="实时模式近似显示转场、调色、字体和声音。精确合成使用导出时的效果。";
    $("#ed-movie").hidden=!showResult;
    if(showResult)return;
    monitor.draw(draftView||doc(),head,transcript()[lineAt(head)],playing,layerIndex);
  }
  function seek(n,track=false){
    head=Math.min(Math.max(0,total()-1),Math.max(0,Math.round(n)));
    if(showResult&&!playing)$("#ed-movie").currentTime=head/fps;
    if(track&&total()){
      const i=doc().clips.findIndex((c,i)=>head<base(i)+c.frames);
      const retainLayer=layerIndex>=0&&head>=focused().start&&head<focused().start+focused().frames;
      if(i>=0&&!retainLayer&&(i!==chosen||layerIndex>=0)&&!dirty){
        chosen=i;layerIndex=-1;
        if(tab!=="transcript"&&tab!=="assistant"){
          if(tab!=="deliver")fields();
        }
        $$(".picked").forEach(b=>b.classList.remove("picked"));
        $(`.ed-part[data-clip="${i}"]`)?.classList.add("picked");
      }
    }
    position();buttons();scrub();
  }
  const $$=q=>dialog.querySelectorAll(q);
  async function waveform(){
    waveRequest?.abort();
    const canvas=$("#ed-wave");
    if(!canvas)return;
    const c=clip(),key=waveKey(c);
    let data=waves.get(key);
    if(!data){
      waveRequest=new AbortController();
      try{
        const res=await fetch(root+route("/waveform/"+selected()),{method:"POST",headers:{...headers,"Content-Type":"application/json"},
          body:JSON.stringify({revision:project.revision}),signal:waveRequest.signal});
        if(!res.ok)throw Error("原声音波不可用");
        data=await res.json();
        if(!canvas.isConnected)return;
        if(waves.size>=120)waves.clear();
        waves.set(key,data);
      }catch(e){
        if(canvas.isConnected&&e.name!=="AbortError")canvas.parentNode.replaceWith("原声波形不可用");
        return;
      }
    }
    const ctx=canvas.getContext("2d");
    ctx.fillStyle="#49735e";
    data.forEach((amp,x)=>{const h=Math.max(1,amp/255*80);ctx.fillRect(x,40-h/2,1,h);});
    position();
  }
  async function renderPreview(ops,endpoint="/preview",saved_revision){
    const current=new AbortController(),cancel=$('[data-ed=abort]');
    const {signal}=current;
    controller=current;
    cancel.hidden=false;
    try{
      const response=await fetch(root+route(endpoint),{method:"POST",headers:{...headers,"Content-Type":"application/json"},
        body:JSON.stringify({revision:project.revision,ops,saved_revision}),signal});
      if(!response.ok)throw Error((await response.json()).error||"无法生成预览");
      if(saved_revision!=null&&response.headers.get("x-frameflow-saved-revision")!==String(saved_revision)){
        throw Error("预览与所选命名版本不符，请重载工程。");
      }
      const data=await response.blob();
      signal.throwIfAborted();
      return URL.createObjectURL(data);
    }finally{
      cancel.hidden=true;
      if(controller===current)controller=null;
    }
  }
  function closeAudition(){
    const box=$("#ed-audition");
    if(!box)return;
    const movie=box.querySelector("video");
    movie.pause();
    URL.revokeObjectURL(movie.src);
    box.close();
    box.remove();
  }
  // Review the actual retained intervals. A camera change within one
  // continuous sentence is not a new dialogue join.
  function reviewWindows(plan){
    if(plan.ops.length!==1||plan.ops[0].op!=="assemble"||plan.ops[0].padding)return [];
    const op=plan.ops[0],rows=transcript(),chosen=new Set(op.lines);
    const kept=op.speech?op.speech.groups.filter(g=>chosen.has(g[0])):op.lines.map(n=>[n]);
    const windows=[];
    const add=(a,b)=>{
      const last=windows.at(-1);
      if(last&&last[1]>=a)last[1]=Math.max(last[1],b);
      else windows.push([a,b]);
    };
    add(0,Math.min(plan.after,fps));
    let at=0,prev=null;
    for(const g of kept){
      const a=rows[g[0]-1].start,b=rows[g.at(-1)-1].end;
      if(prev!==null&&prev!==a)add(Math.max(0,at-fps),Math.min(plan.after,at+fps));
      at+=b-a;prev=b;
    }
    add(Math.max(0,at-fps),at);
    return at===plan.after&&windows.length>1?windows:[];
  }
  async function audition(saved=null){
    stop();
    const here=project,plan=saved?null:proposal;
    const src=await renderPreview(plan?.ops,"/preview",saved?.revision);
    if(project!==here||(!saved&&proposal!==plan)){URL.revokeObjectURL(src);return;}
    const box=document.createElement("dialog");
    box.id="ed-audition";
    const title=saved?"命名版本预览":"建议预览";
    const info=saved?`v${saved.revision} · ${esc(saved.name)} · ${seconds(saved.frames)} 秒 · 只读`:
      `${plan.count} 段 · ${seconds(plan.after)} 秒 · 尚未保存`;
    box.setAttribute("aria-label",title);
    box.innerHTML=`<header class="ed-row"><h3>${title}</h3><small>${info}</small></header>
      <video controls playsinline autoplay></video>
      <div class="ed-row">${saved?btn("back-to-plan","返回版本"):btn("back-to-plan","返回检查")+btn("accept-plan","应用全部","","ed-go")}</div>`;
    const video=box.querySelector("video"),windows=saved?[]:reviewWindows(plan);
    if(windows.length){
      const tools=document.createElement("div");
      tools.className="ed-row";
      tools.innerHTML='<button type="button" aria-pressed="true">首尾与剪口</button><button type="button" aria-pressed="false">完整播放</button><small>首尾各 1 秒，剪口前后各 1 秒</small>';
      video.before(tools);
      const [highlights,full]=tools.querySelectorAll("button");
      let index=0;
      const choose=on=>{
        index=on?0:-1;
        highlights.setAttribute("aria-pressed",String(on));
        full.setAttribute("aria-pressed",String(!on));
        video.currentTime=0;video.play().catch(()=>{});
      };
      highlights.onclick=()=>choose(true);
      full.onclick=()=>choose(false);
      const step=()=>{
        if(!video.isConnected||video.paused)return;
        if(index>=0&&!video.seeking&&video.currentTime*fps>=windows[index][1]){
          if(index+1===windows.length){video.pause();return;}
          video.currentTime=windows[++index][0]/fps;
        }
        ticket=requestAnimationFrame(step);
      };
      let ticket=0;
      video.onplay=()=>{
        cancelAnimationFrame(ticket);
        if(index>=0&&video.currentTime===0)index=0;
        step();
      };
    }
    video.src=src;
    box.oncancel=e=>{e.preventDefault();closeAudition();};
    dialog.append(box);
    box.showModal();
  }
  async function play(until=null,explicitStart=null,tryLayer=false){
    if(playing){stop();seek(head);return;}
    if(!total()||dirty&&!tryLayer){message("请先应用属性修改。",true);return;}
    const rendered=precise&&!tryLayer;
    const region=until==null?range():null;
    const first=explicitStart??region?.start??0;
    const last=until??region?.end??total();
    if(head<first||head>=last||explicitStart!=null||head===last-1&&last-first>1&&until==null)head=first;
    const video=$("#ed-movie");
    if(rendered){
      if(!previewUrl){
        previewUrl=await renderPreview();
        video.src=previewUrl;
      }
      showResult=true;
      seek(head);
      await video.play();
      if(!video.isConnected)return;
    }else{
      showResult=false;
      monitor.start();
      message(tryLayer?"动效试看 · 没有写入工程":"实时播放 · 转场和最终混音请用「精确合成」检查");
    }
    playing=true;
    $("#ed-play").textContent="Ⅱ 暂停";
    let startTime=performance.now(),from=head,drawn=-1;
    function update(){
      if(!playing)return;
      let next=Math.floor(rendered?video.currentTime*fps:from+(performance.now()-startTime)*fps/1000);
      if(next>=last){
        if(!loop||until!=null){stop();seek(last-1);return;}
        next=from=first;startTime=performance.now();
        if(rendered)video.currentTime=first/fps;
      }
      head=clamp(next,first,last-1);
      if(head!==drawn){
        drawn=head;
        position();
        if(!rendered)scrub();
      }
      animation=requestAnimationFrame(update);
    }
    update();
  }
  function num(k,label,v,min=0,max=1800,step="any"){
    return `<label>${label}<input type="number" name="${k}" value="${v}" min="${min}" max="${max}" step="${step}" required></label>`;
  }
  const xy=c=>num("x","水平位置 %",c.x,0,100,1)+num("y","垂直位置 %",c.y,0,100,1);
  const volume=c=>num("volume","音量 %",c.volume,0,200,1);
  const timing=c=>num("frames","时长（秒）",seconds(c.frames),.033);
  const start=c=>num("in_frame","素材入点（秒）",seconds(c.in_frame),0,1000000);
  const textarea=(key,label,text,n)=>`<label>${label}<textarea rows="2" name="${key}" maxlength="${n}">${esc(text)}</textarea></label>`;
  function roleField(c,media,placeholder){
    const prefix=media.music?"A":media.task?"T":"M";
    return `<label>声音角色 · ${prefix}-${esc(mediaId(media).slice(0,8))}<input type="text" name="audio_role" maxlength="32" value="${esc(c.audio_role||"")}" placeholder="${placeholder}"></label>`;
  }
  function copyTools(c){
    const knots=c.motion&&c.frames>1?[0,...(c.keys||[]).map(k=>k.at),c.frames-1]:[];
    if(!knots.length&&!keyClipboard.length)return "";
    return `<div class="ed-key-copy">
      ${knots.length?`<small>勾选要复用的取景</small>
        <div class="ed-row">${knots.map(at=>`<label class="ed-check"><input type="checkbox" data-copy-key="${at}" checked>${at===0?"起点":at===c.frames-1?"终点":time(at)}</label>`).join("")}</div>
        ${btn("copy-keys","复制所选取景")}`:""}
      <div id="ed-key-paste">${pasteTools()}</div>
    </div>`;
  }
  function pasteTools(){
    if(!keyClipboard.length)return "";
    return `<small>已复制 ${keyClipboard.length} 个取景 · 相距 ${keyClipboard.at(-1).at} 帧</small>
      <div class="ed-row">${btn("paste-keys","粘到播放头") }
      ${keyClipboard.length>1?btn("fit-keys","适配整段"):""}${btn("clear-keys","清空复制")}</div>
      <small>粘贴保留间距并避开首尾。整段适配会按片长缩放，仅适用于没有运镜的片段。先对比再应用。</small>`;
  }
  function clipFields(c){
    const a=asset(c.media);
    return `<h3>片段 ${pad(selected())} <small>${a.frames?seconds(a.frames)+" 秒可用":"静态画面"}</small></h3>
      <p class="ed-note">${esc(a.name)}${a.credit?" · "+esc(a.credit):""}</p>
      ${(a.has_audio||c.mix)&&c.frames*c.speed/100<=18000?
      '<div class="ed-wave" title="片段原声波形 · 点击定位"><canvas id="ed-wave" width="600" height="80" aria-label="片段原声波形"></canvas><i id="ed-wave-head"></i></div>':""}
      <div class="ed-grid">
        ${a.frames?start(c):""}${timing(c)}${num("speed","速度 %",c.speed,50,200,1)}${volume(c)}
        ${num("fade_in","淡入（秒）",seconds(c.fade_in),0,3)}${num("fade_out","淡出（秒）",seconds(c.fade_out),0,3)}
      </div>
      ${c.mix||a.has_audio?roleField(c,c.mix?.source||c.mix||c.media,c.mix?"绑定音轨，如 口播":"原声"):""}
      ${c.mix?'<label class="ed-check"><input name="detach_mix" type="checkbox">解除绑定的声音，切换至素材原声</label>':!a.has_audio?'<small>此素材没有原声</small>':""}
      ${c.cues?.length?btn("transcript","在文字稿中编辑分句字幕"):textarea("caption","跟随片段的字幕",c.caption,240)}
      ${chosen>0?`<div class="ed-grid"><label>入场转场<select name="transition">${choices(transitions,c.transition)}</select></label>
        ${num("transition_frames","转场帧数",c.transition_frames,1,60,1)}</div><small>衔接前段尾帧，实际最多占本段一半。</small>`:""}
      <div class="ed-grid"><label>调色<select name="look">${choices(looks,c.look)}</select></label>
      ${num("zoom","缩放 %",c.zoom,100,300,1)}${xy(c)}</div>
      <label>画面适配<select name="fit">${choices(fits,c.fit)}</select></label>
      <label class="ed-check"><input type="checkbox" name="mirror" ${c.mirror?"checked":""}>水平镜像</label>
      <details class="ed-block" ${Object.values(c.grade).some(Boolean)?"open":""}><summary>精细调色</summary>
      ${[["brightness","亮度",50],["contrast","对比度",100],["saturation","饱和度",100]].map(([k,label,max])=>
        `<label class="ed-slider">${label}<input type="range" name="grade_${k}" min="-${max}" max="${max}" value="${c.grade[k]}"><output>${c.grade[k]}</output></label>`).join("")}
      ${btn("grade-zero","重置调色")}</details>
      <details class="ed-block" id="ed-key-form" ${c.keys?.length||keyClipboard.length?"open":""}><summary>◆ 运镜关键帧 <small>${c.keys?.length||0} 个中间点</small></summary>
        <p class="ed-note">片内 <b id="ed-key-at"></b> · 移动播放头后调整取景</p>
        <div class="ed-grid ed-triple">${num("key_zoom","缩放 %",c.zoom,100,300,1)}${num("key_x","水平 %",c.x,0,100,1)}${num("key_y","垂直 %",c.y,0,100,1)}</div>
        <div class="ed-row">${btn("save-key","写入关键帧")}${btn("remove-key","移除")}</div>
        ${!c.motion&&c.frames>=5&&c.zoom<300?`<div class="ed-row ed-paths">${btn("path","平滑推近")}${c.frames>=9?btn("path","推近回落"):""}<small>对比后应用</small></div>`:""}
        <div class="ed-row ed-knots">${[0,...(c.keys||[]).map(k=>k.at),...(c.frames>1?[c.frames-1]:[])].map(at=>btn("key-pos",time(at),`data-at="${at}"`)).join("")}</div>
        ${copyTools(c)}
      </details>
      <label class="ed-check"><input type="checkbox" name="animate" ${c.motion?"checked":""}>镜头运动 · 从当前取景移动到片尾</label>
      <div class="ed-grid" id="ed-motion" ${c.motion?"":"hidden"}>
        ${num("end_zoom","终点缩放 %",c.motion?.zoom??Math.min(c.zoom+25,300),100,300,1)}
        ${num("end_x","终点水平 %",c.motion?.x??c.x,0,100,1)}
        ${num("end_y","终点垂直 %",c.motion?.y??c.y,0,100,1)}
      </div>
      <small>仅修改速度时，自动换算片段时长。</small>`;
  }
  function animationBands(l,n){
    const a=l.animation;
    if(!a||l.start>=n)return "";
    const span=a.span??l.frames,last=span-1,cap=Math.floor(last/2);
    const offset=a.offset||0,len=Math.min(l.frames,n-l.start);
    function band(first,end,phase){
      const x=Math.max(0,first-offset),y=Math.min(len,end-offset);
      if(y<=x)return "";
      return `<b class="ed-fx-band" style="left:${100*x/len}%;width:${100*(y-x)/len}%" aria-hidden="true" data-phase="${phase}"></b>`;
    }
    return (a.enter!=="none"?band(0,Math.min(cap,a.enter_frames),"in"):"")+
      (a.exit!=="none"?band(span-Math.min(cap,a.exit_frames),span,"out"):"");
  }
  function animationFields(l){
    const a=l.animation||{};
    const exitEffects={none:"无",fade:"淡化",left:"向左侧",right:"向右侧",top:"向上方",bottom:"向下方"};
    const edge=(name,title,frames)=>`<label>${title}<select name="fx_${name}">${choices(name==="enter"?effects:exitEffects,a[name]||"none")}</select></label>
      ${num("fx_"+name+"_frames",title+"帧数",a[name+"_frames"]??frames,1,60,1)}`;
    return `<section class="ed-block ed-fx"><div class="ed-row"><strong>入场与退场</strong>${btn("try-layer","▶ 试看")}</div>
      <div class="ed-grid">${edge("enter","入场",12)}${edge("exit","退场",9)}</div>
      ${a.span!=null?`<label class="ed-check"><input type="checkbox" name="fx_restart">从本段起点重新播放动效</label>
      <small>保留原动效第 ${a.offset+1}–${a.offset+l.frames} 帧。修改动效或时长后重新计时。</small>`:"<small>每侧最多占片段的一半，保留中间展示帧。</small>"}
    </section>`;
  }
  function layerFields(l){
    const c=l.content;
    return `<h3>${layers[c.kind]} · ${pad(layerIndex+1)}</h3>
      <div class="ed-row">${btn("layer-pin",l.locked?"解锁":"锁定",`aria-pressed="${l.locked}"`)}
      ${btn("layer-toggle",l.hidden?"恢复":c.kind==="sound"?"静音":"隐藏",`aria-pressed="${l.hidden}"`)}</div>
      <fieldset class="ed-layer-props" ${l.locked?"disabled":""}>
      ${c.media?`<p class="ed-note">${esc(asset(c.media).name)}</p>`:""}
      <div class="ed-grid">${num("start","开始（秒）",seconds(l.start))}${timing(l)}
        ${c.kind!=="sound"?xy(c):volume(c)+num("fade","淡入（秒）",seconds(c.fade),0,10)+num("fade_out","淡出（秒）",seconds(c.fade_out??c.fade),0,10)}
        ${c.kind==="text"?num("size","字号",c.size,20,160,1):asset(c.media).frames?start(c):""}
        ${c.kind==="overlay"?num("width","画宽 %",c.width,5,100,1)+num("opacity","不透明度 %",c.opacity,0,100,1):""}</div>
      ${c.kind==="overlay"?`<label class="ed-check"><input type="checkbox" name="cover" ${c.cover?"checked":""}>铺满画面，保留主轨声音</label>
        <small class="ed-cover-info" ${c.cover?"":"hidden"}>画宽按画布自动适配。水平和垂直位置控制裁切取景。</small>`:""}
      ${c.kind==="text"?textarea("text","文字",c.text,120)+`<label>标题底色<select name="plate">${choices(plates,c.plate||"plain")}</select></label>
        <label class="ed-check"><input type="checkbox" name="yellow" ${c.yellow?"checked":""} ${c.plate==="sun"?"disabled":""}>亮黄色文字（明黄底使用深色字）</label>`:""}
      ${c.kind!=="sound"?animationFields(l):""}
      ${c.kind==="sound"?`${roleField(c,c.media,c.voice?"旁白":c.repeat||c.duck?"配乐":"附加音轨，如 拟音")}<label class="ed-check"><input type="checkbox" name="repeat" ${c.repeat?"checked":""}>循环播放</label>
        <label class="ed-check"><input type="checkbox" name="voice" ${c.voice?"checked":""}>作为旁白，触发配乐避让</label>
        <label class="ed-check"><input type="checkbox" name="duck" ${c.duck?"checked":""} ${c.voice?"disabled":""}>自动避让主轨和旁白</label>`:""}
      </fieldset>
      ${c.kind==="sound"&&!c.voice&&c.volume&&!l.hidden?`<section class="ed-block">
        <strong>配乐重音</strong>
        <label>标记最小间隔<select id="ed-gap">${choices({9:"9 帧 · 0.3 秒",18:"18 帧 · 0.6 秒",30:"30 帧 · 1 秒",60:"60 帧 · 2 秒",90:"90 帧 · 3 秒"}, "18")}</select></label>
        ${btn("accents","检测并试排标记")}
        <p class="ed-note">按这条配乐的强弱变化找切点。试听并应用后，可在素材库按标记配画面。</p></section>`:""}
      <p class="ed-note">${l.locked?"已锁定。联动剪除时保留原位置。":"可拖动边缘裁短，按 S 分割。"}${c.kind==="sound"||c.cover?"":" 在实时画面中可拖动定位。"} 超出主轨的部分不导出。</p>`;
  }
  function describe(op){
    const n="第 "+op.clip+" 段";
    switch(op.op){
      case "highlights":return `第 ${op.line} 句 · ${op.words.length?"高亮 "+op.words.length+" 处":"清除高亮"}`;
      case "move_line":return `第 ${op.line} 句 → ${op.to_end?"片尾":"片头"} · 保留其余音画`;
      case "assemble":return `按第 ${op.lines.join(" → ")} 句组片 · 每侧最多 ${op.padding||0} 帧留白`;
      case "cut_phrases":return `批量剪掉 ${op.cuts.length} 处字词与音画`;
      case "cut_words":return `第 ${op.line} 句 · 剪掉 ${time(op.start)} 至 ${time(op.end)} 的 ${op.end-op.start} 帧音画`;
      case "edit_line":return `第 ${op.line} 句 · ${op.text?"改为「"+op.text+"」":"只删字幕"}`;
      case "cut_range":return `剪掉主轨 ${time(op.start)} 至 ${time(op.end)} · ${seconds(op.end-op.start)} 秒`;
      case "excise":return `剪除 ${op.ranges.length} 个区间 · ${op.ripple?"联动未锁定的附加片段":"仅剪主轨"}`;
      case "slice_at":return `${n} · 识别到 ${op.points.length} 个切点`;
      case "caption_style":return "字幕 · "+(op.style.hidden?"隐藏":styles[op.style.preset]);
      case "mark":return n+" · 标记 "+op.text;
      case "keyframe":return n+" · "+time(op.at)+(op.camera?" 设置取景 "+op.camera.zoom+"%":" 删除关键帧");
      case "paste_keys":return n+" · "+(op.fit?"适配整段":time(op.at)+" 粘贴")+" · "+op.keys.length+" 个取景";
      case "import_srt":return "替换主轨字幕，保留标题和音画";
      case "split":return `${n} · 在 ${seconds(op.at)} 秒分割`;
      case "move":return n+" → 第 "+op.to+" 段";
      case "trim":return `${n} · 去头 ${seconds(op.left)} 秒，去尾 ${seconds(op.right)} 秒`;
      case "duplicate":return "复制"+n;
      case "remove":return "删除"+n;
      case "canvas":return (aspect[op.aspect]||"")+" "+(op.title||"");
      case "title":return `${titles[op.preset]} · ${time(op.start)}　${op.text}`;
      case "erase":return "移除第 "+op.index+" 个附加片段";
      case "layer":{
        const c=op.item.content;
        if(c.kind==="overlay")return `${time(op.item.start)} · ${c.cover?"铺满":"画中画"} · ${footageName(c.media)}`;
        return c.kind==="sound"?`第 ${op.index} 个附加片段 · ${c.duck?"开启":"关闭"}配乐避让`:"添加文字「"+c.text+"」";
      }
      case "set":{
        const names={in_frame:"入点帧",frames:"帧数",speed:"速度 %",volume:"音量 %",look:"调色",transition:"转场",zoom:"缩放 %",x:"水平位置",y:"垂直位置",caption:"字幕",fade_in:"淡入帧",fade_out:"淡出帧"};
        const changes=Object.entries(names).filter(([k])=>op[k]!=null).map(([k,v])=>v+" "+(k==="look"?looks[op[k]]:k==="transition"?transitions[op[k]]:op[k]===""?"清除":op[k]));
        if(op.motion)changes.push(`片尾缩放 ${op.motion.zoom}% · 水平 ${op.motion.x}% · 垂直 ${op.motion.y}%`);
        if(op.fit)changes.push(fits[op.fit]);
        if(op.mirror!=null)changes.push(op.mirror?"水平镜像":"取消镜像");
        if(op.clear_motion)changes.push("取消运镜");
        if(op.grade)changes.push(`亮度 ${op.grade.brightness} · 对比度 ${op.grade.contrast} · 饱和度 ${op.grade.saturation}`);
        if(op.transition_frames!=null)changes.push(`转场 ${op.transition_frames} 帧`);
        return n+" · "+changes.join("，");
      }
      default:return JSON.stringify(op);
    }
  }
  function speechPanel(){
    return `<details id="ed-grouping" class="ed-block"><summary>口播分组 · ${speechGroups.length} 组${mustKeep.size?" · 必留 "+mustKeep.size+" 行":""}</summary>
      <small>分组只影响本次按时长试剪。按句末标点和字幕间隔初分，组内停顿保留。勾选连续行可一起剪，也可用原稿 SRT 校准。</small>
      <div class="ed-row ed-line-tools">${btn("group-bind","一起剪")}${btn("group-break","拆成单行")}${btn("group-require","设为必留")}${btn("group-release","取消必留")}</div>
      <div class="ed-row ed-line-tools">${file("script","映射原稿 SRT",".srt")}${btn("group-reset","还原初分")}${btn("group-assistant","按组试剪","","ed-go")}</div>
      <small>保存试剪方案可保留分组和必留设置。不会合并显示字幕。</small></details>`;
  }
  function groupChange(action){
    const ns=[...selectedLines].sort((a,b)=>a-b);
    if(action==="group-reset"){speechGroups=project.speech_groups;mustKeep.clear();}
    else {
      if(!ns.length)throw Error("请先勾选文字稿里的字幕行。");
      if(action==="group-bind"){
        if(ns.length<2||ns.at(-1)-ns[0]+1!==ns.length)throw Error("一起剪需要勾选至少两行连续字幕。");
        const first=speechGroups.findIndex(g=>g.includes(ns[0])),last=speechGroups.findIndex(g=>g.includes(ns.at(-1)));
        speechGroups=[...speechGroups.slice(0,first),speechGroups.slice(first,last+1).flat(),...speechGroups.slice(last+1)];
      }else if(action==="group-break"){
        speechGroups=speechGroups.flatMap(g=>g.some(n=>selectedLines.has(n))?g.map(n=>[n]):[g]);
      }else for(const n of ns)mustKeep[action==="group-require"?"add":"delete"](n);
    }
    refreshGroups();
  }
  function refreshGroups(){
    const y=$("#ed-lines").scrollTop;
    cutUnit="speech";selectedLines.clear();
    $("#ed-grouping").outerHTML=speechPanel();
    $("#ed-grouping").open=true;
    listLines();$("#ed-lines").scrollTop=y;
    message(`共 ${speechGroups.length} 组，已指定必留 ${mustKeep.size} 行。字幕未改动。`);
  }
  function linePanel(){
    const rows=transcript();
    const bar=proposal?.pool?`<h3>配画试剪 <small>${proposal.byMark?"按标记":"按台词"} · 本机</small></h3>`:`<h3>文字稿 <small>${rows.length} 句 · 本机</small></h3>`;
    if(!total())return bar+'<p class="ed-note">先添加主轨素材，再导入 SRT 或手动添加字幕。</p>';
    if(proposal?.fromLines)return bar+reviewPlan(proposal);
    if(assembly)return bar+assemblyPanel(rows);
    if(lineDraft!==null){
      const l=rows[lineDraft-1],start=l?.start??head;
      const end=l?.end??Math.min(total(),start+60,rows.find(r=>r.start>start)?.start??total());
      return bar+`<form id="ed-line-form" data-line="${lineDraft}">
        ${textarea("text",l?"第 "+lineDraft+" 句":"添加一句",l?.text??"",240)}
        <div class="ed-grid">${num("start","开始（秒）",seconds(start))}${num("end","结束（秒）",seconds(end),.033)}</div>
        <small>时间按整条主轨计算，结束帧不包含在本句中。</small>
        <div class="ed-row"><button type="submit" class="ed-go">保存字幕</button>${btn("reset","返回")}</div>
        ${l?`<div class="ed-row">${btn("clear-line","只删字幕",`data-line="${lineDraft}"`)}${btn("cut-line","剪掉这句音画",`data-line="${lineDraft}"`,"ed-cut-line")}</div>
          <div class="ed-block"><div class="ed-row">${btn("phrase","句内精剪",`data-line="${lineDraft}"`,"ed-go")}${btn("emphasis","手动高亮",`data-line="${lineDraft}"`)}</div>
            <small>选中文字后可剪除音画，或只在指定时段高亮。</small>
            ${l.words?.length?`<div class="ed-row ed-line-tools">${l.words.map((w,i)=>btn("emphasis",esc(Array.from(l.text).slice(w.from,w.to).join("")),`data-line="${lineDraft}" data-word="${i}" title="调整 ${time(w.start)} – ${time(w.end)}"`)).join("")}</div>`:""}</div>
          <div class="ed-block"><b>校准分句</b><p class="ed-note">在字幕中点选断字位置，再将播放头移到断句处。分句和合并只改字幕时间。</p>
          <div class="ed-row ed-line-tools">${btn("split-line","在播放头分句")}${btn("merge-lines","合并下一句",lineDraft>=rows.length?"disabled":"")}</div></div>`:""}
      </form>`;
    }
    const audible=doc().clips.some(c=>c.volume&&(c.mix||asset(c.media).has_audio));
    const style=doc().caption_style;
    return bar+`<div class="ed-row ed-line-tools">${file("srt","导入 SRT",".srt")}${btn("new-line","＋ 添加一句")}${rows.length?btn("transcript-srt","SRT ↓",'title="仅下载主轨字幕，不含叠加标题"'):""}</div>
      ${audible?`<div class="ed-speech">
        <select id="ed-speech-lang" aria-label="语音语言">${choices({zh:"中文",en:"英语",auto:"自动检测"},speechLanguage)}</select>
        ${btn("transcribe","识别主轨语音","","ed-go")}
        <small>仅在本机识别。按当前变速和音量处理，不含附加音轨。</small></div>`:'<small>主轨有声音时可在本机识别语音。</small>'}
      ${reuse.glossary()}
      ${rows.length?`<details id="ed-typography" class="ed-block"><summary>字幕样式 · ${style.hidden?"已隐藏":styles[style.preset]} · 逐词高亮</summary>
        <form id="ed-style-form">
        <select aria-label="字幕预设" name="preset">${choices(styles,style.preset)}</select>
        <div class="ed-grid">${num("size","字号",style.size||(doc().aspect==="vertical"?62:52),24,120,1)}${num("bottom","距底部 %",style.bottom,2,85,1)}</div>
        <label class="ed-check"><input type="checkbox" name="hide" ${style.hidden?"checked":""}>隐藏字幕，保留文字稿</label>
        <div class="ed-row"><button class="ed-go" type="submit">应用样式</button>${btn("reset","还原")}</div></form>
        <div class="ed-row ed-line-tools">${btn("highlights","本机逐词高亮")}${btn("clear-highlights","清除高亮",rows.some(l=>l.words)?"":"disabled")}</div>
        <small>处理已勾选的句子，未勾选时处理全部。自动定位会替换该句已有高亮，也可点「编辑 → 手动高亮」。</small></details>
        ${speechPanel()}
        <div class="ec-query"><input id="ed-line-search" type="search" value="${esc(lineFilter)}" placeholder="查找字幕" aria-label="查找字幕">${btn("cleanup","批量剪词",'title="查找语气词、重复词或指定词，试听后试剪"')}</div>
        <div class="ed-row ed-line-tools">${btn("all-lines","选中结果")}${btn("none-lines","清空")}<small id="ed-count"></small>
          ${btn("cut-lines","剪掉所选")}${btn("keep-lines","仅保留所选")}${btn("assemble","按句组片","","ed-go")}${btn("cutaways","配画面")}</div>
        <div id="ed-lines"></div>
        <small>点文字定位，勾选多句可一次剪除或只保留所选台词。</small>`:
        '<p class="ed-note">从播放头添加第一句，或导入带时间码的 UTF-8 字幕。分镜已有的字幕也会出现在这里。</p>'}`;
  }
  function assemblyPanel(rows){
    const a=assembly;
    return `<h3>按句组片 <small>${a.lines.length} 句</small></h3>
      <small>按下方顺序保留台词和音画。拖动调序，点 ▶ 听原句。其余内容将被移除。</small>
      <div id="ed-takes">${a.lines.map((n,i)=>`<article data-take="${i}" draggable="true">
        <div><b>${pad(i+1)}</b><small>原第 ${n} 句 · ${seconds(rows[n-1].end-rows[n-1].start)} 秒</small></div>
        <p>${esc(rows[n-1].text)}</p>
        <div class="ed-row">${btn("take-play","▶",'title="试听原句"')}${btn("take-up","↑",i?'title="上移"':"disabled")}${btn("take-down","↓",i===a.lines.length-1?"disabled":'title="下移"')}
          ${btn("take-copy","重复")}${btn("take-remove","移除",a.lines.length>1?"":"disabled")}</div>
      </article>`).join("")}</div>
      <label>每句前后留白<select id="ed-padding">${choices({"0":"紧贴台词","3":"每侧最多 0.1 秒","6":"每侧最多 0.2 秒","15":"每侧最多 0.5 秒","30":"每侧最多 1 秒"},String(a.padding))}</select></label>
      <small>不会带入相邻字幕。重叠的留白只保留一次。${ripple?"未锁定的附加片段一起重排。":"附加片段保留原位。"}</small>
      <div class="ed-row">${btn("take-plan","生成试剪","","ed-go")}${btn("take-back","返回选句")}</div>`;
  }
  function moveTake(from,to){
    const list=assembly.lines;
    if(from===to||to<0||to>=list.length)return;
    list.splice(to,0,...list.splice(from,1));
    refreshTakes(to);
  }
  function refreshTakes(at){
    const y=$("#ed-takes").scrollTop;
    fields();
    $("#ed-takes").scrollTop=y;
    $(`[data-take="${at}"]`)?.scrollIntoView({block:"nearest"});
  }
  function listLines(){
    const list=$("#ed-lines");
    if(!list)return;
    const q=lineFilter.trim().toLowerCase();
    const labels=speechGroups.flatMap(g=>{
      const pinned=g.some(n=>mustKeep.has(n));
      return g.map(n=>(mustKeep.has(n)?"必留 ":pinned?"随组保留 ":"")+(g.length>1?`同组 ${g[0]}–${g.at(-1)}`:""));
    });
    list.innerHTML=transcript().map((l,i)=>{
      if(!l.text.toLowerCase().includes(q))return "";
      const attr=`data-line="${i+1}"`;
      return `<article data-row="${i+1}">
        <input type="checkbox" data-sentence="${i+1}" aria-label="选择第 ${i+1} 句" ${selectedLines.has(i+1)?"checked":""}>
        ${btn("locate-line",`<small>${pad(i+1)}　${time(l.start)} – ${time(l.end)}</small>${labels[i]?`<small class="ed-group-tag">${labels[i]}</small>`:""}<span>${esc(l.text)}</span>`,attr)}
        <div>${reuse.lineButton(i)}${btn("listen-line","▶",attr+` aria-label="播放第 ${i+1} 句"`)}${btn("edit-line","编辑",attr)}${btn("phrase","剪词",attr+' title="句内精剪"')}</div>
      </article>`;
    }).join("")||'<p class="ed-note">没有匹配的字幕。</p>';
    delete list.dataset.now;
    selectionCount();
    position();
    const row=list.querySelector("[aria-current]");
    if(row)list.scrollTop=Math.max(0,row.offsetTop-30);
  }
  function selectionCount(){
    if(!$("#ed-count"))return;
    $("#ed-count").textContent="已选 "+selectedLines.size+" 句";
    for(const a of ["none-lines","cut-lines","keep-lines"])$(`[data-ed="${a}"]`).disabled=!selectedLines.size;
    $('[data-ed="assemble"]').title=selectedLines.size?"按勾选顺序编排":"使用全部台词开始编排";
  }
  function readStyle(form){
    const f=form.elements;
    return {preset:f.preset.value,size:f.namedItem("size").valueAsNumber,bottom:f.bottom.valueAsNumber,hidden:f.hide.checked};
  }
  function focusLine(n){
    const l=transcript()[n-1];
    stop();
    tab="transcript";proposal=null;assembly=null;
    if(!l.text.toLowerCase().includes(lineFilter.trim().toLowerCase()))lineFilter="";
    seek(l.start,true);
    fields();
    return l;
  }
  async function linePlan(op,summary=null,at=null){
    stop();
    const gen=epoch,revision=project.revision;
    const next=await request(route(),{revision,ops:[op],dry_run:true});
    if(gen!==epoch||!project)return;
    const cut=op.op!=="import_srt";
    summary??=`导入 ${next.transcript.length} 句，替换现有 ${transcript().length} 句`;
    if(!next.frames)summary+="（将清空主轨）";
    proposal={fromLines:true,project_id:project.id,revision,ops:[op],summary,before:total(),after:next.frames,
      count:next.timeline.clips.length,layers:next.timeline.layers,at:at??next.transcript[0]?.start??0,transcript:cut?null:next.transcript};
    tab="transcript";fields();
  }
  function cutPlan(ranges,summary){
    return linePlan({op:"excise",ranges,ripple},summary,ranges[0].start);
  }
  function selectedPlan(keep){
    const ranges=[];
    let pos=0;
    transcript().forEach(({start,end},i)=>{
      if(!selectedLines.has(i+1))return;
      if(keep){if(pos<start)ranges.push({start:pos,end:start});}
      else ranges.push({start,end});
      pos=end;
    });
    if(keep&&pos<total())ranges.push({start:pos,end:total()});
    if(!selectedLines.size||!ranges.length)throw Error("请先选择需要处理的字幕，选区已覆盖整个主轨时无需再保留。");
    return cutPlan(ranges,(keep?"仅保留":"剪掉")+selectedLines.size+" 句音画");
  }
  async function transcribe(){
    stop();
    const cancel=$("[data-ed=abort]"),current=new AbortController();
    const {signal}=current;
    controller=current;
    cancel.textContent="取消识别";
    cancel.hidden=false;
    const lang=$("#ed-speech-lang");
    lang.disabled=true;
    try{
      const response=await fetch(root+route("/transcribe"),{method:"POST",headers:{...headers,"Content-Type":"application/json"},
        body:JSON.stringify({revision:project.revision,language:speechLanguage}),signal});
      const result=await response.json();
      signal.throwIfAborted();
      if(!response.ok)throw Error(result.error||"语音识别失败");
      if(result.project_id!==project.id||result.revision!==project.revision)throw Error("工程已更新，请重新识别。");
      proposal={...result,fromLines:true,at:result.transcript[0].start};
      fields();
      message("已生成字幕草稿，尚未修改工程。");
    }finally{
      cancel.hidden=true;cancel.textContent="取消预览";
      lang.disabled=false;
      if(controller===current)controller=null;
    }
  }
  async function highlightLines(clear){
    stop();
    const original=project,rows=transcript();
    const lines=(selectedLines.size?[...selectedLines].sort((a,b)=>a-b):rows.map((_,i)=>i+1))
      .filter(n=>!clear||rows[n-1].words?.length);
    if(!lines.length)throw Error("所选字幕还没有逐词高亮。");
    if(lines.length>120)throw Error("请勾选不超过 120 句分批处理。");
    const ops=[],missed=[],cancel=$("[data-ed=abort]"),current=new AbortController();
    controller=current;cancel.hidden=clear;cancel.textContent="取消定位";
    try{
      for(const [i,line] of lines.entries()){
        let words=[];
        if(!clear){
          const row=rows[line-1];
          message(`本机逐词定位 · ${i+1} / ${lines.length}`);
          if(row.end-row.start>1800){missed.push(line);continue;}
          const response=await fetch(root+route("/phrase"),{method:"POST",signal:current.signal,
            headers:{...headers,"Content-Type":"application/json"},
            body:JSON.stringify({revision:original.revision,line,language:speechLanguage,align:true})});
          const data=await response.json();
          current.signal.throwIfAborted();
          if(original!==project)return;
          if(!response.ok)throw Error(data.error||"读取本机字词时间码失败。");
          if(!data.available)throw Error("未配置本机字词定位。可点每句的「编辑 → 手动高亮」。");
          words=data.words;
          if(!words.length){missed.push(line);continue;}
        }
        ops.push({op:"highlights",line,words});
      }
      if(!ops.length)throw Error("没有可用的时间码。可先校对字幕、拆分长句，或手动高亮。");
      const summary=(clear?"清除":"添加")+"逐词高亮 · "+ops.length+" 句"+
        (missed.length?"，跳过第 "+missed.join("、")+" 句":"")+
        (doc().caption_style.hidden?"。字幕已隐藏，请先在样式中开启。":"");
      cancel.hidden=true;
      await reviewOps(ops,summary,ops[0].words[0]?.start??rows[ops[0].line-1].start);
      message("已生成字幕草稿，音画时长不变。");
    }finally{
      cancel.hidden=true;cancel.textContent="取消预览";
      if(controller===current)controller=null;
    }
  }
  function saveLine(form){
    const values=form.elements;
    const text=values.text.value.trim(),line=+form.dataset.line;
    if(!text)throw Error("请输入字幕。仅删除文字请点「只删字幕」。");
    const start=frame(values.start.value),end=frame(values.end.value);
    lineFilter="";
    return change([{op:"edit_line",line:line||null,text,start,end}],{tab:"transcript",at:start});
  }
  function footageName(m){
    const v=m.task?tasks.find(t=>t.id===m.task):items.find(t=>t.id===m.material);
    return v?.title||v?.name||asset(m)?.name||"本机素材";
  }
  function footageThumb(m){
    const poster=thumb(m);
    return poster?`<img alt="" loading="lazy" src="${poster}">`:`<video muted playsinline preload="metadata" src="${url(m)}#t=0.1"></video>`;
  }
  function footagePanel(){
    return `<h3>配画面 <small>本机试剪</small></h3>
      <p class="ed-note">在素材缩略图上点「＋」选择图片或视频。按台词或标记叠加，保留原声和字幕。</p>
      <div id="ed-footage"></div>
      <label>配对方式<select id="ed-pair">
        ${transcript().length?'<option value="按顺序配画面">按台词时间依次铺画面</option><option value="按台词配画面">按素材名与台词的共同词匹配</option>':""}
        ${points().length?`<option value="按标记配画面">按 ${points().length} 个标记卡点</option>`:""}</select></label>
      <label id="ed-lines-label" ${transcript().length?"":"hidden"}>应用范围<select id="ed-lines-scope">
        ${selectedLines.size?`<option value="selected">已选 ${selectedLines.size} 句 · 按时间排序</option>`:""}
        <option value="all">全部 ${transcript().length} 句</option></select></label>
      <label>呈现方式<select id="ed-placement"><option value="cover">铺满画面</option><option value="inset">右上角画中画</option></select></label>
      <label class="ed-check"><input type="checkbox" id="ed-soft-cut">每段淡入淡出 5 帧</label>
      <div class="ed-row">${btn("plan-footage","生成试剪","","ed-go")}${btn("transcript","返回选句")}</div>
      <p class="ed-note">按顺序或标记配画面时循环使用所选素材。按名称匹配时，未匹配的台词保留原画面。素材播完回到主画面。</p>`;
  }
  function updateFootage(){
    const pool=[...pickedMedia.values()];
    $("#ed-footage").innerHTML=pool.length?pool.map((m,i)=>`<div>${footageThumb(m)}<span>${i+1}　${esc(footageName(m))}</span>
      ${btn("unpick","×",`data-id="${mediaId(m)}" aria-label="移除第 ${i+1} 个素材"`)}</div>`).join(""):'<small>还没选素材。可从素材库和任务原片中多选。</small>';
    $('[data-ed="plan-footage"]').disabled=!pool.length;
  }
  function footageRequest(prompt){
    return {sources:[...pickedMedia.values()],lines:prompt==="按标记配画面"||$("#ed-lines-scope")?.value==="all"?[]:[...selectedLines],
      inset:$("#ed-placement")?.value==="inset",fade:!!$("#ed-soft-cut")?.checked};
  }
  function footageSpan(p,item){
    if(!p.byMark)return transcript()[lineAt(item.start)];
    const list=points(),i=list.findIndex(v=>v.frame===item.start);
    return {start:item.start,end:list[i+1]?.frame??total(),text:list[i].text};
  }
  function footageRow(p,i){
    const item=(p.original||p.ops)[i].item,m=item.content.media;
    const active=p.checked[i],choices=p.pool.map((media,j)=>
      `<option value="${j}" ${mediaId(media)===mediaId(m)?"selected":""}>${esc(footageName(media))}</option>`).join("");
    const line=footageSpan(p,item);
    return `<div class="ed-match">
      <label class="ed-check">${p.all.length>1?`<input type="checkbox" data-review="${i}" ${active?"checked":""}>`:""}
      <span><small>${time(item.start)} · ${seconds(item.frames)} 秒${item.frames<line.end-line.start?p.byMark?" · 短于区间":" · 短于台词":""}</small><br>${esc(line.text)}</span></label>
      ${btn("match-view","对比",`data-at="${item.start}" ${active?"":"disabled"}`)}
      <div class="ed-replace">${footageThumb(m)}<select aria-label="第 ${i+1} 段素材" data-swap="${i}" ${active?"":"disabled"}>${choices}</select></div>
    </div>`;
  }
  async function swapFootage(el){
    const p=proposal,k=+el.dataset.swap,pool=p.pool;
    const originals=p.original??=p.ops.slice(),op=originals[k],m=pool[+el.value];
    const old=pool.findIndex(v=>mediaId(v)===mediaId(op.item.content.media));
    try{
      const source=asset(m)||await studio("/api/studio/timeline-source",m);
      if(p!==proposal)return;
      const line=footageSpan(p,op.item);
      const item={...op.item,frames:Math.min(line.end-line.start,source.frames??Infinity),content:{...op.item.content,media:m}};
      const changed=originals.slice();
      changed[k]={...op,item};
      const ops=changed.filter((_,i)=>p.checked[i]);
      await request(route(),{revision:p.revision,ops,dry_run:true});
      if(p!==proposal)return;
      p.original=changed;p.ops=ops;
      p.summary=`已选 ${ops.length} 段，保留主轨声音和字幕。`;
      $(".ed-plan>b").textContent=p.summary;
      el.closest(".ed-match").outerHTML=footageRow(p,k);
    }catch(e){el.value=String(old);throw e;}
  }
  function planRows(p){
    const first=p.ops[0];
    if(p.ops.length===1&&first.op==="assemble"&&!p.fromLines&&!first.padding&&
        first.lines.every((n,i)=>!i||n>first.lines[i-1])){
      const kept=new Set(first.lines);
      if(first.speech){
        const {groups,must_keep}=first.speech,rows=transcript();
        p.checked=groups.map(g=>kept.has(g[0]));
        return groups.map(g=>{
          const take=g[0],end=g.at(-1),locked=g.some(n=>must_keep.includes(n));
          const span=seconds(rows[end-1].end-rows[take-1].start);
          return {take,end,lines:g,locked,label:`${locked?"必留 · ":""}${pad(take)}${take!==end?"–"+pad(end):""}　${g.map(n=>rows[n-1].text).join(" / ")} · ${span} 秒`};
        });
      }
      p.checked=transcript().map((_,i)=>kept.has(i+1));
      return transcript().map((l,i)=>({take:i+1,label:`${pad(i+1)}　${l.text} · ${seconds(l.end-l.start)} 秒`}));
    }
    if(p.rounds?.length>1)return p.ops.map(op=>({label:describe(op),locked:true}));
    if(p.ops.length===1&&p.ops[0].op==="cut_phrases")return p.ops[0].cuts.map(c=>{
      const text=Array.from(transcript()[c.line-1].text).slice(c.from,c.to).join("");
      return {range:c,label:`第 ${c.line} 句 ·「${text}」· ${time(c.start)} – ${time(c.end)}`};
    });
    if(p.ops.every(o=>o.op==="mark")){
      return p.ops.map(o=>({label:`${time(base(o.clip-1)+o.at)}　${o.text}`,listen:base(o.clip-1)+o.at}));
    }
    if(p.ops.length===1&&p.ops[0].op==="slice_at"){
      const op=p.ops[0];
      return op.points.map(at=>({at,label:`分割 · ${time(base(op.clip-1)+at)}`}));
    }
    const one=p.ops.length===1&&p.ops[0].op==="excise";
    if(one)return p.ops[0].ranges.map(r=>{
      const l=transcript().find(l=>l.start===r.start&&l.end===r.end);
      return {range:r,label:`${l?l.text+"　":""}${time(r.start)} – ${time(r.end)} · ${seconds(r.end-r.start)} 秒`};
    });
    const safe=p.ops.every(op=>["set","caption_style","mark","layer","title","canvas","edit_line","highlights"].includes(op.op)
      &&(op.op!=="edit_line"||op.line&&op.text));
    return p.ops.map(op=>({label:describe(op),locked:!safe}));
  }
  function reviewPlan(p){
    const list=p.all??=planRows(p);
    p.checked??=list.map(()=>true);
    const linked=p.ops.some(op=>["excise","assemble","move_line","cut_words","cut_phrases"].includes(op.op)&&op.ripple);
    const relevant=p.ops.some(op=>["assemble","move_line","excise","cut_range","cut_words","cut_phrases"].includes(op.op));
    const n=p.checked.filter(Boolean).length;
    return `<section class="ed-plan"><b>${esc(p.summary)}</b>
      <p>${seconds(p.before)} → ${seconds(p.after)} 秒 · 修改后 ${p.count} 段</p>
      ${relevant?`<p>${linked?"未锁定的附加片段跟随主轨，锁定的保留原位置。":"仅剪主轨，附加片段保留原位置。"}</p>`:""}
      ${relevant&&p.layers?reuse.layerChanges(doc().layers,p.layers):""}
      ${list.length>1&&list[0].locked&&!list[0].take?'<small>有先后依赖的操作会一起应用。</small>':""}
      ${list[0]?.take&&p.ops[0].speech?`<small>${p.ops[0].speech.unit==="lines"?"按行勾选":"按组勾选"}，必留项已锁定。上限 ${p.ops[0].speech.max_frames} 帧。</small>`:list[0]?.take?'<small>勾选要保留的台词，可增减句子。手动调整后以实际时长为准。</small>':""}
      <div class="ed-checklist">${list.map((row,i)=>p.pool?footageRow(p,i):`<div>
        <label class="ed-check">${list.length>1&&(!row.locked||row.take)?`<input type="checkbox" ${row.locked?"disabled":""} data-review="${i}" ${p.checked[i]?"checked":""}>`:""}${esc(row.label)}</label>
        ${row.take?btn("trial-listen","▶",`data-line="${row.take}" data-end="${row.end??row.take}" aria-label="试听原第 ${row.take} 句"`):row.listen!=null?btn("listen-mark","▶",`data-at="${row.listen}" title="试听标记附近"`):row.range||row.at!=null?btn("listen-cut","▶",`data-review-id="${i}" title="带前后各半秒试听原片"`):""}</div>`).join("")}</div>
      ${p.transcript?`<div class="ed-line-draft">${p.transcript.map((l,i)=>`<p><small>${pad(i+1)}　${time(l.start)} – ${time(l.end)}</small><br>${esc(l.text)}</p>`).join("")}</div>`:""}
      <div class="ed-row">${p.after?btn("compare-plan","即时对比")+btn("audition","▶ 预览建议"):""}${btn("apply-suggestion",n===list.length?"应用全部":`应用 ${n} 项`,"","ed-go")}
      ${!p.fromLines&&p.after?btn("refine","继续调整"):""}${p.batch?btn("cleanup","调整切点"):""}${p.ops.length===1&&p.ops[0]?.op==="cut_words"?btn("phrase","调整切点",`data-line="${p.ops[0].line}"`):""}${btn("dismiss","放弃")}</div>
      ${p.rounds?trialControls(p):""}
      <small>尚未应用到工程。应用后可以整组撤销。</small></section>`;
  }
  async function reviewChange(el){
    const p=proposal;
    const checked=p.checked.slice();
    checked[+el.dataset.review]=el.checked;
    if(!checked.some(Boolean)){el.checked=true;throw Error("至少选择一项，或点「放弃」。");}
    const original=p.original??=p.ops;
    const key=original[0].op==="cut_phrases"?"cuts":p.all[0].range?"ranges":p.all[0].at!=null?"points":null;
    const ops=p.all[0].take?[{...original[0],lines:p.all.filter((_,i)=>checked[i]).flatMap(row=>row.lines||[row.take])}]:
      key?[{...original[0],[key]:original[0][key].filter((_,i)=>checked[i])}]:original.filter((_,i)=>checked[i]);
    const y=$(".ed-checklist").scrollTop;
    const scroll=$("#ed-fields").scrollTop;
    try{
      const next=await request(route(),{revision:p.revision,ops,dry_run:true});
      if(p!==proposal)return;
      p.checked=checked;p.ops=ops;p.after=next.frames;p.count=next.timeline.clips.length;p.layers=next.timeline.layers;
      p.at=p.pool?ops[0].item.start:ops[0]?.cuts?.[0]?.start??ops[0]?.ranges?.[0]?.start??ops[0]?.words?.[0]?.start??p.at;
      if(p.batch){
        const cuts=ops[0].cuts;
        for(const h of p.batch.results)h.checked=cuts.some(c=>c.line===h.line&&c.from===h.from&&c.to===h.to&&c.start===h.start&&c.end===h.end);
      }
      if(p.rounds)p.rounds.at(-1).end=ops.length;
      p.summary=p.all[0].take?`按原顺序保留 ${ops[0].lines.length} / ${transcript().length} 行字幕`:
        `已选 ${checked.filter(Boolean).length} / ${checked.length} 项`;
      $(".ed-plan").outerHTML=reviewPlan(p);
      $(".ed-checklist").scrollTop=y;$("#ed-fields").scrollTop=scroll;
    }catch(e){el.checked=!el.checked;throw e;}
  }
  function unitHint(){
    if(prior.length){
      const cut=prior.at(-1).speech;
      if(cutUnit==="speech"&&cut&&cut.unit!=="lines")return "继续压缩会保留上一轮的句组和必留项，按草稿重新编号。";
      if(cutUnit==="lines"&&cut?.unit==="lines")return "继续按行压缩会保留上一轮的必留项，按草稿重新编号。";
      return "台词按当前草稿重新编号，不沿用原工程的手动分组和必留项。";
    }
    return (cutUnit==="speech"?`${speechGroups.length} 组 · 可在文字稿中调整分组`:"各行独立取舍")+` · 必留 ${mustKeep.size} 行`;
  }
  function dialogueControls(){
    const target=Math.max(1,Math.min(30,Math.floor(total()/fps*.65)));
    return `<details class="ed-block ed-dialogue-tools"><summary>按台词或时长试剪</summary>
      <label>想怎么剪<select id="ed-intent">${choices({compact:"按时长压缩",front:"把这句移到片头",end:"把这句移到片尾",keep:"只留匹配的句子",cut:"剪掉匹配的句子"},"compact")}</select></label>
      <label id="ed-duration-wrap">目标上限（秒）<input type="number" min="1" max="1800" step="0.01" value="${target}" id="ed-duration"></label>
      <label>台词关键词<input type="text" maxlength="120" placeholder="如 灯塔，按时长剪时可不填" id="ed-keyword"></label>
      <small>先满足必留，再按可用时长选取。请检查上下文。</small>
      ${btn("dialogue-prompt","填入要求")}</details>`;
  }
  function dialoguePrompt(){
    const keyword=$("#ed-keyword").value.trim(),intent=$("#ed-intent").value,duration=$("#ed-duration");
    if(intent==="compact"&&!duration.reportValidity())return;
    if(intent==="compact"&&!duration.value)throw Error("请填写目标时长。");
    if(intent!=="compact"&&!keyword)throw Error("请输入要定位的台词关键词。");
    if(/[「」『』“”；;、"]/.test(keyword))throw Error("请填一个关键词，不用加引号。");
    const subject=`包含「${keyword}」`;
    question={compact:`压缩到${duration.value}秒${keyword?"，必留「"+keyword+"」":""}`,
      front:`把${subject}的那句放到开头`,end:`把${subject}的那句放到结尾`,
      keep:`只保留${subject}的句子`,cut:`剪掉${subject}的句子`}[intent];
    proposal=null;fields();$("#ed-question").focus();
  }
  function trialControls(p){
    return `<details class="ed-save-trial"><summary>保存试剪方案</summary>
      <form id="ed-trial-form">
        <label>方案名<input id="ed-trial-name" required maxlength="60" placeholder="如 灯塔先讲 · 短版"></label>
        <small>仅在本机保存这 ${p.rounds.length} 轮要求的原文、所选操作和剪前时间线。重开时不调用模型。</small>
        <button type="submit">保存到本机</button>
      </form></details>`;
  }
  async function saveTrial(){
    const p=proposal,name=$("#ed-trial-name").value.trim();
    if(!p?.rounds||p.project_id!==project.id||p.revision!==project.revision)throw Error("建议已过期。");
    const saved=await request(route("/trials"),{revision:p.revision,name,ops:p.ops,rounds:p.rounds});
    if(proposal!==p)return;
    $(".ed-save-trial").open=false;
    $(".ed-save-trial summary").textContent="已保存 · "+saved.name+"　另存一份";
    $("#ed-trial-name").value="";
    message("已保留试剪方案，工程未改变。可从「剪辑助手 → 试剪方案」继续。");
  }
  async function listTrials(){
    const here=project;
    const data=await request(route("/trials"));
    if(here!==project)return;
    if(data.revision!==project.revision)throw Error("工程已更新，请重载后查看试剪。");
    savedTrials=data.items;tab="trials";fields();
  }
  function trialsPanel(){
    const playable=savedTrials.filter(t=>t.frames);
    const options=selected=>playable.map((t,i)=>`<option value="${t.id}" ${i===selected?"selected":""}>${esc(t.name)}</option>`).join("");
    return `<div class="ed-row ed-trial-top"><h3>试剪方案 <small>${savedTrials.length} / 12</small></h3>${btn("assistant","返回助手")}</div>
      ${playable.length>1?`<div class="ed-block ed-pair-picker">
        <label>A<select id="ed-trial-a" aria-label="方案 A">${options(1)}</select></label>
        <label>B<select id="ed-trial-b" aria-label="方案 B">${options(0)}</select></label>
        ${btn("trial-pair","对比两套方案","","ed-go")}
      </div>`:""}
      <small>方案单独保存在本机。原剪辑有变化时可对比或另存工程，保留当前剪辑。</small>
      ${savedTrials.map(t=>`<article class="ed-saved" data-trial="${t.id}">
        <b>${esc(t.name)}</b><small>${shortDate(t.created_at)} · 基于 v${t.revision} · ${t.rounds} 轮 · ${seconds(t.frames)} 秒</small>
        ${t.compatible?"":'<small>原剪辑已改变，无法直接套用。</small>'}
        <div class="ed-row ed-line-tools">
          ${btn("trial-resume","继续试剪",t.compatible?"":"disabled","ed-go")}
          ${btn("trial-compare","与当前对比",total()&&t.frames?"":"disabled")}
          ${btn("trial-branch","另存工程") }${btn("trial-delete","移除")}
        </div></article>`).join("")||'<p class="ed-note">生成建议后，展开「保存试剪方案」，下次可从这里继续。</p>'}`;
  }
  async function compareTrials(){
    const here=project,a=$("#ed-trial-a").value,b=$("#ed-trial-b").value;
    if(a===b)throw Error("请选择两个不同的试剪方案。");
    const pair=await request(route(`/trials/${a}/compare/${b}`));
    if(here!==project||tab!=="trials")return;
    if(pair.revision!==project.revision)throw Error("工程已更新，请重载后对比。");
    stop();
    showComparison({},pair.b.trial.name,0,pair.b,null,pair);
  }
  function showTrial(p){
    stop();
    prior=[];priorRounds=[];includeDialogue=useModel=false;
    const cut=p.ops[0]?.speech;
    if(cut){
      cutUnit=cut.unit||"speech";
      speechGroups=cutUnit==="speech"?cut.groups:project.speech_groups;
      mustKeep=new Set(cut.must_keep);
    }
    question=p.rounds.at(-1).prompt;
    proposal=p;tab="assistant";fields();
    $(".ed-plan").scrollIntoView({block:"nearest"});
  }
  async function useTrial(a,id){
    const t=savedTrials.find(v=>v.id===id),here=project;
    if(!t)return;
    const path=route("/trials/"+id);
    if(a==="trial-delete"){
      if(!confirm(`移除试剪方案「${t.name}」？此操作无法撤销。工程和素材将保留。`))return;
      await api(root+path,{headers,method:"DELETE"});
      if(here===project)await listTrials();
      return;
    }
    const saved=await request(path);
    if(here!==project)return;
    if(saved.revision!==project.revision)throw Error("工程已更新，请重载后再试。");
    if(a==="trial-compare")return reviewCut({},t.name,0,saved.preview,saved.ops);
    if(a==="trial-branch"){
      const timeline=saved.preview.timeline;
      timeline.title=Array.from(t.name+" · "+timeline.title).slice(0,120).join("");
      return load({kind:"import",timeline});
    }
    if(!saved.trial.compatible)throw Error("工程已改变，请另存为独立工程。");
    showTrial({...saved,summary:`${t.name} · ${t.rounds} 轮试剪`,layers:saved.preview.timeline.layers});
  }
  async function returnRound(index){
    const here=project,p=proposal;
    const turns=(p?.rounds||priorRounds).slice(0,index+1);
    const ops=(p?.ops||prior).slice(0,turns.at(-1).end);
    const next=await request(route(),{revision:here.revision,ops,dry_run:true});
    if(here!==project||p!==proposal)return;
    showTrial({project_id:here.id,revision:here.revision,rounds:turns,ops,
      before:total(),after:next.frames,count:next.timeline.clips.length,layers:next.timeline.layers,
      summary:`第 ${turns.length} 轮 · ${turns.at(-1).prompt}`});
  }
  function assistant(){
    const rounds=proposal?.rounds||(prior.length?priorRounds:[]);
    return `<div class="ed-row ed-trial-top"><h3>剪辑助手 <small>${prior.length?"草稿 · "+prior.length+" 项":"第 "+selected()+" 段"}</small></h3>${btn("trials","试剪方案")}</div>
      ${rounds.length?`<details class="ed-block ed-rounds"><summary>本次对话 · ${rounds.length} 轮</summary>${rounds.map((v,i)=>`<div><small>第 ${i+1} 轮 · ${v.end-(rounds[i-1]?.end||0)} 项</small><p>${esc(v.prompt)}</p>${i<rounds.length-1||!proposal?btn("return-round","回到这轮",`data-round="${i}"`):""}</div>`).join("")}</details>`:""}
      ${prior.length&&!proposal?`<p class="ed-note">在上次试剪结果上继续调整。片段和台词按草稿顺序编号。默认选中第 ${Math.min(selected(),priorCount)} 段。</p>${btn("return-round","返回试剪",`data-round="${priorRounds.length-1}"`)}${btn("discard-prior","清空草稿")}`:
      '<p class="ed-note">先试剪再应用。多条本机指令用分号隔开。</p>'}
      <select id="ed-engine" aria-label="解析方式"><option value="local">本机指令 · 离线</option><option value="model" ${useModel?"selected":""}>使用已配置的模型</option></select>
      <textarea id="ed-question" maxlength="1000" rows="3" aria-label="剪辑要求" placeholder="全片叠化；金色字幕；第1段推近到130%">${esc(question)}</textarea>
      ${!useModel&&transcript().length?`<label>压缩方式<select id="ed-unit">${choices({speech:"按口播句组剪",lines:"按字幕行剪"},cutUnit)}</select></label>
        <small id="ed-unit-info">${unitHint()}</small>${dialogueControls()}<div class="ed-row ed-examples">${["清理口头禅","清理重复词","逐词高亮"].map(x=>btn("example",x)).join("")}</div>
        <small>试试「剪掉第1句里的那个」或「批量剪掉『那个』」。可在文字稿中逐处调切点。</small>`:""}
      ${useModel?`<label class="ed-check"><input id="ed-dialogue" type="checkbox" ${includeDialogue?"checked":""}>附带逐句文字稿和时间码，允许建议按句剪除或重新编排</label>
        <label class="ed-check"><input id="ed-consent" type="checkbox">同意将本次要求、主轨参数、片段字幕与上面选中的内容发给所配模型，可能计费。不发送媒体、路径或素材编号。</label>`:
        `<details class="ed-block ed-more-examples"><summary>更多本机指令</summary><div class="ed-row ed-examples">${["识别镜头","精简口播","全片去静音","金色字幕","配乐避让","按标记生成章节","片头标题 海岬的一天","全片叠化","推近到130%","平滑推近到140%","推近回落","第2段套用第1段运镜","全片模糊背景","全片鲜明","1.25倍速","只保留第1、3句","按第3、1、2句组片"].map(x=>btn("example",x)).join("")}</div>
        <details class="ed-block" id="ed-silence"><summary>停顿检测设置</summary>
          <div class="ed-grid">${num("min_ms","最短停顿 ms",silence.min_ms,200,5000,1)}${num("edge_ms","两侧各留 ms",silence.edge_ms,0,1000,1)}${num("threshold_db","阈值 dB",silence.threshold_db,-70,-20,1)}</div>
          ${btn("example","去静音")} <small>仅分析所选段</small></details></details>`}
      ${btn("suggest","生成剪辑建议",clip()?"":"disabled","ed-go")}
    ${proposal?reviewPlan(proposal):""}`;
  }
  function packSize(bytes){
    const unit=bytes>=1073741824?3:bytes>=1048576?2:bytes>=1024?1:0;
    return Number((bytes/1024**unit).toFixed(2))+" "+["B","KiB","MiB","GiB"][unit];
  }
  async function inspectPack(target){
    const saved=target.closest("[data-saved]"),original=project;
    const selection={revision:original.revision};
    if(saved)selection.saved_revision=Number(saved.dataset.saved);
    // Revoke the old selection even if this request later fails.
    $("#ed-pack")?.remove();
    const path=route("/pack");
    message("正在核对该版本引用的源素材…");
    const info=await request(path,{...selection,dry_run:true});
    if(original!==project||!target.isConnected)return;
    const cut=saved?original.versions.find(v=>v.revision===selection.saved_revision):original;
    if(!cut||info?.dry_run!==true||info.id!==original.id||info.revision!==selection.revision||
       (info.saved_revision??null)!==(selection.saved_revision??null)||info.cut_revision!==cut.revision||
       info.frames!==cut.frames||info.aspect!==(saved?cut.aspect:cut.timeline.aspect)||
       typeof info.title!=="string"||!Array.isArray(info.sources)||!info.sources.length||
       info.source_count!==info.sources.length||!Number.isSafeInteger(info.source_bytes)||
       info.sources.some(f=>typeof f?.name!=="string"||!Number.isSafeInteger(f.bytes)||f.bytes<=0)||
       info.sources.reduce((n,f)=>n+f.bytes,0)!==info.source_bytes){
      throw Error("素材清单与所选工程或版本不符，请重新加载后核对。");
    }
    const box=document.createElement("section");
    box.id="ed-pack";
    box.className="ed-block";
    box.setAttribute("aria-label","工程包清单");
    const label=saved?cut.name:"当前剪辑";
    const large=info.source_bytes+info.snapshot_bytes>=info.local_upload_limit;
    box.innerHTML=`<strong>${esc(label)} · v${info.cut_revision}</strong>
      <p>${info.source_count} 份完整素材 · ${packSize(info.source_bytes)}</p>
      <ul>${info.sources.map(f=>`<li><span>${esc(f.name)}</span><small>${packSize(f.bytes)}</small></li>`).join("")}</ul>
      <small>含未剪入的画面、原声和隐藏轨道。仅带这版剪辑，不带成片、批注和历史。请在另一工作台用「重连工程或交接 ZIP」打开。</small>
      ${large?`<p class="ed-error">素材已超过本机导入上限 ${packSize(info.local_upload_limit)}。请先核对接收端的上传上限。</p>`:""}
      <label class="ed-check"><input type="checkbox">确认有权打包以上完整源素材</label>
      <div class="ed-row">${btn("save-pack","下载工程 ZIP","disabled","ed-go")}${btn("cancel-pack","收起")}</div>`;
    const consent=box.querySelector("input"),save=box.querySelector("[data-ed=save-pack]");
    consent.onchange=()=>{save.disabled=!consent.checked;};
    box.savePack=async()=>{
      if(original!==project||!consent.checked)throw Error("请重新核对版本与素材。");
      const name=info.title.replace(/[<>:"/\\|?*]/g,"_").slice(0,90)+" · v"+info.cut_revision+" · 工程";
      // Keep large originals out of browser memory when the local file API is available.
      const handle=info.source_bytes>=128*1024*1024&&window.showSaveFilePicker?
        await window.showSaveFilePicker({suggestedName:name+".zip",types:[{description:"工程 ZIP",accept:{"application/zip":[".zip"]}}]}):null;
      message("正在打包完整素材并生成校验清单…");
      const res=await fetch(root+path,{method:"POST",headers:{...headers,"Content-Type":"application/json"},
        body:JSON.stringify({...selection,rights_confirmed:true})});
      if(!res.ok)throw Error((await res.json()).error||"工程打包失败");
      if(res.status!==200||res.headers.get("content-type")?.split(";")[0].trim().toLowerCase()!=="application/zip"||
         res.headers.get("x-frameflow-project-id")!==original.id||
         res.headers.get("x-frameflow-cut-revision")!==String(info.cut_revision)){
        await res.body?.cancel();
        throw Error("下载内容与所选工程或版本不符，请重新加载后核对。");
      }
      if(handle)await res.body.pipeTo(await handle.createWritable());
      else download(await res.blob(),"zip",name);
      if(original===project){
        box.remove();
        message("已提交 v"+info.cut_revision+" 工程包下载。换机时请选择完整 ZIP。");
      }
    };
    target.closest(".ed-row").after(box);
    box.scrollIntoView({block:"nearest"});
    consent.focus({preventScroll:true});
    message();
  }
  function versionPanel(){
    return `${btn("episode","按这期做下一期","","ed-go")}<small>沿用剪法与字幕样式，另选本期口播。另存工程会复制完整内容。</small>
      ${project.based_on?`<small>源工程 · v${project.based_on.version??project.based_on.revision} <a href="#timeline/${project.based_on.id}" target="_blank" rel="noopener">打开源工程 ↗</a></small>`:""}
      <div class="ed-row">${btn("pack","打包当前版",total()?"":"disabled")}<small>含源素材 · 无需导出成片</small></div>
      <h3>命名版本 <small>${project.versions.length} / 20</small></h3>
      <form id="ed-save-version"><input id="ed-version-name" aria-label="版本名" maxlength="60" placeholder="如 旁白原版" required>
      <button type="submit" class="ed-go">保留当前版</button></form>
      <small>保存在本机工程内。恢复可撤销，另存工程会创建独立副本。版本共用原始素材。</small>
      ${project.versions.map(v=>`<article class="ed-saved" data-saved="${v.revision}">
        <b>${esc(v.name)}</b><small>v${v.revision} · ${shortDate(v.created_at)}${v.current?" · 与当前相同":""}</small>
        <p>${seconds(v.frames)} 秒 · ${v.count} 段 · ${aspect[v.aspect]}</p>
        <div class="ed-row ed-line-tools">${btn("compare-version","对比",total()&&v.frames?"":"disabled")}${btn("restore-version","恢复",v.current?"disabled":"")}${btn("branch-version","另存工程")}${btn("forget-version","移除")}</div>
        <div class="ed-row">${btn("preview-version","合成预览",v.frames?'title="只读预览这版的画面与混音"':"disabled")}${btn("pack","打包这版",v.frames?"":"disabled")}${btn("episode-version","按这版做下一期")}</div>
      </article>`).join("")||'<p class="ed-note">试剪前可先保留一版，方便随时回来对照。</p>'}`;
  }
  // Only link A/B when we can follow the original sentence through every edit.
  function trialPositions(ops,next){
    let lines=transcript().map((_,i)=>i);
    if(!ops?.some(op=>["assemble","move_line"].includes(op.op)))return [];
    for(const op of ops){
      if(op.op==="assemble")lines=op.lines.map(n=>lines[n-1]);
      else if(op.op==="move_line"){
        const [i]=lines.splice(op.line-1,1);
        if(op.to_end)lines.push(i);else lines.unshift(i);
      }else if(!["caption_style","title","mark","layer","keyframe","paste_keys","set","canvas"].includes(op.op))return [];
    }
    if(lines.length!==next.transcript.length||lines.some((n,i)=>transcript()[n]?.text!==next.transcript[i].text))return [];
    return lines.map((n,i)=>[transcript()[n].start,next.transcript[i].start,n+1]);
  }
  async function reviewCut(changes,name,start=null,preview=null,trialOps=null){
    stop();
    const original=project;
    const next=preview||await request(route(),{revision:project.revision,...changes,dry_run:true});
    if(project!==original||!next.frames)return;
    showComparison(changes,name,start,next,trialOps);
  }
  function pairedLines(pair){
    const {a,b,rows}=pair;
    const shared=rows.filter(r=>r.a&&r.b).length;
    const counts=`共有 ${shared} · 仅 A ${a.transcript.length-shared} · 仅 B ${b.transcript.length-shared}`;
    const lines=rows.map((row,i)=>{
      const l=a.transcript[row.a-1],r=b.transcript[row.b-1];
      const tag=!l?"仅 B":!r?"仅 A":l.text!==r.text?"字词不同":
        l.end-l.start!==r.end-r.start?"时长不同":row.a!==row.b?"位置不同":"共有";
      const link=(line,side,n)=>line?`<button type="button" data-row="${i}" data-track="${side}" aria-label="${side?"B":"A"} 版第 ${n} 句，${time(line.start)}">
        ${side?"B":"A"} · ${n} <span>${time(line.start)}</span></button>`:'<span class="ed-absent">未保留</span>';
      return `<article><header>原第 ${row.source} 句${row.occurrence>1?" · 第 "+row.occurrence+" 次":""}<b>${tag}</b></header>
        <p>${l&&r&&l.text!==r.text?`A　${esc(l.text)}<br>B　${esc(r.text)}`:esc((l||r).text)}</p>
        <div>${link(l,0,row.a)}${link(r,1,row.b)}</div></article>`;
    });
    return `<aside class="ed-paired-lines" aria-label="台词对照"><strong>${counts}</strong><div>${lines.join("")}</div></aside>`;
  }
  function showComparison(changes,name,start,next,trialOps,pair=null){
    const original=pair?.a||project;
    const sides=[original,next],labels=[pair?original.trial.name:"当前工程",name];
    const paired=pair?.alignment==="source";
    const reason={different_base:"剪前版本不同",untracked:"无法追溯原句",no_dialogue:"两版都没有台词"};
    const op=changes.ops?.length===1?changes.ops[0]:null;
    const cuts=op?.op==="cut_phrases"?op.cuts:[];
    // A join in B moves earlier by the sum of *preceding* removals.
    let removed=0,join=0;
    const mapped=trialPositions(trialOps,next);
    const joins=mapped.length?mapped:cuts.map(c=>{
      const at=c.start-removed;
      removed+=c.end-c.start;
      return [Math.max(0,c.start-15),Math.max(0,at-15)];
    });
    const box=document.createElement("dialog");
    box.id="ed-compare";
    const title=pair?"方案对比":"即时对比";
    const hint=pair?(paired?"共有台词切换时回到同句开头，其余按时间码":reason[pair.alignment]+"，按时间码切换"):
      mapped.length?"按原句和试剪后的台词对齐":joins.length?"切换时从所选剪口前半秒开始":"同一时间码";
    const transport='<button id="ed-ab-play" type="button">▶ 播放</button><output></output><small>空格播放 · A / B 切换</small>';
    box.setAttribute("aria-label",title);
    box.classList.toggle("ed-paired",paired);
    box.innerHTML=`<header class="ed-row"><h3>${title}</h3><small>${hint} · 转场和混音以精确合成为准</small>
      <button type="button" class="ed-close" aria-label="关闭对比">×</button></header>
      <div class="ed-switch">${sides.map((p,i)=>`<button type="button" data-side="${i}" title="${esc(labels[i])}"><strong>${i?"B":"A"}　${esc(labels[i])}</strong><small>${seconds(p.frames)} 秒 · ${p.timeline.clips.length} 段 · ${p.transcript.length} 句${pair?" · "+(p.timeline.caption_style.hidden?"隐藏字幕":styles[p.timeline.caption_style.preset]):""}</small></button>`).join("")}</div>
      ${paired?'<div class="ed-pair-body"><div class="ed-pair-player">':""}
      <div class="ed-compare-view"><div class="ed-stage"><div class="ed-raw"></div><div class="ed-pip"></div><div class="ed-letters"></div></div></div>
      <input id="ed-ab-range" type="range" aria-label="对比播放位置" min="0" step="1">
      ${paired?`<div class="ed-row">${transport}</div></div>${pairedLines(pair)}</div>`:""}
      ${joins.length?`<div class="ed-row ec-jumps"><button type="button" id="ec-prev">上一处</button><b></b><button type="button" id="ec-next">下一处</button><button type="button" id="ec-replay">▶ 回听</button></div>`:""}
      <div class="ed-row">${paired?"":transport}
        ${pair?'<button type="button" class="ed-go ed-pair-resume"></button><button type="button" class="ed-pair-branch"></button>':""}
        ${op?.op==="paste_keys"?'<button type="button" class="ed-go ed-apply-keys">应用运镜</button>':""}
        <button type="button" class="ed-return">${pair?"返回方案":"返回检查"}</button></div>
      <small class="ed-error" role="status"></small>`;
    dialog.append(box);box.showModal();
    const pick=q=>box.querySelector(q),stage=pick(".ed-stage"),slider=pick("input"),toggle=pick("#ed-ab-play");
    let side=pair?0:1,at=start??(changes.ops?0:Math.min(head,next.frames-1)),live=false,timer=0,origin=0;
    const lineButtons=[new Map(),new Map()];
    let activeLine=null;
    for(const b of box.querySelectorAll("[data-track]")){
      const track=+b.dataset.track,row=pair.rows[+b.dataset.row];
      const line=sides[track].transcript[(track?row.b:row.a)-1];
      lineButtons[track].set(line,b);
      b.onclick=()=>setSide(track,line.start);
    }
    const cut=()=>side?next:original;
    const viewer=new FrameflowMonitor({stage,url,asset:m=>cut().assets.find(a=>mediaId(a.media)===mediaId(m)),
      musicUrl:id=>root+route("/music/"+id),error:text=>pick(".ed-error").textContent=text});
    const size=()=>{
      const outer=stage.parentElement,aspect=cut().timeline.aspect,ratio=aspect==="landscape"?16/9:aspect==="square"?1:9/16;
      const w=Math.min(outer.clientWidth,outer.clientHeight*ratio);
      stage.style.width=w+"px";stage.style.height=w/ratio+"px";
      stage.style.setProperty("--unit",w/(aspect==="landscape"?1920:1080)+"px");
    };
    const resize=new ResizeObserver(size);resize.observe(stage.parentElement);
    const show=()=>{
      const p=cut();
      at=clamp(at,0,p.frames-1);
      slider.max=p.frames-1;slider.value=at;
      pick("output").textContent=time(at)+" / "+time(p.frames);
      const line=p.transcript.find(l=>l.start<=at&&at<l.end);
      viewer.draw(p.timeline,at,line,live,-1);
      if(!paired)return;
      const current=lineButtons[side].get(line);
      if(activeLine===current)return;
      activeLine?.removeAttribute("aria-current");
      activeLine=current;
      if(!current)return;
      current.setAttribute("aria-current","true");
      const card=current.closest("article"),list=card.parentElement;
      if(card.offsetTop<list.scrollTop||card.offsetTop+card.offsetHeight>list.scrollTop+list.clientHeight)
        list.scrollTop=card.offsetTop;
    };
    const pause=()=>{live=false;cancelAnimationFrame(timer);viewer.stop();toggle.textContent="▶ 播放";};
    const tick=()=>{
      if(!live)return;
      const n=Math.floor((performance.now()-origin)*fps/1000);
      if(n>=cut().frames){pause();at=cut().frames-1;show();return;}
      if(n!==at){at=n;show();}
      timer=requestAnimationFrame(tick);
    };
    const cue=()=>{
      at=joins[join][side];
      pick(".ec-jumps b").textContent=`${join+1} / ${joins.length} · ${mapped.length?"原":""}第 ${mapped.length?mapped[join][2]:cuts[join].line} 句`;
      // Disabling the focused button sends subsequent A/B keys to <body>.
      if((join===0&&document.activeElement===pick("#ec-prev"))||
          (join===joins.length-1&&document.activeElement===pick("#ec-next"))){
        pick("#ec-replay").focus({preventScroll:true});
      }
      pick("#ec-prev").disabled=join===0;
      pick("#ec-next").disabled=join===joins.length-1;
      origin=performance.now()-at*1000/fps;
    };
    if(joins.length){
      cue();
      pick("#ec-prev").onclick=()=>{join--;cue();show();};
      pick("#ec-next").onclick=()=>{join++;cue();show();};
      pick("#ec-replay").onclick=()=>{cue();if(live)show();else toggle.click();};
    }
    const setSide=(v,position=null)=>{
      if(position!=null)at=position;
      else if(paired&&side!==v&&activeLine){
        const row=pair.rows[+activeLine.dataset.row],n=v?row.b:row.a;
        if(n)at=sides[v].transcript[n-1].start;
      }
      if(joins.length&&side!==v){side=v;cue();}
      side=v;
      if(pair){
        const letter=side?"B":"A",resume=pick(".ed-pair-resume");
        resume.disabled=!cut().trial.compatible;
        resume.textContent=resume.disabled?letter+" 版原剪已变":"继续试剪 "+letter;
        pick(".ed-pair-branch").textContent=letter+" 另存工程";
      }
      box.querySelectorAll("[data-side]").forEach(b=>b.setAttribute("aria-pressed",+b.dataset.side===side));
      size();show();origin=performance.now()-at*1000/fps;
    };
    for(const b of box.querySelectorAll("[data-side]"))b.onclick=()=>setSide(+b.dataset.side);
    toggle.onclick=()=>{
      if(live){pause();show();return;}
      if(at===cut().frames-1)at=0;
      viewer.start();live=true;toggle.textContent="Ⅱ 暂停";setSide(side);tick();
    };
    slider.oninput=()=>{at=slider.valueAsNumber;origin=performance.now()-at*1000/fps;show();};
    box.onkeydown=e=>{
      const key=e.key.toLowerCase();
      if(["a","b"," "].includes(key)&&!e.ctrlKey&&!e.metaKey){
        e.preventDefault();
        if(key===" ")toggle.click();else setSide(key==="b"?1:0);
      }
    };
    const close=()=>{
      pause();resize.disconnect();viewer.close();box.close();box.remove();compare=null;
    };
    compare={close,pause};
    if(pick(".ed-apply-keys")){
      pick(".ed-apply-keys").onclick=()=>{
        close();
        run("正在粘贴运镜…",async()=>{
          if(project!==original||next.revision!==project.revision)throw Error("工程已更新，请重新对比。");
          await change(changes.ops,{clip:op.clip-1,at:start});
        });
      };
    }
    if(pair){
      const choose=action=>{
        const id=cut().trial.id;
        close();
        run("正在打开方案…",()=>useTrial(action,id));
      };
      pick(".ed-pair-resume").onclick=()=>choose("trial-resume");
      pick(".ed-pair-branch").onclick=()=>choose("trial-branch");
    }
    pick(".ed-close").onclick=pick(".ed-return").onclick=close;
    box.oncancel=e=>{e.preventDefault();close();};
    setSide(side);
  }
  function fields(){
    const pane=$("#ed-fields");
    $$(".ed-inspector .ed-tabs button").forEach(b=>b.classList.toggle("active",b.dataset.ed===(tab==="trials"?"assistant":tab)));
    if(tab==="transcript"){
      pane.innerHTML=linePanel();
      listLines();
    }
    else if(tab==="cutaways"){
      pane.innerHTML=footagePanel();updateFootage();
    }
    else if(tab==="assistant")pane.innerHTML=assistant();
    else if(tab==="trials")pane.innerHTML=trialsPanel();
    else if(tab==="versions")pane.innerHTML=versionPanel();
    else if(tab==="marker"){
      const here=current(),m=here&&point(here.c,here.at);
      pane.innerHTML=`<h3>时间线标记 <small>${time(head)}</small></h3>
        <form id="ed-mark-form" class="ed-block"><label>标记内容<input id="ed-mark-name" maxlength="60" required value="${esc(m?.text||"")}" placeholder="例如 转场、补镜、保留"></label>
        <div class="ed-row"><button type="submit" class="ed-go">${m?"更新标记":"添加标记"}</button>${m?btn("unmark","删除标记"):""}${btn("properties","返回")}</div></form>
        <small>标记随镜头移动、分割和变速。导出时不会显示。</small>
        ${points().map(v=>btn("goto-mark",time(v.frame)+"　"+esc(v.text),`data-frame="${v.frame}"`,"ed-mark-row")).join("")}`;
    }
    else if(tab==="add")pane.innerHTML=`<h3>动态标题 <small>从播放头开始</small></h3>
      <input id="ed-new-title" maxlength="120" aria-label="动态标题文字" placeholder="填写标题，再选一种样式">
      <div class="ed-presets">${Object.entries(titles).map(([k,name])=>btn("title-preset",`<b aria-hidden="true">${({opening:"序",chapter:"01",lower_third:"姓名",highlight:"重点"})[k]}</b><span>${name}</span>`,`data-preset="${k}" ${clip()?"":"disabled"}`)).join("")}</div>
      ${points().length?btn("chapters",`按 ${points().length} 个标记试排章节`):""}
      ${points().length||transcript().length?btn("cutaways","按标记或台词配画面"):""}
      <h3>其他叠加内容</h3>
      ${btn("text","＋ 添加文字",clip()?"":"disabled")}
      ${file("sound","＋ 导入音频",".wav,.mp3,.m4a,.flac,.aac,.ogg")}
      ${btn("voice","＋ 录制旁白",clip()?"":"disabled")}
      ${btn("extract","＋ 提取所选片段声音",clip()&&asset(clip().media).has_audio?"":"disabled")}
      <p class="ed-note">点素材下方的「画中画」添加叠加画面。附加声音会与原声混合。</p>
      <h3>附加片段 · ${doc().layers.length}</h3>
      ${doc().layers.map((l,i)=>`<button data-layer="${i}">${l.content.voice?"旁白":layers[l.content.kind]} · ${time(l.start)}　${esc(l.content.text||asset(l.content.media)?.name)}</button>`).join("")}`;
    else if(tab==="deliver")pane.innerHTML=`<h3>导出剪辑</h3><p class="ed-note">${esc(doc().title)} · ${seconds(total())} 秒<br>${$("#ed-res").textContent} · H.264 MP4 · 30 fps</p>
      ${reuse.delivery(project)}
      <div class="ed-block"><b>同时导出其他画幅</b>
        ${Object.entries(aspect).filter(([key])=>key!==doc().aspect).map(([key,label])=>`<label class="ed-check"><input type="checkbox" name="extra-aspect" value="${key}">${label}</label>`).join("")}
        <small>每个画幅单独生成一条任务。保留工程画幅和剪辑历史，请分别检查构图与字幕。</small></div>
      <label class="ed-check"><input id="ed-rights" type="checkbox">我有权使用本次剪辑的画面、声音和文字。</label>
      ${btn("export","生成本机成片",total()?"":"disabled","ed-go")}
      <p class="ed-note">创建独立任务，可关闭剪辑窗口。导出不会发布到平台。</p>
      <div class="ed-row">${btn("json","工程 JSON ↓")}${btn("srt","字幕 SRT ↓")}${btn("mix","混音 M4A ↓")}</div><p class="ed-note">混音含主轨与已启用的附加音频。工程文件仅保存编辑参数和本机素材编号。</p>`;
    else if(focused())pane.innerHTML=`<form id="ed-props">${layerIndex>=0?layerFields(focused()):clipFields(clip())}
      <div class="ed-apply" ${locked()?"hidden":""}><button type="submit" class="ed-go">应用修改</button>${btn("reset","还原")}</div></form>`;
    else pane.innerHTML=`<h3>添加第一段素材</h3><p class="ed-note">选择「＋ 主轨」或拖动素材到时间线。点选片段即可调整入点、速度、声音和字幕。</p>`;
    pane.scrollTop=0;
    const cover=$("#ed-props [name=cover]");
    if(cover)cover.form.elements.width.disabled=cover.checked;
    position();
    waveform();
  }
  function draw(){
    $("#ed-title").value=doc().title;
    $("#ed-aspect").innerHTML=choices(aspect,doc().aspect);
    $("#ed-version").textContent="本机已保存 · v"+project.revision;
    $("#ed-res").textContent=({square:"1080 × 1080",vertical:"1080 × 1920",landscape:"1920 × 1080"})[doc().aspect];
    fitScreen();bank();tracks();fields();seek(head);
  }
  async function change(ops,after={},history=null,version=undefined){
    stop();
    const gen=epoch;
    const saved=await request(route(),{revision:project.revision,ops,history,version});
    if(gen!==epoch)return;
    clearPreview();
    dirty=false;
    draftView=null;
    prior=[];selectedLines.clear();assembly=null;rangeIn=rangeOut=null;
    lineDraft=null;
    proposal=null;
    if(saved.transcript.length!==transcript().length||saved.transcript.some((l,i)=>{
      const old=transcript()[i];
      return l.start!==old.start||l.end!==old.end||l.text!==old.text;
    })){speechGroups=saved.speech_groups;mustKeep.clear();}
    project=saved;
    chosen=Math.max(0,Math.min(after.clip??chosen,doc().clips.length-1));
    layerIndex=after.layer??-1;
    if(layerIndex>=doc().layers.length)layerIndex=-1;
    tab=after.tab||"properties";
    head=after.at??(layerIndex>=0?focused().start:base(chosen));
    if(tab==="transcript"&&total()){
      head=Math.min(total()-1,head);
      chosen=doc().clips.findIndex((c,i)=>head<base(i)+c.frames);
    }
    draw();
    message(history==="undo"?"已撤销":history==="redo"?"已重做":"修改已保存到本机");
  }
  function select(i,layer=-1,pos=null){
    if(!discard())return;
    stop();
    chosen=i;layerIndex=layer;tab="properties";proposal=null;prior=[];
    fields();tracks();seek(pos??(layer>=0?focused().start:base(i)));
    message();
  }
  function readProps(form){
    const f=form.elements;
    const values={};
    for(const el of f){
      if(!el.name||el.name.startsWith("key_"))continue;
      const k=el.name;
      if(k==="audio_role"&&!el.value&&!((layerIndex>=0?focused().content:clip()).audio_role))continue;
      if(k.startsWith("grade_")){
        (values.grade??={})[k.slice(6)]=el.valueAsNumber;continue;
      }
      values[k]=el.type==="checkbox"?el.checked:el.type==="number"?
        (["frames","in_frame","start","fade","fade_in","fade_out"].includes(k)?frame(el.value):el.valueAsNumber):el.value;
    }
    if(layerIndex>=0){
      const {start,frames,fx_enter,fx_exit,fx_enter_frames,fx_exit_frames,fx_restart,...patch}=values;
      if(focused().content.kind==="sound"&&patch.fade_out===patch.fade)patch.fade_out=null;
      const item={...focused(),start,frames,content:{...focused().content,...patch}};
      if(fx_enter){
        const a=item.animation;
        if(fx_enter==="none"&&fx_exit==="none")delete item.animation;
        else if(!a||fx_restart||frames!==focused().frames||fx_enter!==a.enter||fx_exit!==a.exit||
          fx_enter_frames!==a.enter_frames||fx_exit_frames!==a.exit_frames){
          item.animation={enter:fx_enter,exit:fx_exit,enter_frames:fx_enter_frames,exit_frames:fx_exit_frames};
        }
      }
      return {op:"layer",index:layerIndex+1,item};
    }
    const {animate,end_zoom,end_x,end_y,...patch}=values;
    const op={op:"set",clip:selected()};
    if(animate)op.motion={zoom:end_zoom,x:end_x,y:end_y};
    else if(clip().motion)op.clear_motion=true;
    for(const [k,v] of Object.entries(patch))if(clip()[k]!==v)op[k]=v;
    return op;
  }
  function props(form){
    if(!dirty){message("属性没有变化。");return;}
    if(form.dataset.keyDirty)throw Error("请先写入关键帧，或点还原放弃当前取景。");
    const op=readProps(form);
    return change([op],layerIndex>=0?{layer:layerIndex,at:clamp(head,op.item.start,op.item.start+op.item.frames-1)}:{at:head});
  }
  function readKey(){
    const f=$("#ed-props").elements;
    return {zoom:f.key_zoom.valueAsNumber,x:f.key_x.valueAsNumber,y:f.key_y.valueAsNumber};
  }
  function draftProps(form){
    if(!form.checkValidity())return;
    draftView={...doc(),clips:doc().clips.slice(),layers:doc().layers.slice()};
    const op=readProps(form);
    if(layerIndex>=0)draftView.layers[layerIndex]=op.item;
    else {
      const c={...clip(),...op,frames:clip().frames};
      if(op.clear_motion){c.motion=null;c.keys=[];}
      if(form.dataset.keyDirty)Object.assign(c,readKey(),{keys:[],motion:null});
      draftView.clips[chosen]=c;
    }
    showResult=false;
    scrub();
  }
  function addLayer(content,frames,at=head,extra=[]){
    if(!total())throw Error("请先添加主轨素材。");
    const item={start:at,frames:Math.min(total()-at,frames),content};
    return change([...extra,{op:"layer",item}],{layer:doc().layers.length});
  }
  function voiceSession(){
    stop();
    const p=project,start=range()?.start??head,limit=Math.min((range()?.end??total())-start,180*fps);
    if(limit<6)throw Error("剩余时间不足 0.2 秒，请前移播放头或扩大选区。");
    const previous=head,prevResult=showResult;
    let saved=false;
    showResult=false;seek(start);
    recording=new FrameflowVoice({
      dialog,limit,start,time,seconds,
      tick:at=>{
        monitor.muted=true;
        head=at;position();monitor.draw(doc(),head,transcript()[lineAt(head)],true,-1);
        return transcript()[lineAt(head)]?.text||"";
      },
      stop:()=>{monitor.stop();monitor.muted=false;seek(start);},
      close:()=>{
        recording=null;
        if(p===project&&!saved){showResult=prevResult;seek(previous);}
      },
      save:async blob=>{
        const body=new FormData();
        body.append("file",blob,"voice");
        const {id}=await studio("/api/studio/music",body);
        if(p!==project)throw Error("工程已切换，请重新打开原工程。");
        const media={music:id};
        const audio=await studio("/api/studio/timeline-source",media);
        if(p!==project)throw Error("工程已切换，请重新打开原工程。");
        await addLayer({kind:"sound",media,in_frame:0,volume:100,repeat:false,fade:0,voice:true},Math.min(limit,audio.frames),start);
        saved=true;
        message("旁白已加入音轨，可在属性里调音量和淡入淡出。");
      }
    });
  }
  function closeSource(){
    sourceScan?.abort();sourceScan=null;
    const box=$("#ed-source");
    if(box){box.querySelector("video").pause();box.close();box.remove();}
    pendingSource=null;
  }
  async function openSource(media){
    stop();
    const gen=epoch;
    const a=asset(media)||await studio("/api/studio/timeline-source",media);
    if(gen!==epoch||!project)return;
    if(!a.frames)throw Error("请选择一段视频。");
    const box=document.createElement("dialog");
    box.id="ed-source";
    box.setAttribute("aria-label","原片选段");
    const end=Math.min(a.frames,54000);
    const tool=(key,text,cls="")=>`<button type="button" class="${cls}" data-src="${key}">${text}</button>`;
    box.innerHTML=`<header class="ed-row"><h3>原片选段</h3><span>${esc(a.name)}</span><small>${time(a.frames)}</small><span class="ed-space"></span>${tool("close","关闭")}</header>
      <div class="ed-src-main">
        <div><video playsinline controls preload="metadata"></video><div class="ed-row">
          ${tool("begin","设入点 I")}${tool("finish","设出点 O")}${tool("play","▶ 播放选段")}${tool("reset","重置")}</div>
          <div class="ed-grid">${num("from","开始（秒）",0,0,seconds(a.frames-1))}${num("to","结束（秒）",seconds(end),.033,seconds(a.frames))}</div>
          <small>出点包含当前画面，结束时间为下一帧。单次选段最多 30 分钟。</small>
          ${reuse.markPanel()}
        </div>
        <aside><h3>镜头选择</h3>
          <div class="ed-grid">${num("threshold","切换阈值",.24,.05,.95,.01)}${num("minimum","最短镜头（秒）",.45,.25,10,.05)}</div>
          <div class="ed-row">${tool("scan","识别镜头")}${tool("all","全选")}${tool("none","清空")}</div>
          <div id="ed-shots"></div>
        </aside>
      </div><div class="ed-row"><span role="status" id="ed-source-msg"></span><span class="ed-space"></span>
        ${tool("insert","插在所选段前")}${tool("append","追加到主轨","ed-go")}</div>`;
    dialog.append(box);
    box.oncancel=e=>{e.preventDefault();closeSource();};
    box.showModal();
    const video=box.querySelector("video"),status=$("#ed-source-msg"),list=$("#ed-shots");
    const value=name=>box.querySelector(`[name="${name}"]`);
    const selection=()=>({start:frame(value("from").value),end:frame(value("to").value)});
    const show=msg=>{status.textContent=msg;status.classList.add("ed-error");};
    let scenes=[],limit=null;
    const rangeValid=()=>{
      const r=selection();
      return value("from").checkValidity()&&value("to").checkValidity()&&r.end>r.start&&r.end<=a.frames&&r.end-r.start<=54000;
    };
    const chosenShots=()=>scenes.length?Array.from(list.querySelectorAll("input:checked"),el=>scenes[+el.value]):[selection()];
    function summary(){
      const selected=chosenShots(),length=selected.reduce((v,s)=>v+s.end-s.start,0);
      const valid=rangeValid()&&selected.length>0&&doc().clips.length+selected.length<=120&&total()+length<=54000;
      for(const button of box.querySelectorAll("[data-src=insert],[data-src=append]"))button.disabled=!valid||!!sourceScan;
      if(!rangeValid())return show("请在视频内选择有效的起止时间。");
      if(!selected.length)return show("请至少勾选一个镜头。");
      if(!valid)return show("请减少选取的镜头，主轨最多 120 段、30 分钟。");
      status.classList.remove("ed-error");
      status.textContent=`已选 ${selected.length} 段 · ${seconds(length)} 秒`;
    }
    function clear(){
      scenes=[];limit=null;sourceScan?.abort();
      list.innerHTML="<p>直接追加选段，或先识别镜头。点击时间码试听，勾选想保留的镜头。</p>";
      summary();
    }
    async function scan(){
      if(sourceScan){sourceScan.abort();return;}
      if(!rangeValid()){show("请检查入出点。");return;}
      if(!value("threshold").reportValidity()||!value("minimum").reportValidity())return;
      const scanButton=box.querySelector("[data-src=scan]");
      const current=new AbortController();sourceScan=current;summary();
      scanButton.textContent="取消识别";status.textContent="正在本机逐帧分析…";
      try{
        const response=await fetch("/api/studio/timeline-source/scenes",{method:"POST",headers:{...headers,"Content-Type":"application/json"},signal:current.signal,
          body:JSON.stringify({media,...selection(),threshold:value("threshold").valueAsNumber,minimum:value("minimum").valueAsNumber})});
        const result=await response.json();current.signal.throwIfAborted();
        if(!response.ok)throw Error(result.error||"识别镜头失败");
        scenes=result.scenes;
        list.innerHTML=scenes.map((r,i)=>`<div class="ed-row"><input type="checkbox" aria-label="镜头 ${i+1}" value="${i}" checked>
          <button data-src="shot" data-index="${i}">▶　${pad(i+1)}　${time(r.start)} – ${time(r.end)}</button></div>`).join("");
      }finally{
        scanButton.textContent="识别镜头";if(sourceScan===current)sourceScan=null;
        if(box.isConnected)summary();
      }
    }
    async function toggle(r){
      if(!video.paused&&limit===r.end){video.pause();limit=null;return;}
      limit=r.end;video.currentTime=r.start/fps;
      await video.play();
      const check=()=>{
        if(!video.paused&&limit!=null){
          if(video.currentTime*fps>=limit){video.pause();limit=null;}
          else requestAnimationFrame(check);
        }
      };
      check();
    }
    reuse.connect(box,media,selection,rangeValid,row=>{
      video.pause();value("from").value=seconds(row.start);value("to").value=seconds(row.end);
      video.currentTime=row.start/fps;clear();
    });
    pendingSource=box;
    video.src=url(media);
    video.onerror=()=>show("浏览器无法播放此原片，仍可按时间或切点选取。");
    box.oninput=e=>{if(e.target.type==="checkbox")summary();else clear();};
    box.onkeydown=e=>{
      if(e.target.matches("input")||e.altKey||e.ctrlKey||e.metaKey)return;
      if(["i","o"].includes(e.key.toLowerCase())){e.preventDefault();box.querySelector(e.key.toLowerCase()==="i"?"[data-src=begin]":"[data-src=finish]").click();}
    };
    box.onclick=async e=>{
      const b=e.target.closest("[data-src]");if(!b)return;
      const cmd=b.dataset.src;
      try{
        if(cmd==="close")return closeSource();
        if(cmd==="scan")return await scan();
        if(cmd==="play"||cmd==="shot"){
          if(rangeValid())await toggle(cmd==="play"?selection():scenes[+b.dataset.index]);
          return;
        }
        if(cmd==="all"||cmd==="none"){
          list.querySelectorAll("input").forEach(el=>el.checked=cmd==="all");summary();return;
        }
        if(cmd==="insert"||cmd==="append"){
          const at=cmd==="append"?doc().clips.length:chosen;
          const ops=chosenShots().map((r,i)=>({op:"insert",at:at+i+1,item:{media,in_frame:r.start,frames:r.end-r.start}}));
          video.pause();
          if(busy)return;
          return run("正在添加选段…",async()=>{
            try{await change(ops,{clip:at});if(pendingSource===box)closeSource();}
            catch(err){show(err.message);}
          });
        }
        const here=clamp(Math.floor(video.currentTime*fps+.001),0,a.frames-1);
        if(cmd==="begin")value("from").value=seconds(here);
        if(cmd==="finish")value("to").value=seconds(here+1);
        if(cmd==="reset"){value("from").value=0;value("to").value=seconds(end);video.currentTime=0;}
        clear();
      }catch(err){if(err.name!=="AbortError")show(err.message);}
    };
    clear();
  }

  async function useSource(m,action,index){
    const gen=epoch;
    const a=asset(m)||await studio("/api/studio/timeline-source",m);
    if(gen!==epoch||!project)return;
    if(action==="pip")return addLayer({kind:"overlay",media:m,in_frame:0,x:94,y:7,width:32},Math.min(90,a.frames||90));
    if(action==="replace"){
      if(!clip())throw Error("请先选择要替换的片段。");
      return change([{op:"set",clip:selected(),media:m}]);
    }
    const at=index??doc().clips.length;
    const len=Math.min(a.frames||90,54000-total());
    if(!len)throw Error("主轨已达 30 分钟。");
    return change([{op:"insert",at:at+1,item:{media:m,frames:len}}],{clip:at});
  }
  async function upload(kind,files){
    if(kind==="script"&&files.length){
      if(files[0].size>512000)throw Error("原稿 SRT 最大 512 KB。");
      const original=project;
      const result=await request(route("/speech-groups"),{revision:original.revision,script_srt:await files[0].text()});
      if(original!==project||!$("#ed-grouping"))return;
      speechGroups=result.groups;refreshGroups();return;
    }
    if(!files.length||!discard())return;
    if(kind==="srt"){
      const gen=epoch;
      if(files[0].size>512000)throw Error("SRT 文件最大 512 KB。");
      const data=await files[0].arrayBuffer();
      if(gen!==epoch)return;
      let srt;
      try{srt=new TextDecoder("utf-8",{fatal:true}).decode(data);}
      catch{throw Error("请先将字幕另存为 UTF-8 编码的 SRT 文件。");}
      return linePlan({op:"import_srt",srt});
    }
    if(kind==="relink"){
      if(!confirm("将导入 ZIP 中的源素材并新建独立工程。请确认有权导入和编辑这些素材。"))return;
      const gen=epoch;
      message("正在本机校验 ZIP、重连素材…");
      const restored=await api("/api/studio/edits/relink?rights_confirmed=true",{method:"POST",headers:{...headers,"Content-Type":"application/zip"},body:files[0]});
      if(gen!==epoch)return;
      // The import has already committed. Reload must reopen this new project
      // even if the subsequent library refresh fails.
      window.history.replaceState(null,"","#timeline/"+restored.id);
      try{await library();}
      catch(error){throw Error("工程已重连，素材库刷新失败。刷新页面可直接打开新工程。"+error.message);}
      if(gen!==epoch)return;
      display(restored);message("已重连素材并新建独立工程。");return;
    }
    if(kind==="json"){
      if(files[0].size>1_000_000)throw Error("工程文件过大。");
      let data;
      try{data=JSON.parse(await files[0].text());}catch{throw Error("请导入有效的工程 JSON 文件。");}
      return load({kind:"import",timeline:data.timeline||data});
    }
    if(kind==="sound"&&!total())throw Error("请先添加主轨片段。");
    if(!confirm("请确认你拥有或获准导入并编辑所选文件。"))return;
    const gen=epoch;
    for(const [i,f] of files.entries()){
      if(gen!==epoch)return;
      message(`正在导入 ${i+1} / ${files.length} · ${f.name}`);
      const body=new FormData();body.append("file",f);
      if(kind==="sound"){
        const result=await studio("/api/studio/music",body);
        if(gen===epoch)return addLayer({kind:"sound",media:{music:result.id},volume:35,repeat:true,fade:0,in_frame:0},total()-head);
        return;
      }
      body.append("rights_confirmed","true");
      const a=await api("/api/materials",{method:"POST",body});
      if(gen!==epoch)return;
      items.unshift(a);sourceTab="library";query="";$("#ed-search").value="";bank();
    }
    if(!total() && files.length===1)return useSource({material:items[0].id},"append");
    message("素材已入库，可拖至主轨。");
  }
  function download(body,ext,name=doc().title){
    const a=document.createElement("a");
    a.href=URL.createObjectURL(body);
    a.download=name+"."+ext;
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  }
  async function deliver(){
    if(!$("#ed-rights").checked)throw Error("请先确认本次剪辑的素材授权。");
    const gen=epoch,revision=project.revision,path=route("/export");
    const targets=[doc().aspect,...Array.from(dialog.querySelectorAll("[name=extra-aspect]:checked"),v=>v.value)];
    // Every job references the same revision. If a concurrent edit wins,
    // report which canvases failed instead of retrying on the newer cut.
    const results=await Promise.allSettled(targets.map(aspect=>request(path,{revision,rights_confirmed:true,aspect})));
    refreshTasks().catch(e=>showToast(e.message,true));
    if(gen!==epoch||!project||!dialog.open)return;
    const pane=$("#ed-fields");
    pane.innerHTML=`<h3>本机导出 · v${revision}</h3><p class="ed-note">可继续剪辑或关闭窗口。结果保存在任务队列。</p>`;
    if(targets.length>1&&results.every(r=>r.status==="fulfilled")){
      const ids=results.map(r=>r.value.id).join(",");
      const name=doc().title+" · v"+revision+" · "+targets.map(t=>aspect[t].split(" ")[1]).join("、");
      pane.insertAdjacentHTML("beforeend",`<div class="ed-block ed-all-exports" data-export-name="${esc(name)}">
        <button class="ed-go" data-handoff="zip" data-job="${ids}" disabled>等全部画幅完成后下载 ZIP</button>
        <small>按画幅分目录，包含原始 MP4、主轨字幕（如有）、镜头表、核对单与工程引用。分享前请核对素材信息。</small>
      </div>`);
    }
    for(const [i,result] of results.entries()){
      const row=document.createElement("section");
      row.className="ed-block ed-export-row";
      const label=aspect[targets[i]];
      pane.append(row);
      if(result.status==="rejected"){
        row.innerHTML=`<p class="ed-error">${label} · ${esc(result.reason.message)}</p>`;
        continue;
      }
      const job=result.value;
      row.dataset.exportName=exportName(job);
      row.innerHTML=`<b>${label}</b><progress value="0" max="1"></progress><p role="status">准备渲染…</p>
        ${btn("cancel-job","取消导出",`data-id="${job.id}"`)}`;
      pollExport(row,job.id,label);
    }
  }
  async function pollExport(row,id,label){
    if(!row.isConnected)return;
    const progress=row.querySelector("progress"),status=row.querySelector("[role=status]");
    try{
      const state=await studio("/api/studio/edits/"+id);
      if(!row.isConnected)return;
      if(state.active){
        progress.value=state.done/(state.count+1);
        status.textContent=state.count===state.done?"合成画面和声音…":`完成 ${state.done} / ${state.count} 段`;
      }else{
        const job=await api("/api/tasks/"+id);
        if(!row.isConnected)return;
        if(job.stage!=="rendering"){
          const src=`/api/tasks/${id}/preview?original=true`;
          row.innerHTML=`<b>${label} · ${job.file_path?"成片已保存":"导出未完成"}</b>`+
            (job.file_path?`<video controls preload="metadata" src="${src}"></video>
              <a class="ed-link" href="${src}" download="${esc(exportName(job))}.mp4">下载 MP4 ↓</a>${sidecars(job)}`:
             `<p class="ed-error">${esc(job.last_error||"请在任务队列中核对状态")}</p>`)+
            btn("to-task","查看任务",`data-id="${id}"`);
          const all=$("#ed-fields .ed-all-exports button");
          if(all){
            const rows=Array.from(row.parentElement.querySelectorAll(".ed-export-row"));
            if(rows.some(r=>r.querySelector(".ed-error")))all.textContent="部分画幅未完成，请分开下载";
            else if(rows.every(r=>r.querySelector(".ed-link"))){
              all.disabled=false;all.textContent=`下载全部 ${rows.length} 种画幅与交接文件 ZIP ↓`;
            }
          }
          await refreshTasks();
          return;
        }
      }
      setTimeout(()=>pollExport(row,id,label),700);
    }catch(e){if(row.isConnected)message("请在任务队列核对导出状态 · "+e.message,true);}
  }
  async function openReviews(focus){
    stop();
    const original=project,endpoint=root+route();
    const {items:rows}=await request(route("?view=reviews&limit=100&revision="+original.revision));
    if(original!==project)return;
    FrameflowReviews({dialog,project,rows,head,focus,selection:range(),time,esc,endpoint,headers,
      save:async review=>{
        if((proposal||prior.length)&&!confirm("保存批注会更新工程版本并清除未应用的试剪建议。继续？"))return;
        const response=await request(route("/reviews"),{revision:original.revision,review});
        if(original!==project)return;
        const pins=original.review_pins.filter(p=>p.id!==review.id);
        if(response.item){
          const {id,number,start,end,stale,resolved}=response.item;
          pins.push({id,number,start,end,stale,resolved});
        }
        original.revision=response.revision;original.review_pins=pins;
        prior=[];priorRounds=[];proposal=null;
        $("#ed-version").textContent="本机已保存 · v"+project.revision;
        tracks();fields();
        return response;
      },
      jump:(row,frame)=>{
        rangeIn=row.start;rangeOut=row.end;
        seek(frame,true);tracks();
        message("已选中批注 "+reviewLabel(row)+" · "+row.text);
      }
    });
  }
  async function action(a,target){
    if(a==="close")return close();
    if(["episode","episode-version","speech"].includes(a)){
      if(!discard())return;
      return episodes.open({speech:a==="speech",id:target.dataset.from||project?.id,
        version:a==="episode-version"?Number(target.closest("[data-saved]").dataset.saved):null});
    }
    if(a==="open")return load({project:target.dataset.id});
    if(a==="blank")return load({kind:"blank",title:"未命名剪辑",aspect:"vertical"});
    if(a==="task")return load({kind:"task",id:tasks[+target.dataset.n].id});
    if(a==="library"||a==="tasks"){sourceTab=a;bank();return;}
    if(a==="stickman"){
      const gen=epoch;
      message("正在载入火柴人动画…");
      const pack=await installSkillMaterials("stickman");
      if(gen!==epoch)return;
      const ids=new Set(pack.items.map(m=>m.id));
      items=[...pack.items,...items.filter(m=>!ids.has(m.id))];
      query=$("#ed-search").value="火柴人";
      bank();
      $("#ed-media").scrollTop=0;
      message(`已载入 ${pack.items.length} 段火柴人动画。可选段、加入主轨或画中画。`);
      return;
    }
    if(a==="play")return play();
    if(a==="try-layer"){
      if(playing){stop();seek(head);return;}
      const form=$("#ed-props");
      if(!form.reportValidity())return;
      const l=readProps(form).item;
      if(l.start>=total()||l.hidden)throw Error("请将片段移至主轨范围内，并开启显示。");
      if(dirty)draftProps(form);
      return play(Math.min(l.start+l.frames,total()),l.start,true);
    }
    if(a==="prev"||a==="next"){stop();seek(head+(a==="next"?1:-1),true);return;}
    if(["in","out","fit"].includes(a)){
      scale=a==="fit"?1:a==="in"?Math.min(64,scale*2):Math.max(1,scale/2);
      tracks();return;
    }
    if(a==="reset"){dirty=false;lineDraft=draftView=null;fields();scrub();message();return;}
    if(a==="loop"){loop=!loop;target.setAttribute("aria-pressed",loop);return;}
    if(a==="grade-zero"){
      for(const el of $$(".ed-slider input")){el.value=0;el.dispatchEvent(new Event("input",{bubbles:true}));}
      return;
    }
    if(a==="path"){
      if(dirty)throw Error("请先保存片段属性或当前关键帧。");
      stop();
      const original=project,at=base(chosen),prompt=target.textContent;
      const plan=await request(route("/suggest"),{revision:original.revision,clip:selected(),playhead:at,prompt});
      if(original!==project)return;
      return reviewCut({ops:plan.ops},prompt,at);
    }
    if(["copy-keys","clear-keys","paste-keys","fit-keys"].includes(a)){
      if(dirty)throw Error("请先保存片段属性或当前关键帧。");
      stop();
      if(a==="copy-keys"){
        const frames=Array.from($$("[data-copy-key]:checked"),el=>Number(el.dataset.copyKey));
        if(!frames.length)throw Error("请先勾选要复制的取景。");
        keyClipboard=frames.map(at=>({at:at-frames[0],camera:FrameflowMonitor.camera(clip(),at)}));
        $("#ed-key-paste").innerHTML=pasteTools();
        message("运镜已复制 · 可切换片段或工程，刷新页面后清空");
        return;
      }
      if(a==="clear-keys"){
        keyClipboard=[];$("#ed-key-paste").replaceChildren();return;
      }
      const fit=a==="fit-keys",start=base(chosen);
      if(!fit&&!inside(head))throw Error("播放头需在选中的片段内。");
      const op={op:"paste_keys",clip:selected(),at:fit?0:head-start,keys:keyClipboard,fit};
      return reviewCut({ops:[op]},describe(op),start+op.at);
    }
    if(a==="save-key"||a==="remove-key"){
      if(!inside(head))throw Error("播放头需在选中的片段内。");
      const form=$("#ed-props");
      if(!form.reportValidity())return;
      if(form.dataset.generalDirty)throw Error("请先应用其他片段属性再编辑关键帧。");
      const at=head-base(chosen),camera=a==="save-key"?readKey():null;
      await change([{op:"keyframe",clip:selected(),at,camera}],{at:head});
      if($("#ed-key-form")){$("#ed-key-form").open=true;$("#ed-key-form").scrollIntoView({block:"nearest"});}
      return;
    }
    if(a==="ripple"){
      ripple=!ripple;target.setAttribute("aria-pressed",ripple);
      message(ripple?"联动剪除已开启 · 锁定片段保留原位置":"仅剪主轨 · 附加片段保留原位置");
      return;
    }
    if(a==="range-in"||a==="range-out"||a==="range-clear"){
      stop();
      if(a==="range-in"){rangeIn=head;if(rangeOut<=rangeIn)rangeOut=null;}
      else if(a==="range-out"){rangeOut=head+1;if(rangeIn>=rangeOut)rangeIn=null;}
      else {rangeIn=rangeOut=null;}
      tracks();
      const r=range();
      message(r?`选区 ${time(r.start)} – ${time(r.end-1)} · ${r.end-r.start} 帧`:"已清除选区");
      if(r)$("#ed-region-tools").scrollIntoView({block:"nearest",inline:"nearest"});
      return;
    }
    if(a==="cleanup"){
      if(dirty)throw Error("请先保存字幕改动，再剪字词。");
      stop();
      const original=project;
      batchWords=FrameflowCleanup({dialog,rows:transcript(),lines:[...selectedLines],query:lineFilter.trim(),
        headers,time,seconds,esc,ripple:proposal?.batch?proposal.ops[0].ripple:ripple,url:root+route(),revision:original.revision,
        language:speechLanguage,restore:proposal?.batch,done:()=>{batchWords=null;},
        review:async(op,batch,active)=>{
          const next=await request(route(),{revision:original.revision,ops:[op],dry_run:true});
          if(project!==original||!active())return;
          if(!next.frames)throw Error("所选切点将清空主轨，请至少保留一段。");
          proposal={fromLines:true,project_id:original.id,revision:original.revision,ops:[op],batch,
            summary:`批量剪词 · ${op.cuts.length} 处，缩短 ${seconds(total()-next.frames)} 秒`,
            before:total(),after:next.frames,count:next.timeline.clips.length,layers:next.timeline.layers,at:op.cuts[0].start};
          tab="transcript";prior=[];fields();
        }});
      return;
    }
    if(a==="phrase"||a==="emphasis"){
      if(dirty)throw Error("请先保存字幕改动，再剪字词。");
      stop();
      const line=+target.dataset.line,row=transcript()[line-1];
      const text=$("#ed-line-form textarea");
      const selection=text&&text.selectionStart!==text.selectionEnd?{
        from:Array.from(text.value.slice(0,text.selectionStart)).length,
        to:Array.from(text.value.slice(0,text.selectionEnd)).length
      }:null;
      const emphasis=a==="emphasis";
      const old=emphasis?row.words?.[+target.dataset.word]:null;
      const previous=emphasis?old:proposal?.ops[0]?.op==="cut_words"?proposal.ops[0]:null;
      phrase=FrameflowPhrase({dialog,line,row,time,seconds,headers,ripple,selection,previous,emphasis,
        url:root+route("/phrase"),revision:project.revision,language:speechLanguage,
        done:()=>{phrase=null;},
        review:async(op,summary)=>{
          if(emphasis){
            const {from,to,start,end}=op;
            const words=(row.words||[]).filter(w=>w!==old&&(w.end<=start||w.start>=end));
            words.push({from,to,start,end});words.sort((a,b)=>a.start-b.start);
            const text=Array.from(row.text).slice(from,to).join("");
            await linePlan({op:"highlights",line,words},`第 ${line} 句高亮「${text}」· ${time(start)} – ${time(end)}`,start);
          }else await linePlan(op,summary,op.start);
          lineDraft=null;
        }});
      return;
    }
    if(["split-line","merge-lines"].includes(a)){
      if(dirty)throw Error("请先保存改动，再校准分句。");
      const text=$("#ed-line-form textarea");
      const offset=Array.from(text.value.slice(0,text.selectionStart)).length;
      const op=a==="split-line"?{op:"split_line",line:lineDraft,offset,at:head}:{op:"merge_lines",line:lineDraft};
      return change([op],{tab:"transcript",at:head});
    }
    if((a==="proof"||a==="export")&&dirty)throw Error("请先保存修改。");
    if(!discard())return;
    const i=chosen,n=selected();
    if(["properties","add","assistant","transcript","deliver","versions"].includes(a)){
      if(proposal?.fromLines&&a!=="transcript"||a==="transcript"&&!proposal?.fromLines)proposal=null;
      tab=a;fields();return;
    }
    switch(a){
      case "reviews":return openReviews(target.dataset.note);
      case "group-bind":case "group-break":case "group-require":case "group-release":case "group-reset":
        return groupChange(a);
      case "group-assistant":
        prior=[];proposal=null;useModel=false;cutUnit="speech";tab="assistant";fields();
        $(".ed-dialogue-tools").open=true;$("#ed-duration").focus();return;
      case "trial-listen":{
        const row=transcript()[+target.dataset.line-1];
        stop();return play(transcript()[+target.dataset.end-1].end,row.start);
      }
      case "dialogue-prompt":return dialoguePrompt();
      case "trials":return listTrials();
      case "trial-pair":return compareTrials();
      case "return-round":return returnRound(+target.dataset.round);
      case "trial-resume":case "trial-branch":case "trial-compare":case "trial-delete":
        return useTrial(a,target.closest("[data-trial]").dataset.trial);
      case "proof":return reuse.proof();
      case "evidence":return reuse.evidence(+target.dataset.line);
      case "assemble":{
        stop();
        assembly={lines:selectedLines.size?[...selectedLines]:transcript().map((_,i)=>i+1),padding:3};
        fields();return;
      }
      case "take-up":case "take-down":case "take-copy":case "take-remove":case "take-play":{
        const k=Number(target.closest("[data-take]").dataset.take),list=assembly.lines;
        if(a==="take-play"){const l=transcript()[list[k]-1];stop();return play(l.end,l.start);}
        stop();
        if(a==="take-up"||a==="take-down")return moveTake(k,k+(a==="take-up"?-1:1));
        if(a==="take-copy"){
          if(list.length>=1500)throw Error("每次最多编排 1500 句。");
          list.splice(k,0,list[k]);
        }else list.splice(k,1);
        return refreshTakes(Math.min(list.length-1,k));
      }
      case "take-back":assembly=null;fields();return;
      case "take-plan":return linePlan({op:"assemble",...assembly,ripple},`按新顺序保留 ${assembly.lines.length} 句音画`,0);
      case "all-lines":case "none-lines":{
        selectedLines.clear();
        $$("#ed-lines [data-sentence]").forEach(el=>{
          el.checked=a==="all-lines";if(el.checked)selectedLines.add(+el.dataset.sentence);
        });selectionCount();return;
      }
      case "keep-lines":case "cut-lines":return selectedPlan(a==="keep-lines");
      case "listen-cut":{
        const row=proposal.all[+target.dataset.reviewId],where=base(proposal.ops[0].clip-1)+row.at;
        const r=row.range||{start:where,end:where};
        stop();return play(Math.min(total(),r.end+15),Math.max(0,r.start-15));
      }
      case "discard-prior":prior=[];proposal=null;fields();return;
      case "refine":
        priorCount=proposal.count;prior=proposal.ops;
        priorRounds=proposal.rounds||[{prompt:question||proposal.summary,end:prior.length}];
        question="";proposal=null;fields();$("#ed-question").focus();return;
      case "range-play":stop();return play(range().end,range().start);
      case "range-cut":case "range-keep":{
        const r=range();
        const ranges=a==="range-cut"?[r]:[{start:0,end:r.start},{start:r.end,end:total()}].filter(v=>v.start<v.end);
        if(!ranges.length)throw Error("已选中全部画面。");
        return cutPlan(ranges,a==="range-cut"?"剪掉选区":"仅保留选区");
      }
      case "mark":case "goto-mark":case "prev-mark":case "next-mark":{
        stop();
        const all=points();
        const dest=a==="mark"?head:a==="goto-mark"?+target.dataset.frame:a==="prev-mark"?
          (all.findLast(m=>m.frame<head)||all.at(-1)).frame:(all.find(m=>m.frame>head)||all[0]).frame;
        tab="marker";seek(dest,true);fields();$("#ed-mark-name").select();return;
      }
      case "unmark":return change([{op:"mark",clip:current().i+1,at:current().at,text:""}],{at:head});
      case "key-pos":stop();seek(base(i)+Number(target.dataset.at));return;
      case "layer-pin":case "layer-toggle":{
        const k=a==="layer-pin"?"locked":"hidden";
        return change([{op:"layer_control",index:layerIndex+1,[k]:!focused()[k]}],{layer:layerIndex,at:head});
      }
      case "mix":{
        if(!$("#ed-rights").checked)throw Error("请先确认本次剪辑的素材授权。");
        const src=await renderPreview(undefined,"/mix");
        const a=document.createElement("a");a.href=src;a.download=doc().title+".m4a";a.click();
        setTimeout(()=>URL.revokeObjectURL(src),30000);
        return;
      }
      case "transcribe":return transcribe();
      case "highlights":case "clear-highlights":return highlightLines(a==="clear-highlights");
      case "new-line":{
        stop();
        if(lineAt(head)>=0)throw Error("此处已有字幕，请先定位到空白处，或编辑已有句子。");
        lineDraft=0;fields();$("#ed-line-form textarea").focus();return;
      }
      case "listen-line":case "edit-line":case "locate-line":{
        const index=+target.dataset.line;
        if(a==="edit-line")lineDraft=index;
        const l=focusLine(index);
        if(a==="listen-line")return play(l.end);
        if(a==="edit-line")$("#ed-line-form textarea").focus();
        return;
      }
      case "cut-line":case "clear-line":{
        const line=+target.dataset.line,{start,end}=transcript()[line-1];
        if(a==="cut-line")return cutPlan([{start,end}],`剪掉「${transcript()[line-1].text}」`);
        return change([{op:"edit_line",line,text:""}],{tab:"transcript",at:start});
      }
      case "pack":return inspectPack(target);
      case "cancel-pack":return $("#ed-pack").remove();
      case "save-pack":return $("#ed-pack").savePack();
      case "preview-version":case "compare-version":case "restore-version":case "branch-version":case "forget-version":{
        const revision=Number(target.closest("[data-saved]").dataset.saved);
        const v=project.versions.find(v=>v.revision===revision);
        if(a==="preview-version"){
          message("正在合成命名版本，当前剪辑保持原样…");
          await audition(v);
          return message();
        }
        const version={action:"restore",revision};
        if(a==="compare-version")return reviewCut({version},v.name);
        if(a==="branch-version")return load({kind:"branch",id:project.id,revision:project.revision,saved_revision:revision});
        if(a==="forget-version"){
          if(!confirm(`移除命名版本「${v.name}」？移除后不能撤销。当前剪辑与素材会保留。`))return;
          version.action="forget";
        }
        return change([],{tab:"versions",at:version.action==="restore"?0:head,clip:version.action==="restore"?0:i},null,version);
      }
      case "home":return lobby();
      case "refresh":return load({project:project.id});
      case "json":return download(new Blob([JSON.stringify({schema:"frameflow.timeline.v1",timeline:doc()},null,2)],{type:"application/json"}),"json");
      case "transcript-srt":case "srt":{
        const gen=epoch;
        const response=await fetch(root+route(a==="srt"?"/srt":"/transcript.srt"),{headers});
        if(!response.ok)throw Error("无法读取字幕。");
        const blob=await response.blob();
        if(gen!==epoch)return;
        if(!blob.size)throw Error("请先添加字幕或文字。");
        return download(blob,"srt");
      }
      case "undo":case "redo":return change([],tab==="transcript"?{tab,at:head}:{},a);
      case "export":return deliver();
      case "to-task":close();document.querySelector(`[data-task="${CSS.escape(target.dataset.id)}"]`)?.scrollIntoView();return;
      case "cancel-job":return window.cancelTimeline(target.dataset.id);
      case "batch-add":{
        if(doc().clips.length+pickedMedia.size>120)throw Error("主轨最多 120 段。");
        const ops=[],gen=epoch,at=doc().clips.length;
        for(const m of pickedMedia.values()){
          const v=asset(m)||await studio("/api/studio/timeline-source",m);
          if(gen!==epoch)return;
          ops.push({op:"insert",at:at+ops.length+1,item:{media:m,frames:v.frames||90}});
        }
        if(ops.reduce((s,op)=>s+op.item.frames,total())>54000)throw Error("添加后超过 30 分钟，请用「选段」截取部分原片。");
        await change(ops,{clip:at});
        pickedMedia.clear();if(project)highlightMedia();return;
      }
      case "batch-reset":pickedMedia.clear();highlightMedia();return;
      case "cutaways":{
        stop();proposal=null;prior=[];assembly=null;tab="cutaways";fields();
        $(".ed-inspector").scrollIntoView({block:"nearest"});return;
      }
      case "unpick":pickedMedia.delete(target.dataset.id);highlightMedia();return;
      case "plan-footage":{
        const current=project,prompt=$("#ed-pair").value,broll=footageRequest(prompt);
        const p=await request(route("/suggest"),{revision:current.revision,clip:n,playhead:head,prompt,broll});
        if(current!==project)return;
        proposal={...p,pool:broll.sources,fromLines:true,byMark:prompt==="按标记配画面",at:p.ops[0].item.start};
        tab="transcript";fields();message("可单独换素材、取消勾选或对比这一段。");return;
      }
      case "match-view":return reviewCut({ops:proposal.ops},"配画试剪",+target.dataset.at);
      case "append":case "replace":case "pip":case "source-range":case "pick-source":{
        const task=sourceTab==="tasks",item=(task?tasks:items)[+target.closest("[data-source]").dataset.source];
        if(a==="source-range")return openSource(source(item,task));
        if(a==="pick-source"){
          if(pickedMedia.has(item.id))pickedMedia.delete(item.id);else pickedMedia.set(item.id,source(item,task));
          highlightMedia();return;
        }
        return useSource(source(item,task),a);
      }
      case "text":return addLayer({kind:"text",text:"输入标题",x:50,y:24,size:84,yellow:false},60);
      case "title-preset":{
        const text=$("#ed-new-title").value.trim();
        if(!text){$("#ed-new-title").focus();throw Error("请先填写动态标题文字。");}
        const frames=Math.min(75,total()-head);
        return change([{op:"title",preset:target.dataset.preset,start:head,frames,text}],
          {layer:doc().layers.length,at:head+Math.min(12,Math.floor((frames-1)/2))});
      }
      case "listen-mark":{
        stop();const at=+target.dataset.at;
        return play(Math.min(total(),at+16),Math.max(0,at-15));
      }
      case "accents":case "chapters":{
        stop();
        const current=project,prompt=a==="accents"?"标记重音":"按标记生成章节";
        const accents=a==="accents"?{index:layerIndex+1,gap:+$("#ed-gap").value}:undefined;
        const p=await request(route("/suggest"),{revision:current.revision,clip:n,playhead:head,prompt,accents});
        if(current!==project)return;
        prior=[];question=prompt;useModel=false;proposal=p;tab="assistant";fields();
        $(".ed-plan").scrollIntoView({block:"nearest"});
        message(accents?"点 ▶ 试听重音附近，勾选后应用。":"勾选要生成的章节，可先即时对比。");return;
      }
      case "voice":return voiceSession();
      case "extract":{
        const c=clip();
        if(c.speed!==100||c.mix)throw Error("请对原速、未绑定混音的素材提取原声。");
        return addLayer({kind:"sound",media:c.media,in_frame:c.in_frame,volume:c.volume||100,repeat:false,fade:0},c.frames,base(i),
          c.volume?[{op:"set",clip:n,volume:0}]:[]);
      }
      case "split":return layerIndex>=0?change([{op:"layer_split",index:layerIndex+1,at:head-focused().start}],{layer:layerIndex+1}):change([{op:"split",clip:n,at:head-base(i)}],{clip:i+1});
      case "left":case "right":{
        if(layerIndex>=0){
          const dest=layerIndex+(a==="left"?-1:1);
          return change([{op:"layer_order",index:layerIndex+1,to:dest+1}],{layer:dest});
        }
        const dest=i+(a==="left"?-1:1);
        return change([{op:"move",clip:n,to:dest+1}],{clip:dest});
      }
      case "duplicate":{
        if(layerIndex<0)return change([{op:"duplicate",clip:n}],{clip:i+1});
        const item={...focused()};
        if(item.start+item.frames<total()&&item.start+item.frames*2<=54000)item.start+=item.frames;
        else if(item.content.kind!=="sound")item.content={...item.content,y:(item.content.y+10)%101};
        return change([{op:"layer",item}],{layer:doc().layers.length});
      }
      case "delete":return change([layerIndex>=0?{op:"erase",index:layerIndex+1}:ripple?
        {op:"excise",ripple,ranges:[{start:base(i),end:base(i+1)}]}:{op:"remove",clip:n}]);
      case "example":question=target.textContent;proposal=null;fields();return;
      case "suggest":{
        stop();
        const consent=!!$("#ed-consent")?.checked;
        if(useModel&&!consent)throw Error("请先确认发送范围。");
        if(!useModel&&$("#ed-silence")){
          for(const el of $$("#ed-silence input"))if(!el.reportValidity())return;
        }
        const current=new AbortController(),cancel=$('[data-ed="abort"]');
        controller=current;cancel.hidden=false;cancel.textContent="取消分析";
        const gen=epoch,prompt=question,model=useModel,at=head;
        const command=prompt.trim().replace(/。$/,"");
        const broll=!model&&["按台词配画面","按顺序配画面","按标记配画面"].includes(command)?footageRequest(command):undefined;
        const compact=!model&&/(?:^|[；;\n])\s*(压缩到|精简到|剪到)/.test(command)?{
          unit:cutUnit,groups:!prior.length&&cutUnit==="speech"?speechGroups:undefined,
          must_keep:prior.length?[]:[...mustKeep]
        }:undefined;
        let p;
        try{
          const response=await fetch(root+route("/suggest"),{method:"POST",headers:{...headers,"Content-Type":"application/json"},
            body:JSON.stringify({revision:project.revision,clip:prior.length?Math.min(n,priorCount):n,playhead:head,prompt,model,consent,dialogue:includeDialogue,ripple,silence,prior,broll,compact}),signal:current.signal});
          const raw=await response.text();
          current.signal.throwIfAborted();
          try{p=JSON.parse(raw);}catch{throw Error("无法解析剪辑建议，请检查参数。");}
          if(!response.ok)throw Error(p.error||"生成建议失败。");
        }finally{
          cancel.hidden=true;cancel.textContent="取消预览";
          if(controller===current)controller=null;
        }
        if(gen!==epoch||!project||compact&&compact.unit!==cutUnit||question!==prompt||model!==useModel||selected()!==n||at!==head)return;
        p.rounds=[...(prior.length?priorRounds:[]),{prompt,end:p.ops.length}];
        if(p.ops.length===1&&p.ops[0].op==="cut_words")p.at=p.ops[0].start;
        if(p.ops.length===1&&p.ops[0].op==="cut_phrases"){
          p.at=p.ops[0].cuts[0].start;
          if(p.batch)for(const h of p.batch.results)h.checked=h.start!=null;
        }
        if(broll&&!prior.length){p.pool=broll.sources;p.byMark=command==="按标记配画面";}
        proposal=p;fields();
        $(".ed-plan").scrollIntoView({block:"nearest"});
        message("已生成建议，尚未修改工程。");return;
      }
      case "dismiss":if(proposal?.pool&&proposal.fromLines)tab="cutaways";proposal=null;prior=[];fields();return;
      case "compare-plan":{
        const word=proposal.ops.length===1&&proposal.ops[0].op==="cut_words";
        const at=proposal.pool?proposal.ops[0].item.start:
          word?Math.max(0,proposal.ops[0].start-15):proposal.fromLines?Math.max(0,proposal.at-8):null;
        return reviewCut({ops:proposal.ops},"试剪草稿",at,null,proposal.rounds?proposal.ops:null);
      }
      case "back-to-plan":return closeAudition();
      case "audition":case "accept-plan":case "apply-suggestion":
        if(!proposal||proposal.project_id!==project.id||proposal.revision!==project.revision)throw Error("建议已过期。");
        if(a==="audition")return audition();
        closeAudition();
        if(proposal.fromLines)lineFilter="";
        return change(proposal.ops,proposal.fromLines?{tab:"transcript",at:proposal.at}:{tab:"assistant"});
    }
  }
  dialog.addEventListener("submit",e=>{
    e.preventDefault();
    if(e.target.id==="ed-glossary")return run("正在保存专名表…",()=>reuse.saveTerms(e.target.elements.terms.value));
    if(e.target.id==="ed-copy"){
      const f=e.target.elements;
      const tags=f.tags.value.split(/[,，#＃]/).map(v=>v.trim()).filter(Boolean);
      return run("正在更新本期文案…",()=>change([{op:"copywriting",description:f.description.value,tags}],{tab:"deliver",at:head}));
    }
    if(e.target.id==="ed-save-version"){
      const name=$("#ed-version-name").value.trim();
      return run("正在保存版本…",()=>change([],{tab:"versions",at:head},null,{action:"save",name}));
    }
    if(e.target.id==="ed-mark-form"){
      const x=current(),text=$("#ed-mark-name").value.trim();
      if(!text){message("请填写标记内容。",true);return;}
      return run("正在保存标记…",()=>change([{op:"mark",clip:x.i+1,at:x.at,text}],{clip:x.i,at:head}));
    }
    if(e.target.id==="ed-trial-form")run("正在本机保存试剪…",saveTrial);
    if(e.target.id==="ed-props")run("正在保存…",()=>props(e.target));
    if(e.target.id==="ed-line-form")run("正在保存字幕…",()=>saveLine(e.target));
    if(e.target.id==="ed-style-form")run("正在更新字幕…",()=>change([{op:"caption_style",style:readStyle(e.target)}],{tab:"transcript",at:head}));
  });
  dialog.addEventListener("click",e=>{
    const button=e.target.closest("[data-ed]");
    if(button){
      const a=button.dataset.ed;
      if(a==="close")return close();
      if(a==="abort"){controller?.abort();message("已"+button.textContent+"。");return;}
      if(button.disabled)return;
      const note={play:precise?"正在本机合成预览…":"","listen-line":precise?"正在本机合成预览…":"",mix:"正在本机导出混音…",transcribe:"正在本机识别主轨语音，完成后可核对字幕…",audition:"正在合成建议预览，工程保持原样…",suggest:"正在分析剪辑要求…",export:"正在提交导出…",refresh:"正在读取…"}[a];
      return run(note||"",()=>action(a,button));
    }
    if(busy||!project)return;
    if(e.target.id==="ed-wave"){
      stop();
      const box=e.target.getBoundingClientRect();
      return seek(base(chosen)+Math.floor(clip().frames*(e.clientX-box.left)/box.width));
    }
    const layer=e.target.closest("[data-layer]");
    if(layer)return select(chosen,+layer.dataset.layer);
    const part=e.target.closest("[data-clip]");
    if(part){
      const idx=+part.dataset.clip;
      if(e.target.dataset.knot){
        select(idx,-1,base(idx)+Number(e.target.dataset.knot));
        if($("#ed-key-form")){$("#ed-key-form").open=true;$("#ed-key-form").scrollIntoView({block:"nearest"});}
        return;
      }
      const pos=e.detail?Math.max(base(idx),Math.min(base(idx+1)-1,frameAt(e))):base(idx);
      select(idx,-1,pos);
    }
  });
  dialog.addEventListener("input",e=>{
    const f=e.target;
    if(f.hasAttribute("data-copy-key"))return;
    if(f.name==="animate"){
      $("#ed-motion").hidden=!f.checked;
      $$("#ed-motion input").forEach(field=>field.disabled=!f.checked);
    }
    const form=f.closest("#ed-props");
    if(form){
      stop();
      if(f.name==="plate")form.elements.yellow.disabled=f.value==="sun";
      if(f.name==="cover"){
        form.elements.width.disabled=f.checked;
        $(".ed-cover-info").hidden=!f.checked;
        if(f.checked)form.elements.width.value=form.elements.width.defaultValue;
      }
      if(f.name==="voice"){
        form.elements.duck.disabled=f.checked;
        if(f.checked)form.elements.duck.checked=false;
      }
      const key=f.name.startsWith("key_");
      if((key&&form.dataset.generalDirty)||(!key&&form.dataset.keyDirty)){
        if(f.type==="checkbox")f.checked=!f.checked;
        else if(f.tagName==="SELECT")f.selectedIndex=Array.from(f.options).findIndex(o=>o.defaultSelected);
        else f.value=f.defaultValue;
        if(f.name==="animate")$("#ed-motion").hidden=!f.checked;
        message(key?"请先应用其他属性，再调整关键帧。":"请先写入当前关键帧，再修改其他属性。",true);
        return;
      }
      if(f.type==="range")f.nextElementSibling.value=f.value;
      form.dataset[key?"keyDirty":"generalDirty"]="1";
      dirty=true;draftProps(form);
      message(key?"取景预览 · 点「写入关键帧」保存":"属性预览 · 点击「应用修改」保存");
    }
    if(f.id==="ed-mark-name"||f.closest("#ed-glossary,#ed-copy"))dirty=true;
    if(f.closest("#ed-line-form")){dirty=true;message("字幕尚未应用 · 点击「保存字幕」保存");}
    if(f.closest("#ed-style-form")){
      dirty=true;stop();showResult=false;
      if(f.form.checkValidity()){draftView={...doc(),caption_style:readStyle(f.form)};scrub();}
      message("字幕样式预览 · 点「应用样式」保存");
    }
    if(f.closest("#ed-silence")&&f.validity.valid){silence[f.name]=f.valueAsNumber;}
    if(f.dataset.sentence){selectedLines[f.checked?"add":"delete"](+f.dataset.sentence);selectionCount();}
    if(f.id==="ed-line-search"){lineFilter=f.value;listLines();}
    if(f.id==="ed-range"){stop();seek(f.valueAsNumber,true);}
    if(f.id==="ed-search"){query=f.value;bank();}
    if(f.id==="ed-question"){question=f.value;proposal=null;$(".ed-plan")?.remove();if($("#ed-consent"))$("#ed-consent").checked=false;}
  });
  dialog.addEventListener("change",e=>{
    const el=e.target;
    if(el.id==="ed-pair")$("#ed-lines-label").hidden=el.value==="按标记配画面";
    if(el.dataset.swap!=null){
      if(busy){el.selectedIndex=Array.from(el.options).findIndex(o=>o.defaultSelected);return;}
      return run("正在检查替换素材…",()=>swapFootage(el));
    }
    if(el.dataset.review!=null){
      if(busy){el.checked=!el.checked;return;}
      return run("正在核对所选项…",()=>reviewChange(el));
    }
    if(el.id==="ed-unit"){
      cutUnit=el.value;
      if(proposal){
        const open=$(".ed-dialogue-tools")?.open;
        proposal=null;fields();
        if(open)$(".ed-dialogue-tools").open=true;
      }
      else $("#ed-unit-info").textContent=unitHint();
      return;
    }
    if(el.id==="ed-intent")$("#ed-duration-wrap").hidden=el.value!=="compact";
    if(el.id==="ed-trial-a"||el.id==="ed-trial-b"){
      const other=$(el.id==="ed-trial-a"?"#ed-trial-b":"#ed-trial-a");
      if(other.value===el.value)other.value=Array.from(el.options).find(o=>o.defaultSelected).value;
      for(const select of [el,other]){
        const value=select.value;
        for(const opt of select.options)opt.defaultSelected=opt.value===value;
      }
    }
    if(el.id==="ed-dialogue"){includeDialogue=el.checked;$("#ed-consent").checked=false;}
    if(el.id==="ed-quality"){
      stop();precise=el.value==="precise";showResult=precise&&!!previewUrl&&!dirty;
      seek(head);message(precise?"精确合成 · 播放时生成当前版本预览":"实时播放 · 转场、调色和混音以精确合成为准");return;
    }
    if(el.dataset.file){
      const files=[...el.files];el.value="";
      return run("正在读取文件…",()=>upload(el.dataset.file,files));
    }
    if(el.id==="ed-aspect"||el.id==="ed-title"){
      const key=el.id==="ed-aspect"?"aspect":"title",value=el.value.trim();
      if(busy||doc()[key]===value||!discard()){el.value=doc()[key];return;}
      return run("正在保存…",async()=>{
        try{await change([{op:"canvas",[key]:value}],{at:head});}
        catch(e){if(project)el.value=doc()[key];throw e;}
      });
    }
    if(el.id==="ed-engine"){useModel=el.value==="model";proposal=null;fields();}
    if(el.id==="ed-speech-lang")speechLanguage=el.value;
    if(el.id==="ed-padding")assembly.padding=Number(el.value);
  });
  dialog.addEventListener("keydown",e=>{
    if(e.key==="Enter"&&e.target.id==="ed-question"&&(e.ctrlKey||e.metaKey)&&!e.isComposing){e.preventDefault();$('[data-ed="suggest"]')?.click();return;}
    if(e.key==="Enter"&&e.target.id==="ed-title"){e.preventDefault();e.target.blur();return;}
    if(!project||e.target.closest("#ed-audition,#ed-source,#ed-compare,#ed-voice,#ed-phrase,#ed-cleanup")||e.target.matches("input,textarea,select")||busy||e.altKey)return;
    const mod=e.ctrlKey||e.metaKey,key=e.key.toLowerCase();
    const a=mod?key==="z"?(e.shiftKey?"redo":"undo"):key==="y"?"redo":null:
      ({" ":"play",s:"split",i:"range-in",o:"range-out",m:"mark",r:"reviews","[":"prev-mark","]":"next-mark",
        delete:tab==="transcript"?null:"delete",arrowleft:"prev",arrowright:"next"})[key];
    if(a){e.preventDefault();$(`[data-ed="${a}"]`)?.click();}
  });
  function frameAt(e){
    const box=$("#ed-tracks").getBoundingClientRect();
    return Math.max(0,Math.min(total()-1,Math.round((e.clientX-box.left)/box.width*total())));
  }
  dialog.addEventListener("pointerdown",e=>{
    if(!project||busy||e.button!==0||e.target.closest("#ed-compare"))return;
    if(e.target.id==="ed-resize"){
      const grip=e.target,h=$(".ed-cut").clientHeight;
      grip.setPointerCapture(e.pointerId);
      grip.onpointermove=ev=>sizeTimeline(h+e.clientY-ev.clientY);
      grip.onpointerup=grip.onpointercancel=()=>{grip.onpointermove=null;};
      return;
    }
    if(!total()||e.target.closest(".ed-flag"))return;
    const handleBox=e.target.closest("[data-stage-layer]");
    if(handleBox&&!showResult){
      if(dirty||playing){message("请先暂停并保存当前修改。");return;}
      const id=+handleBox.dataset.stageLayer,l=doc().layers[id];
      if(l.locked){message("片段已锁定，请在属性中解锁。");return;}
      if(l.content.cover){select(chosen,id,head);return;}
      const box=$("#ed-stage").getBoundingClientRect(),item=handleBox.getBoundingClientRect();
      const text=l.content.kind==="text",w=text?box.width:box.width-item.width,h=text?box.height:box.height-item.height;
      const {x,y}=l.content;
      let to={x,y};
      stop();e.preventDefault();
      handleBox.setPointerCapture(e.pointerId);
      handleBox.onpointermove=ev=>{
        const move=(v,dx,size)=>{
          if(size<1)return v;
          const n=clamp(Math.round(v+100*dx/size),0,100);
          return !ev.altKey&&Math.abs(n-50)<2?50:n;
        };
        to={x:move(x,ev.clientX-e.clientX,w),y:move(y,ev.clientY-e.clientY,h)};
        handleBox.style.left=w*to.x/100+"px";handleBox.style.top=h*to.y/100+"px";
        message(`水平 ${to.x}% · 垂直 ${to.y}%`);
      };
      handleBox.onpointerup=handleBox.onpointercancel=ev=>{
        handleBox.onpointermove=handleBox.onpointerup=handleBox.onpointercancel=null;
        scrub();
        if(ev.type!=="pointerup")return;
        if(to.x===x&&to.y===y){select(chosen,id,head);return;}
        run("正在保存位置…",()=>change([{op:"layer",index:id+1,item:{...l,content:{...l.content,...to}}}],{layer:id,at:head}));
      };
      return;
    }
    const layer=e.target.closest("#ed-tracks [data-layer]");
    if(layer){
      const id=Number(layer.dataset.layer),l=doc().layers[id],origin=frameAt(e);
      if(l.locked)return;
      const edge=e.target.dataset.edge;
      if(edge){
        stop();e.preventDefault();
        const edgeNode=e.target;
        let left=0,right=0;
        edgeNode.setPointerCapture(e.pointerId);
        edgeNode.onpointermove=ev=>{
          const delta=frameAt(ev)-origin;
          left=edge==="left"?clamp(delta,0,l.frames-1):0;
          right=edge==="right"?clamp(-delta,0,l.frames-1):0;
          layer.style.left=pct(l.start+left);
          layer.style.width=pct(Math.min(l.frames-right,total()-l.start)-left);
          message("片段时长 "+time(l.frames-left-right));
        };
        edgeNode.onpointerup=edgeNode.onpointercancel=ev=>{
          edgeNode.onpointermove=edgeNode.onpointerup=edgeNode.onpointercancel=null;
          tracks();
          if(ev.type==="pointerup"&&(left||right)&&discard())
            run("正在裁剪…",()=>change([{op:"layer_trim",index:id+1,left,right}],{layer:id}));
        };
        return;
      }
      let next=l.start;
      const snaps=[0,head,...doc().clips.map((_,i)=>base(i+1)),...points().map(p=>p.frame),
        ...doc().layers.flatMap((v,i)=>i===id?[]:[v.start,v.start+v.frames])];
      const tolerance=6*total()/$("#ed-tracks").clientWidth;
      layer.setPointerCapture(e.pointerId);
      layer.onpointermove=event=>{
        if(Math.abs(event.clientX-e.clientX)<4)return;
        next=l.start+frameAt(event)-origin;
        if(!event.altKey){
          const start=snaps.find(n=>Math.abs(n-next)<=tolerance);
          const end=snaps.find(n=>Math.abs(n-next-l.frames)<=tolerance);
          if(start!==undefined)next=start;
          else if(end!==undefined)next=end-l.frames;
        }
        next=Math.max(0,Math.min(next,total()-1,54000-l.frames));
        layer.style.left=pct(next);
        message("开始时间 "+time(next)+" · 按住 Alt 关闭吸附");
      };
      layer.onpointerup=layer.onpointercancel=event=>{
        layer.onpointermove=layer.onpointerup=layer.onpointercancel=null;
        layer.style.left=pct(l.start);
        if(event.type==="pointerup"&&next!==l.start&&discard()){
          run("正在移动片段…",()=>change([{op:"layer",index:id+1,item:{...l,start:next}}],{layer:id}));
        }
      };
      return;
    }
    const side=e.target.dataset.trim;
    const ruler=e.target.closest("#ed-tracks .ed-rule")||e.target.matches(".ed-lane,.ed-mainrow");
    if(!side&&!ruler)return;
    e.preventDefault();stop();
    const i=Number(e.target.closest("[data-clip]")?.dataset.clip);
    const handle=e.target;
    handle.setPointerCapture(e.pointerId);
    const move=event=>seek(frameAt(event),!side);
    if(ruler)move(e);
    const end=event=>{
      handle.removeEventListener("pointermove",move);
      handle.removeEventListener("pointerup",end);
      handle.removeEventListener("pointercancel",end);
      if(side&&event.type==="pointerup"&&Math.abs(event.clientX-e.clientX)>3&&discard()){
        const at=Math.max(base(i),Math.min(base(i+1)-1,frameAt(event)));
        const left=side==="left"?at-base(i):0,right=side==="right"?base(i+1)-at-1:0;
        const start=left?base(i):base(i+1)-right,end=left?base(i)+left:base(i+1);
        if(left||right)run("正在裁剪…",()=>change([ripple?{op:"excise",ripple,ranges:[{start,end}]}:{op:"trim",clip:i+1,left,right}],{clip:i}));
      }
    };
    handle.addEventListener("pointermove",move);
    handle.addEventListener("pointerup",end);
    handle.addEventListener("pointercancel",end);
  });
  function sizeTimeline(v){
    $(".ed-shell").style.setProperty("--ed-height",clamp(v,185,Math.max(220,dialog.clientHeight-350))+"px");
  }
  dialog.addEventListener("keydown",e=>{
    if(e.target.id==="ed-resize"&&["ArrowUp","ArrowDown"].includes(e.key)){
      e.preventDefault();sizeTimeline($(".ed-cut").clientHeight+(e.key==="ArrowUp"?25:-25));
    }
  });
  dialog.addEventListener("wheel",e=>{
    if(!e.ctrlKey||!e.target.closest("#ed-scroll")||!project||!total())return;
    e.preventDefault();
    const el=$("#ed-scroll"),x=e.clientX-el.getBoundingClientRect().left;
    const at=(el.scrollLeft+x)/el.scrollWidth;
    scale=clamp(scale*(e.deltaY>0?.8:1.25),1,64);tracks();
    el.scrollLeft=at*el.scrollWidth-x;
  },{passive:false});
  document.addEventListener("visibilitychange",()=>{if(document.hidden){recording?.stop();compare?.pause();phrase?.pause();batchWords?.pause();if(playing){stop();seek(head);}}});
  window.addEventListener("pagehide",()=>recording?.close());
  dialog.addEventListener("dragstart",e=>{
    const from=e.target.closest("[draggable=true]");
    if(!from||busy){e.preventDefault();return;}
    drag=from.dataset.take!==undefined?{take:+from.dataset.take}:from.dataset.clip!==undefined?{clip:+from.dataset.clip}:{source:+from.dataset.source};
    e.dataTransfer.setData("text/plain","frameflow");
    e.dataTransfer.effectAllowed="copyMove";
  });
  dialog.addEventListener("dragend",()=>{drag=null;});
  dialog.addEventListener("dragover",e=>{if(drag&&e.target.closest(drag.take!=null?"[data-take]":"#ed-tracks"))e.preventDefault();});
  dialog.addEventListener("drop",e=>{
    if(drag?.take!=null){
      const row=e.target.closest("[data-take]");
      if(row&&assembly&&!busy){e.preventDefault();moveTake(drag.take,+row.dataset.take);}
      drag=null;return;
    }
    if(!drag||!e.target.closest("#ed-tracks"))return;
    e.preventDefault();
    const d=drag;drag=null;
    if(!discard())return;
    const to=doc().clips.findIndex((c,i)=>frameAt(e)<base(i+1));
    if(d.clip!==undefined){
      if(to>=0&&to!==d.clip)run("正在调序…",()=>change([{op:"move",clip:d.clip+1,to:to+1}],{clip:to}));
    }else{
      const task=sourceTab==="tasks",item=(task?tasks:items)[d.source];
      const index=to<0?0:to+(frameAt(e)-base(to)>doc().clips[to].frames/2?1:0);
      run("正在添加素材…",()=>useSource(source(item,task),"insert",index));
    }
  });
})();
