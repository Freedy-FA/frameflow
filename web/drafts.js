"use strict";

// The browser's hot copy survives a refresh between keystrokes. Each server
// write has its own revision, so a second tab forks instead of overwriting.
function createDraftLibrary({studio,current,persist,restore,next,busy}) {
  const box=document.querySelector("#st-drafts"), esc=escapeHtml;
  const note=document.querySelector("#draft-state");
  const uuid=()=>crypto.randomUUID();
  const keys="plan report references studyTitles studyId studyRules topic notes trend level aspect voice subtitles music musicName source skill skillTiming quick undoSkill remix originalAudio".split(" ");
  const snapshot=d=>{
    const data=Object.fromEntries(keys.map(k=>[k,d[k]]));
    // Explicitly saved studies own retellings. They are not part of a board.
    data.report={...d.report,recaps:[]};
    return JSON.stringify(data);
  };
  let entry=null, working=Promise.resolve(), timer=0;
  const tell=(msg,error=false)=>{note.textContent=msg;note.dataset.error=String(error);};
  function flush(row=entry){
    if(!row||!row.json)return Promise.resolve();
    clearTimeout(timer);
    const data=row.json;
    if(row.queued?.data===data)return row.queued.op;
    // A -> B -> A still needs a final write if B is in flight.
    if(!row.queued&&row.saved===data)return Promise.resolve();
    const save=async()=>{
      if(row.saved===data){
        if(row===entry&&row.json===data)tell("分镜已保存到本机");
        return;
      }
      const result=await studio("drafts",{...row.ref,data:JSON.parse(data)});
      Object.assign(row.ref,{revision:result.revision,id:result.id});
      row.saved=data;
      if(row===entry){
        persist();
        if(row.json===data&&row.queued?.op===op)tell("分镜已保存到本机");
      }
      if(result.forked)showToast("另一窗口已修改这版分镜，已为当前修改另存一份。");
    };
    const op=working.then(save);
    row.queued={op,data};
    working=op.catch(e=>{
      if(row===entry)tell("本机保存失败 · 点此重试",true);
      showToast("未能保存到工作台 · "+e.message,true);
    }).finally(()=>{if(row.queued?.op===op)row.queued=null;});
    return op;
  }
  function track(){
    const d=current();
    if(entry&&(!d.plan||d.draft!==entry.ref)){
      flush().catch(()=>{});
      entry=null;
    }
    note.hidden=!d.plan;
    if(!d.plan){delete d.draft;return;}
    d.draft??={id:uuid(),group:uuid()};
    if(!entry)entry={ref:d.draft,saved:null,json:null};
    const data=snapshot(d);
    if(data===entry.json)return;
    entry.json=data;
    clearTimeout(timer);
    if(!entry.queued&&data===entry.saved){tell("分镜已保存到本机");return;}
    tell("正在保存分镜…");
    timer=setTimeout(()=>flush().catch(()=>{}),550);
  }
  // Call before changing the topic or replacing a plan. Keep the old working
  // copy in its family, with its original topic, sources, cuts and captions.
  function fork(independent=false){
    const d=current();
    if(!d.plan)return;
    flush().catch(()=>{});
    d.draft={id:uuid(),group:independent?uuid():d.draft?.group||uuid()};
    entry=null;
  }
  async function protect(){
    track();
    await flush();
    await working;
  }
  note.onclick=()=>protect().catch(()=>{});
  window.addEventListener("pagehide",()=>flush().catch(()=>{}));
  document.addEventListener("visibilitychange",()=>{if(document.hidden)flush().catch(()=>{});});
  const list=box.querySelector(".draft-list"),status=box.querySelector("[role=status]");
  const field=box.querySelector("[name=version]"),search=box.querySelector("[type=search]");
  let rows=[],pending=false;
  function draw(){
    const q=search.value.trim().toLowerCase(), d=current();
    const groups=new Map();
    for(const row of rows){
      if(q&&![row.name,row.title,row.topic].some(v=>v?.toLowerCase().includes(q)))continue;
      if(!groups.has(row.group))groups.set(row.group,[]);
      groups.get(row.group).push(row);
    }
    const size={vertical:"9:16",landscape:"16:9",square:"1:1"};
    list.innerHTML=Array.from(groups.values(),g=>`<section><h3>${esc(g.at(-1).title||"未命名")} <small>· ${g.length} 版</small></h3>
      ${g.map(row=>{
        const active=d.plan&&d.draft?.id===row.id;
        return `<article data-draft="${esc(row.id)}"><div><b>${esc(row.name||row.title||"自动保存")}${active?" · 正在编辑":""}</b>
        <small>${shortDate(row.updated_at)}　${size[row.aspect]} · ${row.count} 镜 · ${row.name?"命名版本":"自动保存"}</small>
        ${row.topic&&row.topic!==row.title?`<small>${esc(row.topic)}</small>`:""}</div>
        <div class="st-row"><button class="mini-button" data-do="restore" ${active?"disabled":""}>打开</button>
        <button class="mini-button" data-do="next">做下一期</button>
        ${active?"":'<button class="mini-button" data-do="delete">删除</button>'}</div></article>`;
      }).join("")}</section>`).join("")||"<p>暂无匹配的分镜。排好第一版后，这里会自动保存。</p>";
  }
  search.oninput=draw;
  async function execute(fn){
    if(pending||busy())return;
    pending=true;status.textContent="";
    const content=box.querySelector(".draft-content");
    content.inert=true;
    content.querySelectorAll("button,input").forEach(el=>{if(!el.disabled){el.disabled=true;el.dataset.pending="1";}});
    try{await fn();}
    catch(e){status.textContent=e.message;}
    finally{
      pending=false;content.inert=false;
      content.querySelectorAll("[data-pending]").forEach(el=>{el.disabled=false;delete el.dataset.pending;});
    }
  }
  async function refresh(){rows=await studio("drafts");draw();}
  function open(){
    if(busy()||pending)return;
    box.querySelector("form").hidden=!current().plan;
    field.value=search.value="";
    list.textContent="正在读取本机分镜…";
    box.showModal();
    execute(async()=>{await protect();await refresh();});
  }
  box.oncancel=e=>{if(pending)e.preventDefault();};
  box.querySelector("[data-dismiss]").onclick=()=>{if(!pending)box.close();};
  box.onsubmit=e=>{
    e.preventDefault();
    execute(async()=>{
      const name=field.value.trim();
      if(!name)throw Error("请填写版本名。");
      await protect();
      await studio("drafts",{id:uuid(),group:entry.ref.group,name,data:JSON.parse(entry.json)});
      search.value=field.value="";await refresh();
      showToast("已保留命名版本。");
    });
  };
  list.onclick=e=>{
    const action=e.target.closest("[data-do]")?.dataset.do;
    if(!action)return;
    const row=rows.find(v=>v.id===e.target.closest("[data-draft]").dataset.draft);
    execute(async()=>{
      const url="drafts/"+encodeURIComponent(row.id);
      if(action==="delete"){
        if(!confirm(`删除「${row.name||row.title}」这份分镜记录？素材、其他版本与成片均保留。`))return;
        await studio(url,{revision:row.revision},"DELETE");
        return refresh();
      }
      const saved=await studio(url);
      if(saved.revision!==row.revision){await refresh();throw Error("分镜刚刚被修改，请重新选择。");}
      if(action==="next"){
        if(await next(saved.data,saved.group))box.close();
      }else{
        await restore(saved.data,saved.name?{id:uuid(),group:saved.group}:{id:saved.id,group:saved.group,revision:saved.revision});
        box.close();
      }
    });
  };
  return {track,protect,fork,open};
}
