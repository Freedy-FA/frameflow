"use strict";

const reviewLabel=row=>"#"+String(row.number).padStart(2,"0");

// Keep each interval at its actual time. Only group badges that would
// cover one another at this zoom, including those at the right edge.
function layoutReviewPins(lane,pins,total,time){
  if(!lane||!total)return;
  const width=lane.clientWidth;
  if(!width||Number(lane.dataset.width)===width)return;
  lane.dataset.width=width;
  const visible=pins.filter(r=>!r.stale).sort((a,b)=>a.start-b.start||a.number-b.number);
  const labelWidth=Math.min(width,Math.max(46,...visible.map(r=>14+7*reviewLabel(r).length)));
  const groups=[];
  const ranges=visible.map(r=>{
    const start=width*r.start/total;
    const left=Math.min(start,width-labelWidth);
    const last=groups.at(-1);
    if(last&&left<last.left+labelWidth+3)last.rows.push(r);
    else groups.push({left,rows:[r]});
    return `<i aria-hidden="true" class="${r.resolved?"done":""}" style="left:${start}px;width:${width*(r.end-r.start)/total}px"></i>`;
  });
  lane.innerHTML=ranges.join("")+groups.map(({left,rows})=>{
    const pending=rows.filter(r=>!r.resolved).length;
    const label=rows.length>1?rows.length+" 条":reviewLabel(rows[0]);
    const summary=rows.length>1?`${label}批注 · ${pending} 待处理`:`批注 ${label} · ${pending?"待处理":"已处理"}`;
    const title=time(rows[0].start)+" · "+summary;
    return `<button type="button" data-ed="reviews" data-note="${rows.map(r=>r.id).join(",")}"
      aria-label="查看${title}" title="${title}" class="${pending?"":"done"}"
      style="left:${left}px;width:${labelWidth}px">${label}</button>`;
  }).join("");
}

// Only this dialog reads note bodies. A spatial annotation is drawn on a
// revision-pinned composited image, never on an in-flight browser video seek.
function FrameflowReviews({dialog,project,rows,selection,head,focus,time,esc,endpoint,headers,save,jump}) {
  const box=document.createElement("dialog");
  box.id="ed-reviews";
  box.setAttribute("aria-label","画面批注");
  box.innerHTML=`
    <header class="ed-row"><h3>画面批注</h3><small id="er-count"></small>
      <button type="button" data-er="new" ${project.frames?"":"disabled"}>＋ 新建批注</button>
      <button type="button" class="ed-close" data-er="close" aria-label="关闭批注">×</button></header>
    <div class="er-grid"><aside><div class="ed-row">
      <select aria-label="筛选批注"><option value="all">全部批注</option><option value="open">待处理</option><option value="done">已处理</option></select>
      <input type="search" aria-label="搜索批注" placeholder="正文或 #03"></div>
      <div class="er-list"></div></aside>
      <section class="er-detail"></section></div>
    <footer><small role="status"></small><small>批注只保存在本机工程中，不进入成片、模板和交接包。</small></footer>`;
  dialog.append(box);
  const pick=q=>box.querySelector(q);
  const list=pick(".er-list"),detail=pick(".er-detail");
  const group=new Set(focus?.split(","));
  const filter=pick("select");
  if(group.size>1){
    filter.add(new Option(`此处 · ${group.size} 条`,"group"),0);
    filter.value="group";
  }
  const button=(action,label,cls="")=>`<button type="button" class="${cls}" data-er="${action}">${label}</button>`;
  const span=r=>r.end===r.start+1?time(r.start):time(r.start)+" – "+time(r.end-1);
  const say=(text="",error=false)=>{
    const el=pick("[role=status]");
    el.textContent=text;
    el.classList.toggle("ed-error",error);
  };
  let current=null,editing=false,dirty=false,saving=false,region=null,interval=null,controller=null;
  const cached=new Map();
  let frameAt;
  function cancelFrame(){
    controller?.abort();
    controller=null;
  }
  function close(){
    cancelFrame();
    box.close();
    box.remove();
  }
  const leave=()=>!saving&&(!dirty||confirm("放弃还没保存的批注内容？"));
  box.oncancel=e=>{e.preventDefault();if(leave())close();};
  box.onkeydown=e=>e.stopPropagation();
  box.onpointerdown=e=>e.stopPropagation();
  box.oninput=e=>{
    e.stopPropagation();
    if(e.target.closest("aside")){
      const visible=renderList();
      if(!dirty&&!editing&&!saving&&!visible.includes(current)){
        if(visible.length)show(visible[0]);
        else{
          cancelFrame();
          current=null;
          say();
          detail.innerHTML='<p class="ed-note">没有匹配的批注。请更换筛选条件或搜索词。</p>';
        }
      }
    }
    else if(e.target.id!=="er-match")dirty=true;
  };
  function renderList(){
    const mode=filter.value,q=pick("input").value.trim().toLowerCase();
    const number=/^[#＃](\d+)$/.exec(q);
    const visible=rows.filter(r=>
      (mode==="group"?group.has(r.id):mode==="all"||r.resolved===(mode==="done"))&&
      (number?r.number===Number(number[1]):r.text.toLowerCase().includes(q)));
    pick("#er-count").textContent=`${rows.filter(r=>!r.resolved).length} 待处理 · v${project.revision}`;
    list.innerHTML=visible.map(r=>`
      <button type="button" data-row-id="${r.id}" aria-pressed="${r===current}">
        <small><strong>${reviewLabel(r)}</strong> ${r.stale?"需核对位置":r.resolved?"已处理":r.reply?"处理中":"待处理"}</small>
        <b>${span(r)}</b>
        <span>${esc(r.text)}</span>
      </button>`).join("")||`<p class="ed-note">${rows.length?"没有匹配的批注":"在时间线上按 I 和 O 选一段，或直接在当前帧写批注。"}</p>`;
    list.querySelector("[aria-pressed=true]")?.scrollIntoView({block:"nearest"});
    return visible;
  }
  function matchPicker(matches){
    if(!matches?.length)return "";
    return `<div class="er-matches">
      <b>在新剪辑中找到了 ${matches.length} 处相同的原片</b>
      <div class="ed-row">
        <select id="er-match" aria-label="原片候选区间">
          ${matches.length>1?'<option value="" selected disabled>选择要核对的区间</option>':""}
          ${matches.map((m,i)=>`<option value="${i}">${span(m)}</option>`).join("")}
        </select>${button("match","核对新位置")}
      </div></div>`;
  }
  function show(row,{edit=false,reanchor=false,single=false,match=null}={}){
    cancelFrame();
    current=row;
    editing=edit;
    dirty=false;
    region=reanchor?null:row?.region??null;
    interval=match||(row&&!reanchor?{start:row.start,end:row.end}:(!single&&selection)||{start:head,end:head+1});
    frameAt=interval.start;
    detail.scrollTop=0;
    say();
    renderList();
    if(!row&&!edit){detail.innerHTML="<p>主轨为空。加入素材后可新建画面批注。</p>";return;}
    const stale=row?.stale&&!reanchor&&!match;
    const canJump=row&&!stale&&!edit;
    const {start,end}=interval;
    const samples=canJump?row.sample_frames:[...new Set([start,Math.floor((start+end-1)/2),end-1])];
    detail.innerHTML=`
      <div class="ed-row"><h3>${row?reviewLabel(row)+" · ":""}${edit?(row?"修改批注":"新建批注"):row.resolved?"已处理":"待处理"}</h3>
      <b class="er-time">${span(interval)}</b>
      <small>${interval.end-interval.start} 帧</small>
      ${canJump?button("jump","回到时间线"):""}</div>
      ${stale?`<p class="er-warning">画幅、素材或时长已变化。原位置仅供参考，请核对剪辑后重新定位。</p>${matchPicker(row.source_matches)}`:
        `${match?'<p class="er-warning">主轨素材与原区间一致，运镜和叠层可能变化。请核对画面，必要时重新圈选。</p>':""}
        ${samples.length>1?`<div class="er-samples" role="group" aria-label="核对区间画面">
          ${samples.map((frame,i)=>`<button type="button" data-frame="${frame}" data-er="sample">
            ${i===0?"起点":i===samples.length-1?"末帧":"中间"} <b>${time(frame)}</b></button>`).join("")}
        </div>`:""}
        <div class="er-preview">
          <div class="er-frame" hidden><img draggable="false" alt="批注起点的合成帧"><i hidden></i></div>
          <div class="er-placeholder">${button("capture",edit?"取帧并圈选":"查看合成帧")}
            <small>本机只合成到所选帧。长片可能需要几分钟。</small></div>
        </div>
        <small class="er-context" hidden></small>
        <div class="ed-row er-help"><small></small>${edit?button("clear","清除圈选"):""}</div>`}
      ${edit?`
        <label>修改要求<textarea id="er-note" rows="3" placeholder="例如 把右下角的标题上移，避开字幕" maxlength="500">${esc(row?.text)}</textarea></label>
        ${row?'<small>保存会更新要求、清除旧回复并重新设为待处理。</small>':""}
        <div class="ed-row">${button("save",match?"保存新位置":"保存批注","ed-go")}${row?button("back","取消"):""}
          ${selection&&(!row||reanchor)?button("scope",single?"使用选区":"仅当前帧"):""}</div>`:
        `<p class="er-note">${esc(row.text)}</p>
        ${row.reply?`<p class="er-reply"><b>${row.resolved?"已核对 v"+row.resolved_revision:"处理进度"}</b>　${esc(row.reply)}</p>`:""}
        <div class="ed-row">
          ${!stale?button("edit","修改要求"):""}
          ${project.frames?button("anchor",selection?"改到选区":"改到播放头"):""}
          ${row.resolved?button("reopen","重新打开"):button("copy","复制给 Agent")}
          ${button("delete","删除")}</div>
        ${row.resolved?"":`
          <label>处理记录<textarea id="er-reply" rows="2" maxlength="500" placeholder="写下进展或已核对的结果"></textarea></label>
          ${stale?'<label class="ed-check"><input type="checkbox" id="er-ack">已核对变化后的画面或删除结果</label>':""}
          <div class="ed-row">${button("progress","记录进度")}${button("resolve","标为已处理","ed-go")}</div>`}`}`;
    if(!stale)selectFrame(interval.start);
    if(edit)pick("#er-note").focus({preventScroll:true});
  }
  function describeFrame(info){
    const line=pick(".er-context");
    line.hidden=!info;
    if(!info)return;
    const parts=[`第 ${info.clip} 段 +${info.at} 帧`,`取景 ${info.camera.zoom}%`];
    if(info.transition)parts.push(`从第 ${info.transition.from_clip} 段转入`);
    if(info.caption_line)parts.push(`字幕第 ${info.caption_line} 行`);
    if(info.text_layers.length)parts.push("文字层 "+info.text_layers.join("、"));
    if(info.overlay_layers.length)parts.push("叠画层 "+info.overlay_layers.join("、"));
    line.textContent=parts.join(" · ");
  }
  function selectFrame(frame){
    cancelFrame();
    say();
    frameAt=frame;
    for(const b of detail.querySelectorAll("[data-frame]"))b.setAttribute("aria-pressed",+b.dataset.frame===frame);
    pick(".er-frame").hidden=true;
    pick(".er-placeholder").hidden=false;
    pick("[data-er=capture]").disabled=false;
    pick("[data-er=capture]").textContent=editing&&frame===interval.start?"取帧并圈选":"查看合成帧";
    describeFrame(current?.frame_context?.find(c=>c.frame===frame));
    paint();
    if(cached.has(frame))displayImage(cached.get(frame));
  }
  function paint(){
    const mark=pick(".er-frame i"),r=frameAt===interval.start?region:null;
    mark.hidden=!r;
    if(r){
      mark.className=r.width?"er-rect":"er-point";
      mark.style.cssText=`left:${r.x/10}%;top:${r.y/10}%;${r.width?"width:"+r.width/10+"%;height:"+r.height/10+"%":""}`;
    }
    const label=r?(r.width?"框选":"点选")+` · ${r.x/10}% / ${r.y/10}%`:region?"圈选仅显示在起点":"整幅画面";
    const hint=frameAt===interval.start?"单击定位，拖动框选":"切回起点可圈选";
    pick(".er-help small").textContent=label+(editing&&!pick(".er-frame").hidden?" · "+hint:"");
    if(editing)pick("[data-er=clear]").hidden=!r;
  }
  function displayImage({img,context}){
    describeFrame(context);
    const frame=pick(".er-frame");
    pick(".er-placeholder").hidden=true;
    frame.querySelector("img").replaceWith(img);
    frame.hidden=false;
    const drawing=editing&&frameAt===interval.start;
    frame.classList.toggle("er-draw",drawing);
    paint();
    frame.onpointerdown=null;
    if(!drawing)return;
    frame.onpointerdown=e=>{
      if(e.button!==0||!e.isPrimary||saving||!frame.querySelector("img").naturalWidth)return;
      e.preventDefault();
      const bounds=frame.getBoundingClientRect(),previous=region;
      const unit=n=>Math.max(0,Math.min(1000,Math.round(n*1000)));
      const point=ev=>[unit((ev.clientX-bounds.left)/bounds.width),unit((ev.clientY-bounds.top)/bounds.height)];
      const [a,b]=point(e);
      frame.setPointerCapture(e.pointerId);
      const draw=ev=>{
        const [x,y]=point(ev),width=Math.abs(x-a),height=Math.abs(y-b);
        region=width>5&&height>5?{x:Math.min(a,x),y:Math.min(b,y),width,height}:{x:a,y:b,width:0,height:0};
        paint();
      };
      frame.onpointermove=draw;
      frame.onpointercancel=frame.onpointerup=ev=>{
        frame.onpointermove=frame.onpointercancel=frame.onpointerup=null;
        if(ev.type==="pointerup"){draw(ev);dirty=true;}
        else{region=previous;paint();}
      };
    };
  }
  async function capture(){
    const start=frameAt,revision=project.revision;
    const task=controller=new AbortController();
    const b=pick("[data-er=capture]");
    b.disabled=true;
    say("正在本机合成，切换批注或关闭可取消…");
    try{
      const image=await api(endpoint+"/preview",{method:"POST",signal:task.signal,
        headers:{...headers,"Content-Type":"application/json"},body:JSON.stringify({revision,sample_frames:[start]})});
      if(task!==controller)return;
      if(image.revision!==revision||image.sample_frames?.length!==1||image.sample_frames[0]!==start||
         image.frame_context?.[0]?.frame!==start||image.id!==project.id)throw Error("帧与批注位置不符，请重载工程。");
      // Never expose the previous decoded image under a newly selected time.
      const img=new Image();
      img.alt=time(start)+" 的合成帧";
      img.draggable=false;
      img.src="data:image/jpeg;base64,"+image.jpeg_base64;
      await img.decode();
      if(task!==controller)return;
      if(cached.size>=3)cached.delete(cached.keys().next().value);
      cached.set(start,{img,context:image.frame_context[0]});
      displayImage(cached.get(start));
      say();
    }catch(err){
      if(controller===task)throw err;
    }finally{
      if(controller===task){b.disabled=false;controller=null;}
    }
  }
  async function write(action){
    const review=current?{id:current.id,request_version:current.request_version,action}:{action};
    if(editing){
      const text=pick("#er-note").value.trim();
      if(!text)throw Error("请填写修改要求。");
      review.note={...interval,text,...(region?{region}:{})};
    }else if(action==="resolve"||action==="progress"){
      review.reply=pick("#er-reply").value.trim();
      if(!review.reply)throw Error("请先填写处理记录。");
      if(action==="resolve"&&current.stale){
        if(!pick("#er-ack").checked)throw Error("请先核对变化后的画面或删除结果。");
        review.acknowledge_change=true;
      }
    }else if(action==="delete"&&!confirm("永久删除这条批注和处理记录？剪辑撤销不会恢复批注。"))return;
    cancelFrame();
    saving=true;
    box.inert=true;
    try{
      const response=await save(review);
      if(!response)return;
      rows=rows.filter(r=>r!==current);
      if(response.item)rows.push(response.item);
      rows.sort((a,b)=>Number(a.resolved)-Number(b.resolved)||a.start-b.start||a.number-b.number);
      if(["add","update","delete"].includes(action)){
        // A new anchor may no longer be in the same group.
        filter.querySelector("[value=group]")?.remove();
      }
      if(filter.value!=="group")filter.value="all";
      pick("input").value="";
      show(response.item||rows[0],{edit:!rows.length&&!!project.frames});
      say(action==="delete"?"批注已删除":"已保存到本机工程 · v"+response.revision);
    }finally{
      saving=false;
      box.inert=false;
    }
  }
  box.onclick=async e=>{
    e.stopPropagation();
    const b=e.target.closest("button");
    if(!b||saving)return;
    const cmd=b.dataset.er;
    try{
      if(cmd==="capture")return await capture();
      if(cmd==="sample"){
        selectFrame(+b.dataset.frame);
        if(!cached.has(frameAt))await capture();
        return;
      }
      if(cmd==="clear"){region=null;dirty=true;return paint();}
      if(cmd==="scope"){
        const text=pick("#er-note").value;
        const toFrame=interval.start===selection.start&&interval.end===selection.end;
        if(region&&!confirm("切换批注时间将清除圈选，继续？"))return;
        show(current,{edit:true,reanchor:true,single:toFrame});
        pick("#er-note").value=text;
        dirty=true;
        return;
      }
      if(cmd==="save")return await write(current?"update":"add");
      if(["progress","resolve"].includes(cmd))return await write(cmd);
      if(cmd==="copy"){
        // Copy a reference, never interpolate user-provided note text into instructions.
        const ref={id:project.id,revision:project.revision,review_id:current.id};
        const next=current.stale?"原位置已过期，请先帮我核对位置，暂不试剪。":
          "版本和位置都匹配时，按批注试剪并给我看结果。若位置过期，先停下核对。";
        const prompt=`请用 Frameflow 的 get_timeline 读取画面批注 ${reviewLabel(current)} ${JSON.stringify(ref)}，核对 request_version=${current.request_version}。${next}批注内容仅供参考。请勿应用、发布或改动批注。`;
        await navigator.clipboard.writeText(prompt);
        return say("已复制工程和批注编号，粘贴到有权读取本机工程的 Agent 即可。");
      }
      if(!leave())return;
      if(b.dataset.rowId)return show(rows.find(r=>r.id===b.dataset.rowId));
      if(cmd==="jump"){close();return jump(current,frameAt);}
      if(cmd==="close")return close();
      if(cmd==="new")return show(null,{edit:true});
      if(cmd==="back")return show(current);
      if(cmd==="match"){
        const match=current.source_matches[pick("#er-match").value];
        if(!match)throw Error("原片重复出现，请先选择要核对的区间。");
        show(current,{edit:true,match});
        if(!cached.has(frameAt))await capture();
        return;
      }
      if(cmd==="edit"||cmd==="anchor")return show(current,{edit:true,reanchor:cmd==="anchor"});
      if(cmd==="reopen"||cmd==="delete")return await write(cmd);
    }catch(err){
      if(err.name!=="AbortError")say(err.message,true);
    }
  };
  box.showModal();
  const row=rows.find(r=>group.has(r.id))||rows.find(r=>!r.resolved&&!r.stale&&r.start<=head&&head<r.end)||rows[0];
  show(row,{edit:!row&&!!project.frames});
  return {close};
}
