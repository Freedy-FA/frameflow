"use strict";

// Keep search results and manual corrections in this dialog until the user
// explicitly asks for a dry run. No source audio is stored in the project.
window.FrameflowCleanup=function({dialog,rows,lines,query,headers,url,revision,ripple,language,time,seconds,esc,restore,review,done}){
  const box=document.createElement("dialog");
  box.id="ed-cleanup";
  box.setAttribute("aria-labelledby","ec-title");
  box.innerHTML=`<header class="ed-row"><h3 id="ec-title">批量剪词</h3><small>文字稿 · 仅在本机处理</small>
    <button type="button" class="ed-close" aria-label="关闭批量剪词">×</button></header>
    <form>
      <div class="ec-query">
        <input type="search" id="ec-terms" placeholder="指定词，如 那个、就是" aria-label="指定词，用顿号或逗号分隔" maxlength="800">
        <button type="submit" id="ec-search">查找</button>
      </div>
      <div class="ed-row ec-options">
        <label><input id="ec-fillers" type="checkbox">语气词</label><label><input id="ec-repeats" type="checkbox">连续重复词</label>
        <select id="ec-scope" aria-label="查找范围">${lines.length?`<option value="picked">勾选的 ${lines.length} 句</option>`:""}<option value="all">全部 ${rows.length} 句</option></select>
      </div>
    </form>
    <div class="ec-bar ed-row"><b id="ec-count"></b><button type="button" id="ec-all">全选已定位</button>
      <button type="button" id="ec-saved" hidden>用高亮时间</button>
      <button type="button" id="ec-align" class="ed-go">本机定位</button></div>
    <div id="ec-list" aria-label="匹配结果"></div>
    <footer>
      <small id="ec-note" role="status"></small>
      <div class="ed-row"><div class="ec-total"><strong></strong><small>${ripple?"联动未锁定的附加片段":"仅剪主轨"} · 未写入</small></div>
        <button type="button" id="ec-review" class="ed-go">生成试剪</button></div>
    </footer>`;
  dialog.append(box);
  const $=q=>box.querySelector(q),list=$("#ec-list"),term=$("#ec-terms"),align=$("#ec-align");
  const submit=$("#ec-review"),all=$("#ec-all"),form=$("form");
  let results=[],params=null,available=false,pending=null,closed=false,editor=null,submitting=false;
  const label={term:"指定词",repeat:"连续重复",filler:"语气词",manual:"手动选词"};
  const ready=h=>h.start!=null&&h.end!=null;
  const scope=()=>$("#ec-scope").value==="picked"?lines:[];
  const settings=()=>({terms:term.value.split(/[,，、\n]/u).map(v=>v.trim()).filter(Boolean),
    fillers:$("#ec-fillers").checked,repeats:$("#ec-repeats").checked,lines:scope()});
  const changed=()=>{
    const current=settings();
    return !params||Object.keys(current).some(k=>JSON.stringify(current[k])!==JSON.stringify(params[k]));
  };
  function status(text,err=false){
    $("#ec-note").textContent=text;
    $("#ec-note").classList.toggle("ed-error",err);
  }
  function describe(){
    if(!results.length)return status("没有匹配项。可输入指定词，或切换到全部台词。");
    const n=results.filter(h=>!ready(h)).length;
    if(!n)return status("已定位的切点可以微调。请先试听，再生成试剪。");
    if(results.some(h=>!ready(h)&&rows[h.line-1].words?.length))return status("可用已有字幕高亮时间作为切点。高亮可能来自手动标注，请先试听。");
    status(available?`${n} 处待定位。可批量定位，或点「选切点」手动试听。`:
      "未配置本机字词识别。整句可用字幕时间，其他匹配请点「选切点」。");
  }
  function controls(){
    const busy=!!pending||submitting,modified=changed();
    for(const f of form.elements)f.disabled=busy;
    const selected=results.filter(h=>h.checked).sort((a,b)=>a.line-b.line||a.from-b.from),timed=results.filter(ready);
    const clash=selected.find((h,i)=>i&&selected[i-1].line===h.line&&(selected[i-1].to>h.from||selected[i-1].end>h.start));
    const saved=selected.reduce((sum,h)=>sum+h.end-h.start,0);
    $("#ec-count").textContent=`${results.length} 处 · 已定位 ${timed.length}`;
    $(".ec-total strong").textContent=`已选 ${selected.length} 处 · 剪掉 ${seconds(saved)} 秒`;
    all.disabled=busy||modified||!timed.length;
    all.textContent=timed.length&&selected.length===timed.length?"清空选择":"全选已定位";
    align.disabled=submitting||(!pending&&(!available||modified||results.length===timed.length));
    align.textContent=pending?"停止":"本机定位";
    $("#ec-saved").hidden=!results.some(h=>rows[h.line-1].words?.length);
    $("#ec-saved").disabled=busy||modified||timed.length===results.length;
    submit.disabled=busy||modified||!selected.length||selected.length>120||!!clash;
    list.inert=busy||modified;
    if(modified&&!busy)status("条件已更改，点「查找」更新结果。");
    if(selected.length>120)status("一次最多处理 120 处，请减少勾选。",true);
    if(clash)status(`第 ${clash.line} 句有重叠或逆序的切点。请调整或取消其中一处。`,true);
  }
  function render(){
    const y=list.scrollTop;
    list.innerHTML=results.map((h,i)=>{
      const row=rows[h.line-1],chars=Array.from(row.text);
      const before=esc(chars.slice(0,h.from).join("")),after=esc(chars.slice(h.to).join(""));
      const selected=esc(chars.slice(h.from,h.to).join(""));
      const whole=h.from===0&&h.to===chars.length;
      const source=h.manual?"已调整":whole?"整句":h.saved?"来自高亮":"字词";
      const tooLong=row.end-row.start>1800;
      return `<article data-hit="${i}" class="${h.checked?"ec-picked":""}">
        <label><input type="checkbox" aria-label="选择第 ${h.line} 句的第 ${h.from+1} 个字起的匹配" ${h.checked?"checked":""} ${ready(h)?"":"disabled"}>
          <span><small>第 ${h.line} 句　${label[h.kind]}　${ready(h)?source+" · "+time(h.start)+" – "+time(h.end):"待定位"}</small>
          <span class="ec-context">${before}<mark>${selected}</mark>${after}</span>
          ${h.note&&!ready(h)?`<small class="ec-detail">${esc(h.note)}</small>`:""}</span></label>
        <button type="button" data-adjust="${i}" ${tooLong?"disabled":""}>${tooLong?"请先分句":ready(h)?"试听 / 调整":"选切点"}</button>
      </article>`;
    }).join("")||'<p class="ec-empty">没有匹配的字词</p>';
    list.scrollTop=y;
    controls();
  }
  async function request(body,signal){
    const response=await fetch(url+"/cleanup",{signal,method:"POST",headers:{...headers,"Content-Type":"application/json"},
      body:JSON.stringify({revision,language,ripple,...body})});
    const data=await response.json().catch(()=>null);
    signal.throwIfAborted();
    if(!response.ok||!data)throw Error(data?.error||"查找失败，请核对条件。");
    return data;
  }
  async function run(locate){
    if(pending){pending.abort();return;}
    const ctrl=new AbortController();
    pending=ctrl;controls();
    try{
      if(!locate){
        const next=settings();
        status("正在检查文字稿…");
        const data=await request(next,ctrl.signal);
        params=next;available=data.available;
        results=data.matches.map(h=>({...h,checked:ready(h)}));
        list.scrollTop=0;
      }else if(locate==="saved"){
        const data=await request({...params,use_highlights:true},ctrl.signal);
        const byPosition=new Map(data.matches.map(h=>[[h.line,h.from,h.to].join("-"),h]));
        for(const h of results){
          if(ready(h))continue;
          const hit=byPosition.get([h.line,h.from,h.to].join("-"));
          if(hit)Object.assign(h,hit,{saved:ready(hit),checked:ready(hit)});
        }
      }else{
        const todo=Array.from(new Set(results.filter(h=>!ready(h)).map(h=>h.line)));
        for(const [i,line] of todo.entries()){
          status(`本机定位中　${i+1} / ${todo.length} 句 · 停止后保留已定位的切点`);
          const data=await request({...params,lines:[line],align:true},ctrl.signal);
          for(const h of results){
            if(h.line!==line||ready(h))continue;
            const hit=data.matches.find(m=>m.from===h.from&&m.to===h.to);
            if(hit)Object.assign(h,hit,{checked:ready(hit)});
          }
          render();
        }
      }
      describe();
    }catch(e){
      if(!closed)status(ctrl.signal.aborted?"已停止，保留已定位和手动调整的切点。":e.message,!ctrl.signal.aborted);
    }finally{
      pending=null;if(!closed)render();
    }
  }
  function adjust(i){
    const h=results[i],row=rows[h.line-1];
    editor=FrameflowPhrase({dialog,row,line:h.line,url:url+"/phrase",revision,language,headers,time,seconds,ripple,
      previous:ready(h)?h:null,selection:h,buttonLabel:"保留切点",done:()=>{editor=null;},
      review:async({from,to,start,end})=>{
        const conflict=results.some(v=>v!==h&&v.checked&&v.line===h.line&&
          !(v.to<=from&&v.end<=start||v.from>=to&&v.start>=end));
        if(conflict)throw Error("和已勾选的另一处重叠，或先后顺序不一致。请调整选区。");
        Object.assign(h,{from,to,start,end,manual:true,checked:true,text:Array.from(row.text).slice(from,to).join("")});
        render();describe();
        list.querySelector('[data-adjust="'+i+'"]').focus({preventScroll:true});
      }});
  }
  const close=()=>{
    if(closed)return;
    closed=true;pending?.abort();editor?.close();box.close();box.remove();done();
  };
  box.oncancel=e=>{e.preventDefault();close();};
  box.onkeydown=box.onpointerdown=e=>e.stopPropagation();
  $(".ed-close").onclick=close;
  form.onsubmit=e=>{e.preventDefault();e.stopPropagation();run(false);};
  form.oninput=e=>{e.stopPropagation();describe();controls();};
  list.onchange=e=>{
    e.stopPropagation();
    const row=e.target.closest("article");
    results[+row.dataset.hit].checked=e.target.checked;
    row.classList.toggle("ec-picked",e.target.checked);describe();controls();
  };
  list.onclick=e=>{if(e.target.dataset.adjust!=null)adjust(+e.target.dataset.adjust);};
  align.onclick=()=>run(true);
  $("#ec-saved").onclick=()=>run("saved");
  all.onclick=()=>{
    const select=results.some(h=>ready(h)&&!h.checked);
    results.forEach(h=>h.checked=select&&ready(h));describe();render();
  };
  submit.onclick=async()=>{
    submitting=true;controls();
    const cuts=results.filter(h=>h.checked).map(({line,from,to,start,end})=>({line,from,to,start,end})).sort((a,b)=>a.start-b.start);
    try{
      await review({op:"cut_phrases",cuts,ripple},{params,results,available},()=>!closed);
      close();
    }catch(e){status(e.message,true);}
    finally{submitting=false;if(!closed)controls();}
  };
  term.value=restore?restore.params.terms.join("、"):query;
  $("#ec-fillers").checked=restore?restore.params.fillers:!query;
  $("#ec-repeats").checked=restore?restore.params.repeats:!query;
  box.showModal();
  if(restore){
    ({params,results,available}=structuredClone(restore));
    $("#ec-scope").value=params.lines.length?"picked":"all";
    describe();render();
  }else run(false);
  return {close,pause:()=>editor?.pause()};
};
