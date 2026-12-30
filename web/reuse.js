"use strict";

function createReuseTools({studio,seconds,esc,time,frame,btn,doc,url,project,stop,change,plan,review}){
  const endpoint="/api/studio/excerpts";
  const list=()=>studio(endpoint);
  const secondsText=v=>seconds(v)+" s";
  const same=(a,b)=>a.task&&a.task===b.task||a.material&&a.material===b.material;
  function markPanel(){
    return `<details class="ed-excerpt"><summary>标记这段 · 下次配画面</summary>
      <div class="ed-row"><input id="excerpt-note" placeholder="动作或理由，如 拉上窗帘" maxlength="120" aria-label="片段说明">
      <button type="button" data-excerpt="save" class="ed-go">标记这段</button>
      <button type="button" data-excerpt="new" hidden>取消修改</button></div>
      <small>请标出必须出现的动作。配画时可以再加前后画面，改动不会写回标记。</small>
      <div class="excerpt-list"></div><span role="status"></span></details>`;
  }
  function connect(box,media,selection,valid,seek){
    const scope=box.querySelector(".ed-excerpt"),note=scope.querySelector("input"),
      status=scope.querySelector("[role=status]"),reset=scope.querySelector("[data-excerpt=new]"),
      save=scope.querySelector("[data-excerpt=save]"),results=scope.querySelector(".excerpt-list");
    let selected=null,rows=[],pending=false;
    function edit(row){
      selected=row;reset.hidden=!row;note.value=row?.note||"";
      save.textContent=row?"更新选段":"标记这段";
      if(row)seek(row);
    }
    async function refresh(){
      rows=(await list()).filter(v=>same(v.media,media));
      results.innerHTML=rows.map((r,i)=>`<div class="ed-row" data-saved-range="${i}">
        <button type="button" data-excerpt="seek">${secondsText(r.start)} – ${secondsText(r.end)} · ${esc(r.note)}</button>
        <button type="button" data-excerpt="edit">修改</button>
        <button type="button" data-excerpt="delete">删除</button></div>`).join("");
    }
    scope.oninput=e=>e.stopPropagation();
    scope.ontoggle=()=>{if(scope.open)refresh().catch(e=>status.textContent=e.message);};
    scope.onclick=async e=>{
      e.stopPropagation();
      const a=e.target.closest("[data-excerpt]")?.dataset.excerpt;
      if(!a||pending)return;
      pending=true;status.textContent="";
      try{
        const row=rows[+e.target.closest("[data-saved-range]")?.dataset.savedRange];
        if(a==="new")return edit(null);
        if(a==="seek"){edit(null);seek(row);return;}
        if(a==="edit")return edit(row);
        if(a==="save"){
          if(!valid())throw Error("请先在视频中选好开始和结束位置。");
          if(!note.value.trim())throw Error("请描述这个动作，方便下次查找。");
          await studio(endpoint,{id:selected?.id,revision:selected?.revision,media,...selection(),note:note.value});
          status.textContent="已保存在本机，可在文字稿中按句查找。";
        }else{
          if(!confirm("移除该时间标记？已加入工程的画面会保留。"))return;
          await api(endpoint+"/"+row.id,{method:"DELETE",headers:{"X-Frameflow":"studio","Content-Type":"application/json"},
            body:JSON.stringify({revision:row.revision})});
          status.textContent="标记已移除。";
        }
        edit(null);
        await refresh();
      }catch(error){status.textContent=error.message;}
      finally{pending=false;}
    };
  }
  function lineState(here,index){
    const l=here.transcript[index-1],t=here.timeline;
    let start=0,clip=0;
    while(start+t.clips[clip].frames<=l.start)start+=t.clips[clip++].frames;
    const at=l.start-start,mark=t.clips[clip].markers?.find(m=>m.at===at);
    const todo=mark?.text.startsWith("待补拍 · "),guide=mark?.text==="待配画 · 参考上期位置";
    const existing=t.layers.map((v,i)=>({...v,index:i+1})).filter(v=>!v.hidden&&v.content.kind==="overlay"&&v.content.opacity!==0&&(v.content.cover||v.content.width>=80)&&v.start<l.end&&v.start+v.frames>l.start);
    const one=existing.length===1?existing[0]:null;
    const replace=one&&!one.locked&&one.start===l.start&&one.start+one.frames<=l.end?one:null;
    return {at,clip:clip+1,mark,todo,guide,replace,conflict:existing.length>0&&!replace};
  }
  function lineButton(i){
    const {todo,guide,replace}=lineState(project(),i+1);
    return btn("evidence",todo?"待补拍":guide?"待配画":replace?"换镜头":"找镜头",
      `data-line="${i+1}" title="从已标记的片段中找镜头"`,todo||guide?"ed-pending-shot":"");
  }
  // A library mark is the action to keep. Each use has its own source range.
  // All limits are in frames and the out point is exclusive.
  function shotCard({excerpt:r,matches},duration,conflict){
    const long=r.end-r.start>duration,short=r.end-r.start<duration;
    const card=document.createElement("article");
    const $=q=>card.querySelector(q);
    card.innerHTML=`<video src="${esc(url(r.media))}" controls preload="metadata" playsinline muted></video>
      <div><b>${esc(r.note)}</b><small>${esc(r.name)}</small>
        <small>原片标记 ${secondsText(r.start)} – ${secondsText(r.end)}</small>
        <small>${matches?"命中说明 · "+esc(matches.join("、")):"手动查找"}</small>
        <strong class="ep-used"></strong></div>
      <button class="mini-button" data-use>试配这句</button>
      ${!conflict&&(short||long)?`<details class="ep-trim" ${long?"open":""}>
        <summary>${long?"标记比本句长，请确认保留哪一段":"给关键动作加前后画面"}</summary>
        <div class="st-row">${long?`<button class="mini-button" data-align="start">取开头</button>
          <button class="mini-button" data-align="center">取中间</button>
          <button class="mini-button" data-align="end">取末尾</button>`:
          `<button class="mini-button" data-align="pad" disabled>尽量补满本句</button>
          <button class="mini-button" data-align="start">只用标记</button>`}
          <button class="mini-button" data-play-range>▶ 回看本次选段</button></div>
        <div class="ep-bounds"><label>原片入点（秒）<input type="number" step="any" data-in></label>
          <label>原片出点（秒）<input type="number" step="any" data-out></label></div>
        <small data-help></small>
        ${long?`<label class="st-check"><input type="checkbox" data-accept>已核对这段画面，允许截短标记</label>`:""}
      </details>`:""}`;
    const video=$("video"),use=$("[data-use]"),trim=$("details"),accept=$("[data-accept]");
    const first=$("[data-in]"),last=$("[data-out]"),info=$(".ep-used");
    const minStart=long?r.start:Math.max(0,r.end-duration);
    let maxEnd=r.end,start=r.start,end=Math.min(r.end,r.start+duration),valid=true;
    let previewFrame;
    function resetPlayback(){
      video.pause();
      if(video.readyState>=1&&valid)video.currentTime=start/30;
    }
    video.onloadedmetadata=()=>{if(valid)video.currentTime=start/30;};
    video.onplay=()=>{
      for(const other of card.parentElement?.querySelectorAll("video")||[])if(other!==video)other.pause();
      if(!valid)return;
      if(video.currentTime*30<start||video.currentTime*30>=end-1)video.currentTime=start/30;
      const poll=()=>{
        if(video.paused||!valid)return;
        if(video.currentTime*30>=end){video.pause();video.currentTime=(end-1)/30;}
        else previewFrame=requestAnimationFrame(poll);
      };
      previewFrame=requestAnimationFrame(poll);
    };
    video.onpause=()=>cancelAnimationFrame(previewFrame);
    function reflect(){
      const frames=end-start;
      valid=Number.isInteger(start)&&Number.isInteger(end)&&start>=minStart&&end<=maxEnd&&
        frames>=1&&frames<=duration&&(long||start<=r.start&&end>=r.end);
      use.disabled=conflict||!valid||!!accept&&!accept.checked;
      if(trim)$("[data-play-range]").disabled=!valid;
      info.classList.toggle("ep-invalid",!valid);
      if(!valid){
        info.textContent=`请在 ${seconds(minStart)}–${seconds(maxEnd)} 秒内选取不超过 ${secondsText(duration)} 的画面${short?"，并保留完整标记":""}。`;
        return;
      }
      info.textContent=`本次 ${secondsText(start)} – ${secondsText(end)} · ${frames} 帧`+
        (frames<duration?`，余下 ${secondsText(duration-frames)} 回到主画面`:"");
    }
    function setRange(a,b){
      start=a;end=b;
      if(trim){first.value=seconds(a);last.value=seconds(b);}
      if(accept)accept.checked=false;
      reflect();resetPlayback();
    }
    setRange(start,end);
    if(trim){
      const help=$("[data-help]");
      help.textContent=long?"选段需在标记内。若要完整展示，可先延长本句或在叠加轨道跨句配画。":"保留完整标记，在前后补入同一原片。";
      if(short)trim.ontoggle=async()=>{
        if(!trim.open||!$("[data-align=pad]").disabled)return;
        try{
          const asset=await studio("/api/studio/timeline-source",r.media);
          if(!asset.frames||asset.frames<r.end)throw Error("原片时长已变，请重新标记。");
          maxEnd=Math.min(asset.frames,r.start+duration);
          $("[data-align=pad]").disabled=false;
          help.textContent=`前面最多可加 ${secondsText(r.start-minStart)}，后面最多可加 ${secondsText(maxEnd-r.end)}。总长不超过 ${secondsText(duration)}。`;
          reflect();
        }catch(e){help.textContent=e.message;}
      };
      first.oninput=last.oninput=()=>{
        start=frame(first.valueAsNumber);end=frame(last.valueAsNumber);
        if(accept)accept.checked=false;
        reflect();video.pause();
        if(valid)resetPlayback();
      };
      if(accept)accept.onchange=reflect;
      trim.onclick=async e=>{
        const align=e.target.closest("[data-align]")?.dataset.align;
        if(align==="pad"){
          const a=Math.max(minStart,Math.min(maxEnd-duration,Math.floor((r.start+r.end-duration)/2)));
          setRange(a,Math.min(a+duration,maxEnd));
        }else if(align){
          const a=align==="end"?r.end-duration:align==="center"?Math.floor((r.start+r.end-duration)/2):r.start;
          setRange(a,Math.min(a+duration,r.end));
        }else if(e.target.closest("[data-play-range]")&&valid){
          resetPlayback();
          try{await video.play();}
          catch{help.textContent="此浏览器无法播放选段，请用即时对比核对。";}
        }
      };
    }
    return {card,range:()=>use.disabled?null:{r,start,end}};
  }
  async function evidence(index){
    stop();
    const here=project(),l=here.transcript[index-1];
    const [found,rows]=await Promise.all([studio(endpoint+"?q="+encodeURIComponent(l.text)),list()]);
    if(project()!==here)return;
    const box=document.createElement("dialog");
    box.className="studio st-modal";box.id="ep-evidence";
    box.setAttribute("aria-label","本机标记片段");
    const {at,clip,mark,todo,guide,replace,conflict}=lineState(here,index);
    const clearMark={op:"mark",at,clip,text:""};
    box.innerHTML=`<header class="editor-heading"><h2>第 ${index} 句 · 找镜头</h2><button class="icon-button" data-close>×</button></header>
      <blockquote>${esc(l.text)}</blockquote>
      <small>${time(l.start)} – ${time(l.end)} · ${secondsText(l.end-l.start)}　保留主轨声音和字幕</small>
      <p>${conflict?"已有锁定、重叠或跨句的画面。请先在叠加轨道核对，本次不会覆盖。":replace?"将替换这句的配画，其他轨道不变。":"按「选段」说明推荐，最多三段。调整只用于本句，原标记保留。"}</p>
      <div class="ep-pair">
        <label>查找本机标记<input type="search" aria-label="查找本机标记" placeholder="手动搜索说明或素材名"></label>
        <label>配画范围<select id="excerpt-fit"><option value="fit">完整显示 · 适合录屏</option><option value="cover">裁切铺满画布</option></select></label>
      </div>
      <div class="ep-options"></div>
      <div class="st-row"><button class="mini-button" data-todo ${mark&&!todo&&!guide?"disabled":""}>${todo?"清除待补拍":mark&&!guide?"句首已有标记":"标为待补拍"}</button>
      ${guide?'<button class="mini-button" data-skip>这句无需配画</button>':""}
      ${replace?'<button class="mini-button" data-clear>改回主画面</button>':""}
      <button class="mini-button" data-close>保留当前画面</button></div><div role="status"></div>`;
    document.body.append(box);box.showModal();
    const scope=box.querySelector(".ep-options"),input=box.querySelector("input");
    const status=box.querySelector("[role=status]");
    const fit=box.querySelector("#excerpt-fit");
    if(replace?.content.cover)fit.value="cover";
    let pending=false;
    const ranges=new WeakMap();
    function draw(){
      scope.querySelectorAll("video").forEach(v=>v.pause());
      const q=input.value.trim().toLowerCase();
      const results=q?rows.filter(v=>(v.name+" "+v.note).toLowerCase().includes(q)).map(excerpt=>({excerpt})):found;
      scope.replaceChildren();
      if(!results.length)scope.innerHTML="<p>没有匹配的标记。可手动查找，或从素材库点「选段」标记这段。暂时缺素材时可保留主画面。</p>";
      let shown=0;
      const more=document.createElement("button");
      more.className="mini-button";
      function page(){
        more.remove();
        for(const row of results.slice(shown,shown+9)){
          const {card,range}=shotCard(row,l.end-l.start,conflict);
          card.dataset.found=shown++;ranges.set(card,range);scope.append(card);
        }
        if(shown<results.length){
          more.textContent=`查看更多 · 还有 ${results.length-shown} 段`;scope.append(more);
        }
      }
      more.onclick=page;page();
    }
    input.oninput=draw;draw();
    box.onclose=()=>{scope.querySelectorAll("video").forEach(v=>v.pause());box.remove();};
    box.oncancel=e=>{if(pending)e.preventDefault();};
    box.onclick=async e=>{
      if(pending)return;
      if(e.target.closest("[data-close]"))return box.close();
      const button=e.target.closest("[data-use],[data-todo],[data-clear],[data-skip]");if(!button)return;
      pending=true;
      try{
        if(here!==project())throw Error("工程已变化，请重新选句。");
        if(button.hasAttribute("data-todo")||button.hasAttribute("data-skip")){
          const text=todo||button.hasAttribute("data-skip")?"":Array.from("待补拍 · "+l.text).slice(0,60).join("");
          await change([{...clearMark,text}],{tab:"transcript",at:l.start});
        }else if(button.hasAttribute("data-clear")){
          await plan([{op:"erase",index:replace.index}],`第 ${index} 句 · 移除配画，恢复主画面`,l.start,true);
        }else{
          const range=ranges.get(button.closest("article"))();
          if(!range)return;
          const {r,start,end}=range,frames=end-start;
          const cover=fit.value==="cover";
          const item={start:l.start,frames,content:{kind:"overlay",media:r.media,in_frame:start,
            x:50,y:50,width:cover?100:90,cover,opacity:100}};
          const ops=[{op:"layer",index:replace?.index,item}];
          if(todo||guide)ops.push(clearMark);
          await plan(ops,`第 ${index} 句 · ${r.note} · 原片 ${secondsText(start)} – ${secondsText(end)}`,l.start,true);
        }
        box.close();
      }catch(err){status.textContent=err.message;}
      finally{pending=false;}
    };
  }

  function glossary(){
    const terms=doc().terms||[];
    const value=terms.map(t=>t.from+" → "+t.to).join("\n");
    return `<details class="ed-block" id="ed-terms"><summary>栏目专名表 · ${terms.length} 条</summary>
      <form id="ed-glossary"><label>每行一组，左边是误写，右边是正确写法
        <textarea name="terms" placeholder="栖木青单 → 栖木清单" rows="4">${esc(value)}</textarea></label>
        <div class="ed-row ed-line-tools"><button type="submit">保存词表</button>${btn("proof","逐句核对",terms.length?"":"disabled","ed-go")}</div></form>
      <small>随工程和命名版本保存。按原文匹配，长词优先，核对后再改字幕。</small></details>`;
  }
  async function saveTerms(value){
    const terms=value.split(/\r?\n/).map(s=>s.trim()).filter(Boolean).map(s=>{
      const parts=s.split(/→|=>/);
      if(parts.length!==2)throw Error("每行请用 → 或 => 隔开两种写法。");
      return {from:parts[0].trim(),to:parts[1].trim()};
    });
    return change([{op:"glossary",terms}],{tab:"transcript"});
  }
  function proof(){
    const terms=[...doc().terms].sort((a,b)=>b.from.length-a.from.length);
    const rows=project().transcript;
    const ops=[];
    rows.forEach((row,i)=>{
      let text="";
      for(let pos=0;pos<row.text.length;){
        const rule=terms.find(v=>row.text.startsWith(v.from,pos));
        if(rule){text+=rule.to;pos+=rule.from.length;}
        else text+=row.text[pos++];
      }
      if(text!==row.text)ops.push({op:"edit_line",line:i+1,text});
    });
    if(!ops.length)throw Error("本期字幕没有命中需要校对的专名。");
    const summary=ops.length>120?`命中 ${ops.length} 句，本次先核对 120 句，应用后可继续校对`:"按栏目专名表校对 · 仅修改勾选的字幕";
    return plan(ops.slice(0,120),summary,rows[ops[0].line-1].start);
  }
  function delivery(p){
    const t=p.timeline;
    const covers=t.clips.filter(v=>v.bookend).length;
    const warnings=[];
    const missing=t.clips.filter(v=>v.media.material==="7742c540-4564-4cc8-9ca1-411acda33f7d");
    const tasks=[];
    let offset=0;
    for(const clip of t.clips){
      for(const m of clip.markers||[]){
        if(!m.text.startsWith("待补拍 · ")&&m.text!=="待配画 · 参考上期位置")continue;
        const at=offset+m.at,index=p.transcript.findIndex(l=>l.start===at);
        tasks.push(index<0?`<p>${time(at)} · ${esc(m.text)}</p>`:
          btn("evidence",`第 ${index+1} 句 · ${m.text.slice(0,3)} · ${esc(p.transcript[index].text)}`,`data-line="${index+1}"`,"ed-pending-shot"));
      }
      offset+=clip.frames;
    }
    if(missing.length)warnings.push("主轨含纯色底，请检查是否已补齐画面。");
    if(covers)warnings.push(`含 ${covers} 段沿用的片头尾，请核对画面和原声。`);
    if(!p.transcript.length)warnings.push("主轨没有字幕。");
    else if(t.caption_style.hidden)warnings.push("主轨字幕已隐藏。");
    if(p.transcript.some(l=>(t.terms||[]).some(r=>l.text.includes(r.from))))warnings.push("字幕命中专名表，请在文字稿里核对。");
    const main=t.clips.some(c=>c.volume&&(c.mix||p.assets.some(a=>same(a.media,c.media)&&a.has_audio)));
    if(!main)warnings.push(t.layers.some(l=>!l.hidden&&l.start<p.frames&&l.content.kind==="sound"&&l.content.volume)?"主轨无声，仅使用附加声音。":"没有启用的声音，请确认要导出静音片。");
    t.layers.forEach((l,i)=>{if(!l.hidden&&l.start+l.frames>p.frames)warnings.push("附加片段 "+(i+1)+" 超出片尾，超出部分不导出。");});
    return `<div class="ed-block ed-preflight"><b>核对 v${p.revision} · ${p.transcript.length} 句 · ${t.layers.length} 个附加片段</b>
      ${tasks.join("")}${warnings.map(v=>`<p>${esc(v)}</p>`).join("")}
      <small>导出会创建新任务。请为这一版单独选封面。</small></div>
      <details class="ed-block"><summary>本期简介与话题 · ${t.tags.length} 个</summary>
      <form id="ed-copy"><label>简介<textarea name="description" rows="3" maxlength="3000">${esc(t.description)}</textarea></label>
      <label>话题，用逗号或 # 分隔<input name="tags" value="${esc(t.tags.join(", "))}"></label>
      <button type="submit">保存文案</button></form></details>`;
  }
  function layerChanges(before,after){
    if(!before.length)return "";
    const active=before.filter(l=>!l.locked);
    const locked=before.length-active.length;
    const changes=active.filter(l=>!after.some(n=>JSON.stringify(n)===JSON.stringify(l)));
    const over=after.filter(l=>!l.hidden&&l.start+l.frames>review()).length;
    return `<details class="ed-block"><summary>附加片段 · ${changes.length} 处变化，${locked} 个锁定</summary>
      ${changes.map(l=>`<small>${esc(l.content.text||({overlay:"画中画",sound:"声音"})[l.content.kind])} · 原 ${time(l.start)} – ${time(l.start+l.frames)}</small>`).join("")}
      ${over?`<p>有 ${over} 个片段超过新片尾。</p>`:""}
      <small>锁定项保留原位，点「即时对比」查看新位置。</small></details>`;
  }
  return {markPanel,connect,lineButton,evidence,glossary,saveTerms,proof,delivery,layerChanges};
}
