/* A director draft stays separate from the active Studio draft and timeline.
   Approval stays in the current dialog. Reopening never resumes a paid action. */
"use strict";
(()=>{
  const dlg=document.querySelector("#director"),$=q=>dlg.querySelector(q), all=q=>Array.from(dlg.querySelectorAll(q)), esc=escapeHtml;
  const storeKey="frameflow.director.v1", headers={"X-Frameflow":"studio"};
  const request=(action,data={})=>api("/api/studio/director",{method:"POST",headers:{...headers,"Content-Type":"application/json"},body:JSON.stringify({action,...data})});
  const demo="一架纸飞机能飞多远？\n他拿起一张白纸。\n他沿着折痕推平机翼。\n第一次抛出，飞机跌落在地。\n他又跑了几步，迎着风放飞纸飞机。\n这一次，纸飞机飞过了山坡。";
  const fresh=()=>({input:"script",style:"B2",source:demo,aspect:"vertical",language:"auto",character:"",seconds:0,planner:"local"});
  let draft=fresh(), board=null, result=null, selected=0, catalog, library=[], busy=false, cancel=false, approved=false;
  let clock=0,clockStart=0,playing=false,timer=0,sampleURL=null,view="start",history=[];
  const shot=()=>board.shots[selected];
  const duration=x=>(x.take?.frames||x.frames)/30;
  const num=i=>String(i+1).padStart(2,"0");
  const seconds=n=>Number(n.toFixed(2))+" 秒";
  const style=id=>catalog.styles.find(v=>v[0]===id);
  const letter=v=>v.style[0];
  const label=(k,v)=>catalog.vocabulary[k][v];
  const btn=(action,name,cls="")=>`<button type="button" class="${cls}" data-di="${action}">${name}</button>`;
  const input=(text,key,val,attrs="")=>`<label>${text}<input data-v="${key}" value="${esc(val)}" ${attrs}></label>`;
  const options=(data,x)=>Object.entries(data).map(([k,n])=>`<option value="${esc(k)}" ${k===x?"selected":""}>${esc(n)}</option>`).join("");
  const select=(text,key,data,value)=>`<label>${text}<select data-v="${key}">${options(data,value)}</select></label>`;
  const check=(key,title,v)=>`<label class="di-check"><input data-v="${key}" type="checkbox" ${v?"checked":""}>${title}</label>`;
  const aspect={"vertical":"9:16 竖屏","landscape":"16:9 横屏"};
  const upload=(title,kind,accept)=>`<label class="di-upload">${title}<input type="file" hidden data-file="${kind}" accept="${accept}"></label>`;
  function say(msg="",error=false){
    const el=$("#di-status");if(!el)return;
    el.textContent=msg;el.dataset.error=String(error);
  }
  function save(){
    try{localStorage.setItem(storeKey,JSON.stringify({draft,board,selected,result,history}))}
    catch{say("浏览器空间不足，请导出导演稿后保存。",true)}
  }
  function archive(){
    if(!board)return;
    history=[{draft:structuredClone(draft),board:structuredClone(board),result},...history].slice(0,5)
  }
  function clearSample(){
    if(sampleURL){URL.revokeObjectURL(sampleURL);sampleURL=null}
    $("#di-movie")?.pause();
    approved=false;
  }
  function dirty(single=true){
    if(single)delete shot().take;else for(const item of board.shots)delete item.take;
    clearSample();result=null;save()
  }
  function download(content,type,name){
    const a=document.createElement("a");
    a.href=URL.createObjectURL(content instanceof Blob?content:new Blob([content],{type}));
    a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(a.href),30000)
  }
  function header(){
    dlg.innerHTML=`<header class="di-top"><div><span class="di-badge">✧</span><strong id="di-title">火柴人导演</strong></div>
      <nav>${btn("start","01　写脚本")}${btn("board","02　审分镜")}${btn("film","03　看成片")}</nav>
      <div>${btn("history","最近草稿")}${btn("close","×","di-close")}</div></header>
      <div id="di-body"></div><footer class="di-foot"><span id="di-status" role="status" aria-live="polite"></span>${btn("cancel","本镜完成后停止")}</footer>`;
    $("#director [data-di=close]").setAttribute("aria-label","关闭火柴人导演");
    $('[data-di=cancel]').hidden=true;
  }
  function navigate(page){
    view=page;stop();$("#di-movie")?.pause();
    for(const b of all(".di-top nav button")){
      b.setAttribute("aria-current",String(b.dataset.di===page));
      b.disabled=b.dataset.di==="board"&&!board||b.dataset.di==="film"&&!result
    }
    $("#di-body").scrollTop=0;say();
    if(page==="start")start();
    else if(page==="board")edit();
    else if(page==="film")film();
    else if(page==="history")recent();
  }
  async function run(msg,fn,stoppable=false){
    if(busy)return;
    busy=true;cancel=false;stop();say(msg);
    $(".di-top").inert=$("#di-body").inert=true;
    $('[data-di=cancel]').hidden=!stoppable;
    try{await fn();if($("#di-status").textContent===msg)say()}
    catch(e){say(e.message,true)}
    finally{busy=false;$(".di-top").inert=$("#di-body").inert=false;$('[data-di=cancel]').hidden=true;save()}
  }
  function recent(){
    const list=board?[{board,result},...history]:history;
    $("#di-body").innerHTML=`<section class="di-recent"><h2>最近的导演稿</h2><p>仅保存在当前浏览器。导入导演稿后，素材和录音仍需在同一资料库中。</p>
    ${list.map(({board:b,result:r},i)=>`<button data-back="${i}"><b>${!i&&board?"当前 · ":""}${esc(b.title)}</b> <span>${esc(b.style)}　${b.shots.length} 镜　${r?"已有工程":"分镜草稿"}　↗</span></button>`).join("")}
    ${upload("导入导演稿 JSON","board",".json")}</section>`
  }
  function setup(b,i){
    return {style:b.style,actor:b.actor,language:b.language,character:b.character,index:i,shot:b.shots[i],frames:b.shots[i].frames}
  }
  function hero(c,id,i){
    c.width=384;c.height=216;
    const props=["idea","paper","gear","rain","chart","phone","coin","fire","plant","clock","key","flag","letter","bag","coin"];
    const shot={scene:"studio",action:["think","fly","point","hide","point","cheer","jump","lift","draw","read","talk","walk","wave","run","pay"][i],prop:props[i],camera:"still",beat:45,frames:100};
    FrameflowInk.draw(c,{style:id,actor:id==="B8"?"leaf":id==="B5"?"glasses":"scarf",shot,frames:100,index:i},i===8?89:52)
  }
  function start(){
    const b=letter(draft)==="B";
    const styles=catalog.styles.filter(v=>v[0][0]===letter(draft));
    $("#di-body").innerHTML=`<section class="di-start">
    <div class="di-paper di-brief">
      <div class="di-row"><h2>想讲什么？</h2>${btn("demo","试一段故事")}</div>
      <div class="di-tabs">${Object.entries({topic:"主题",script:"完整脚本",article:"文章"}).map(([k,n])=>`<button data-input="${k}" aria-pressed="${draft.input===k}">${n}</button>`).join("")}</div>
      <textarea id="di-source" data-v="source" maxlength="16000" rows="8" aria-label="创作内容" placeholder="${draft.input==="topic"?"例如，一杯咖啡的成本":"每行一个动作或一句台词，句号也可分镜。"}">${esc(draft.source)}</textarea>
      <div class="di-grid">${select("编导方式","planner",{local:"本机编排",model:"文本模型"},draft.planner)}
        ${select("画幅","aspect",aspect,draft.aspect)}${select("台词语言","language",{auto:"跟随文稿",zh:"中文",en:"English"},draft.language)}
        ${input("目标秒数 · 0 为自动","seconds",draft.seconds,'type="number" min="0" max="1800"')}</div>
      ${input("角色设定 · 用于模型编导与提示词","character",draft.character,'maxlength="200" placeholder="例如，戴圆眼镜、背蓝包的邮递员"')}
      <p>${draft.planner==="model"?"将向已配置的文本模型发送文稿和角色设定，可能计费。":draft.input==="topic"?"本机按主题套用短故事结构，复杂题材建议用文本模型或完整脚本。":draft.input==="article"?"本机抽取最多八句原文。用文本模型可以重组故事。":"本机逐句拆镜，按关键词安排动作、场景与声音，保留原文。"}</p>
      <div class="di-row">${upload("导入导演稿","board",".json")}${btn("plan","生成分镜　→","di-primary")}</div>
    </div><div class="di-gallery">
      <div class="di-row"><div><span class="di-kicker">STYLE LIBRARY</span><h2>选择画风</h2></div>
        <div class="di-tabs"><button data-mode="B" aria-pressed="${b}">B　代码动画</button><button data-mode="A" aria-pressed="${!b}">A　模型分镜</button></div>
      </div>
      <p>${b?"本机绘制新动作，可逐镜替换视频。导出需要 FFmpeg、FFprobe 和 Edge 或 Chrome。":"独立导出镜头提示词，或用已配置的视频模型逐镜生成，也可选用素材库里的视频。下方为画风说明。"} </p>
      <div class="di-styles">${styles.map(([id,name,hint],i)=>`<button data-style="${id}" aria-pressed="${draft.style===id}" title="${esc(hint)}">
        ${b?'<canvas aria-hidden="true"></canvas>':""}<span><em>${id}</em>${esc(name)}</span>${b?"":`<small>${esc(hint)}</small>`}</button>`).join("")}</div>
      <p id="di-style-note">${esc(style(draft.style)[2])}</p>
    </div></section>`;
    all("[data-style] canvas").forEach((el,i)=>hero(el,styles[i][0],i))
  }
  function rail(){
    return board.shots.map((x,i)=>`<button class="di-shot" data-shot="${i}" aria-current="${selected===i}">
      <span>${num(i)}</span><div>${esc(x.line||x.visual)}</div><small>${esc(label("action",x.action))} · ${seconds(duration(x))}${x.take?"　✓":""}</small></button>`).join("")
  }
  function boardHead(){
    return `<div class="di-row di-config">${input("片名","title",board.title,'maxlength="120"')}${select("画风","style",Object.fromEntries(catalog.styles.filter(x=>x[0][0]===letter(board)).map(([code,name])=>[code,code+" · "+name])),board.style)}
      ${select("画幅","aspect",aspect,board.aspect)}${select("造型","actor",catalog.vocabulary.actor,board.actor)}
      ${select("旁白","voice",{off:"无旁白",local:"本机语音",model:"配音模型"},board.voice)}
      ${check("effects","音效",board.effects)}${check("captions","字幕",board.captions)}
    </div>`
  }
  function edit(){
    const x=shot(),isA=letter(board)==="A";
    const fields=Object.entries({scene:"场景",action:"动作",prop:"道具",camera:"镜头",effect:"音效"});
    const media=Object.fromEntries(library.filter(m=>m.duration_seconds).map(m=>[m.id,m.name]));
    const info=board.shots.reduce((v,s)=>v+duration(s),0);
    $("#di-body").innerHTML=`<div class="di-edit">
      ${boardHead()}
      <div class="di-columns">
        <section class="di-paper di-list"><div class="di-row"><h3>${board.shots.length} 镜</h3><small>${seconds(info)}</small></div>
          <div class="di-rail">${rail()}</div>
          <div class="di-row">${btn("add","＋ 一镜")}${btn("up","↑")}${btn("down","↓")}${btn("remove","删除")}</div>
        </section>
        <section class="di-monitor"><div class="di-row"><strong>镜头 ${num(selected)}</strong><small>${isA?"模型分镜":x.material_id?"本机视频":"动作预演 · 无声"}</small></div>
          <div class="di-screen" data-shape="${board.aspect}">
          ${x.material_id?`<video id="di-source-video" src="/api/materials/${esc(x.material_id)}/preview" controls muted playsinline></video>`:
            isA?`<div class="di-empty"><strong>${esc(style(board.style)[1])}</strong><p>${esc(x.visual)}</p>请生成或选择一段原片</div>`:'<canvas id="di-stage"></canvas>'}
          <video id="di-movie" hidden controls playsinline></video></div>
          <div class="di-player">${btn("play","▶")}<input aria-label="镜头帧" data-v="frame" type="range" value="${clock}" min="0" max="${x.frames-1}"><output id="di-frame"></output></div>
          <div class="di-row">${btn("preview","试听本镜")}${btn("sample","看片头样片")}${btn("take","本镜入库")}</div>
        </section>
        <section class="di-paper di-details">
          <label>台词与字幕<textarea data-v="line" maxlength="120" rows="2">${esc(x.line)}</textarea></label>
          <div class="di-grid">
            ${input("时长 · 帧","frames",x.frames,'type="number" min="30" max="'+(isA?360:board.style==="B4"?90:900)+'"')}
            ${input("动作位置 · %","beat",x.beat,'type="number" min="15" max="85"')}
            ${fields.map(([k,n])=>select(n,k,catalog.vocabulary[k],x[k])).join("")}
            ${input("画面关键词","label",x.label||'','maxlength="20"')}
          </div>
          ${!isA&&!x.material_id?`<div class="di-row">${btn("ink",x.drawing?.length?"编辑自绘道具":"＋ 自绘道具")}${x.drawing?.length?btn("share-prop","套用到同类道具"):""}</div>`:""}
          <label>画面说明<textarea data-v="visual" rows="2" maxlength="350">${esc(x.visual)}</textarea></label>
          <small>${isA?"模型使用角色设定、画面说明和相邻动作。":"代码绘制由上面的造型、动作、场景和道具驱动。画面说明供编导参考。"}</small>
          ${select("视频原件","material_id",{"":isA?"选择本机视频":"使用代码绘制",...media},x.material_id||"")}
          ${x.material_id?input("原片入点 · 帧","start",x.start,'type="number" min="0"'):""}
          <div class="di-row">${upload("导入视频","material","video/*")}${isA?btn("generate","模型生成本镜","di-accent"):""}
          ${x.narration?btn("unvoice","移除本镜录音"):upload("本镜录音","narration","audio/*")}</div>
        </section>
      </div>
      <div class="di-row di-bottom"><div class="di-row">
        ${btn("json","保存导演稿")}${btn("prompts","导出提示词")}${board.music?btn("unmusic","移除配乐"):upload("导入配乐","music","audio/*")}
      </div><div class="di-row">${check("approved","已审看分镜和样片，确认素材与声音使用权",approved)}
        ${btn("render","制作全片　→","di-primary")}</div></div></div>`;
    const el=$('[data-shot="'+selected+'"]');
    if(el){const list=$(".di-rail");list.scrollTop=el.offsetTop-list.offsetTop-54;list.scrollLeft=el.offsetLeft-list.offsetLeft-12}
    clock=minClock(clock);paint()
  }
  function minClock(n){return Math.max(0,Math.min(shot().frames-1,n))}
  function ink(){
    stop();const x=shot(),strokes=structuredClone(x.drawing||[]);
    const sheet=document.createElement("dialog");
    sheet.className="di-ink";sheet.setAttribute("aria-label","自绘道具");
    sheet.innerHTML=`<h3>画一个新道具</h3><p>角色会拿起或抛出这张画。白板镜头会按落笔顺序绘制。</p>
      <canvas width="500" height="500" aria-label="道具画板"></canvas>
      <div class="di-row"><label>笔色<input type="color" value="#162e43"></label><label>线宽<input type="range" min="1" max="12" value="4"></label>
      <label class="di-check"><input type="checkbox">填色</label></div>
      <div class="di-row"><button data-ink="undo">撤一笔</button><button data-ink="reset">清空</button><button data-ink="cancel">取消</button><button class="di-primary" data-ink="ok">应用到本镜</button></div>`;
    dlg.append(sheet);
    const canvas=sheet.querySelector("canvas"),c=canvas.getContext("2d");
    const pos=e=>{
      const r=canvas.getBoundingClientRect(),pct=v=>Math.round(Math.max(0,Math.min(100,v*100)));
      return [pct((e.clientX-r.left)/r.width),pct((e.clientY-r.top)/r.height)]
    };
    let active=null;
    function refresh(){
      c.clearRect(0,0,500,500);c.lineCap=c.lineJoin="round";
      for(const s of strokes){
        c.beginPath();s.points.forEach(([x,y],i)=>i?c.lineTo(5*x,5*y):c.moveTo(5*x,5*y));
        if(s.fill){c.fillStyle=s.fill;c.closePath();c.fill()}
        c.lineWidth=s.width*5;c.strokeStyle=s.color;c.stroke()
      }
      sheet.querySelector("[data-ink=ok]").disabled=!strokes.length
    }
    canvas.onpointerdown=e=>{
      if(strokes.length>=48||active!==null)return;
      canvas.setPointerCapture(e.pointerId);active=e.pointerId;
      const color=sheet.querySelector("[type=color]").value;
      strokes.push({color,width:Number(sheet.querySelector("[type=range]").value),fill:sheet.querySelector("[type=checkbox]").checked?color:null,points:[pos(e)]});
      refresh()
    };
    canvas.onpointermove=e=>{
      if(e.pointerId!==active)return;
      const p=pos(e),points=strokes.at(-1).points,last=points.at(-1);
      if(points.length<256&&Math.hypot(last[0]-p[0],last[1]-p[1])>=1.4){points.push(p);refresh()}
    };
    canvas.onpointerup=canvas.onpointercancel=canvas.onlostpointercapture=e=>{
      if(active!==e.pointerId)return;active=null;
      const p=strokes.at(-1).points;
      if(p.length===1)p.push([...p[0]]);refresh()
    };
    sheet.onclick=e=>{
      e.stopPropagation();const act=e.target.dataset.ink;
      if(!act||active!==null)return;
      if(act==="undo")strokes.pop();
      if(act==="reset")strokes.splice(0);
      if(act==="ok"){
        x.drawing=strokes;x.prop="custom";dirty();edit();sheet.close();return
      }
      if(act==="cancel")sheet.close();else refresh()
    };
    sheet.oncancel=e=>e.stopPropagation();
    sheet.onclose=()=>{sheet.remove();if(x.prop!=="custom")$('[data-v=prop]').value=x.prop};
    sheet.showModal();refresh()
  }
  function paint(){
    const c=$("#di-stage"),x=shot();
    if(c){
      const wide=board.aspect==="landscape";
      if(c.width!==(wide?960:540)){c.width=wide?960:540;c.height=wide?540:960}
      FrameflowInk.draw(c,setup(board,selected),clock);
    }
    if($("#di-frame")){$("#di-frame").value=clock+" / "+x.frames;$('[data-v=frame]').value=clock}
  }
  function stop(){
    playing=false;cancelAnimationFrame(timer);
    if($('[data-di=play]'))$('[data-di=play]').textContent="▶"
  }
  function plain(){
    if($("#di-movie")){$("#di-movie").pause();$("#di-movie").hidden=true}
    for(const el of all(".di-screen>*:not(#di-movie)"))el.hidden=false
  }
  function play(){
    if(playing){stop();return}
    plain();
    if(!$("#di-stage")){$("#di-source-video")?.play().catch(()=>{});return}
    playing=true;clockStart=performance.now()-clock*1000/30;
    $('[data-di=play]').textContent="Ⅱ";
    function step(now){
      if(!playing||!dlg.open||!$("#di-stage"))return stop();
      clock=Math.max(0,Math.floor((now-clockStart)*.03))%shot().frames;
      paint();timer=requestAnimationFrame(step)
    }
    timer=requestAnimationFrame(step)
  }
  function rights(){return approved||confirm("请确认你有权使用本次选择的素材、文案和声音。")}
  function consent(msg){
    if(!confirm(msg+" 可能产生费用，是否继续？"))throw Error("已取消，没有发起模型请求。");
    return true
  }
  function narrator(indices){
    return board.voice==="model"&&indices.some(i=>board.shots[i].line.trim()&&!board.shots[i].narration)&&
      consent("将所选镜头的台词发送到已配置的配音模型。")
  }
  async function movie(mode){
    const indices=mode==="preview"?[selected]:board.shots.map((_,i)=>i);
    if(indices.some(i=>board.shots[i].narration||board.shots[i].material_id)||board.music){if(!rights())return}
    const r=await request(mode,{board,...(mode==="preview"?{shot:selected+1}:{}),model_consent:narrator(indices),rights_confirmed:true});
    clearSample();$('[data-v=approved]').checked=false;
    const bytes=Uint8Array.from(atob(r.mp4),c=>c.charCodeAt(0));
    sampleURL=URL.createObjectURL(new Blob([bytes],{type:"video/mp4"}));
    for(const el of all(".di-screen>*"))el.hidden=true;
    const v=$("#di-movie");v.hidden=false;v.src=sampleURL;
    await v.play().catch(()=>{});
    say((mode==="preview"?"本镜":"片头")+"样片已生成 · "+seconds(r.frames/30)+"。可核对动作、配音和字幕。")
  }
  function validateReady(){
    if(!approved)throw Error("请先审看分镜与样片，再勾选使用权确认。")
  }
  async function take(i,model_consent){
    const r=await request("take",{board,shot:i+1,model_consent,approved:true,rights_confirmed:true});
    board.shots[i].take=r.take;save()
  }
  async function produce(){
    validateReady();
    if(letter(board)==="A"&&board.shots.some(x=>!x.material_id))throw Error("请先逐镜生成或选用视频，已选镜头会保留。");
    const model_consent=narrator(board.shots.map((_,i)=>i));
    for(let i=0;i<board.shots.length;i++){
      say("正在制作镜头 "+num(i)+" / "+board.shots.length+"，完成后会保存到素材库。");
      await take(i,model_consent);
      $(".di-rail").innerHTML=rail();
      if(cancel){say("已停止。完成的镜头保留在素材库，再次制作会复用。");return}
    }
    say("正在创建可编辑工程…");
    result=await request("render",{board,approved:true,rights_confirmed:true});
    save();navigate("film");refreshTasks().catch(()=>{})
  }
  function film(){
    const task=result.task_id,id=result.project_id;
    $("#di-body").innerHTML=`<div class="di-film"><section class="di-monitor">
      <div class="di-row"><strong>${esc(board.title)}</strong><span>${seconds(result.frames/30)} · 30 fps</span></div>
      <div class="di-screen" data-shape="${board.aspect}"><video preload="metadata" controls id="di-final" playsinline hidden></video>
      <span id="di-job">正在完成导出…</span></div>
      <div class="di-row">${btn("timeline","进入时间线","di-primary")}${btn("srt","字幕 SRT")}<a class="di-upload" hidden id="di-download" download="成片.mp4">保存 MP4</a></div>
      </section><section class="di-paper di-kit">
        <span class="di-kicker">PUBLISHING KIT</span><h2>封面与文案</h2>
        <canvas id="di-cover" width="1280" height="720"></canvas>
        <div class="di-grid">${select("封面布局","layout",Object.fromEntries(Array.from({length:20},(_,i)=>[i,"T"+num(i)+" · "+["左对齐","下标题","中间留白","上标题","右对齐"][i%5]])),0)}
        ${select("配图镜头","coverShot",Object.fromEntries(board.shots.map((x,i)=>[i,"镜 "+num(i)+" · "+label("prop",x.prop)])),0)}</div>
        ${input("标题","coverTitle",board.title,'maxlength="120"')}
        <label>简介<textarea data-v="description" rows="3">${esc(board.shots.map(x=>x.line).join(" ").slice(0,320))}</textarea></label>
        <label>置顶评论<textarea data-v="comment" rows="2">${esc(board.language==="zh"?"「"+board.title+"」中，你最想把哪一步换个做法？":"What would you do differently?")}</textarea></label>
        <div class="di-row">${btn("cover","保存封面 PNG")}${btn("copy","保存文案")}${btn("json","保存导演稿")}</div>
        <small>文件只保存到本机。制作完成后可回到审分镜，修改单镜再生成新工程。</small>
      </section></div>`;
    cover();
    if(!task){$("#di-job").textContent=result.export_error||"工程已保存";return}
    const job=$("#di-job");
    async function status(){
      if(!dlg.open||!job.isConnected)return;
      try{
        const raw=await api("/api/tasks/"+encodeURIComponent(task));
        if(!job.isConnected)return;
        if(raw.stage==="failed")throw Error(raw.last_error||"导出失败，工程已保留");
        if(!raw.file_path||raw.stage==="rendering"){setTimeout(status,1250);return}
        if(raw.edit?.project_id!==id)throw Error("工程与成片编号不符，请重开时间线");
        const video=$("#di-final"),link=$("#di-download");
        video.src=link.href="/api/tasks/"+encodeURIComponent(task)+"/preview";
        video.hidden=link.hidden=false;job.hidden=true;link.download=board.title+".mp4"
      }catch(e){job.textContent=e.message}
    }
    status()
  }
  const field=k=>$('[data-v="'+k+'"]').value;
  let ticket=0;
  function cover(){
    const target=$("#di-cover"),k=Number(field("layout")),i=+field("coverShot");
    const stamp=++ticket;
    const x=board.shots[i],id=x.take?.id||x.material_id;
    const title=field("coverTitle").trim()||board.title;
    const mode=k%5,pair=[["#172735","#ffdb55"],["#f4eedb","#187360"],["#3b2958","#ffc0ae"],["#a13021","#fff1c3"]][Math.floor(k/5)];
    const vertical=board.aspect==="vertical";
    const w=vertical?1080:1280,h=vertical?1920:720;
    target.width=w;target.height=h;
    const c=target.getContext("2d");
    function compose(source){
      if(!target.isConnected||stamp!==ticket)return;
      const side=mode===0||mode===4;
      const box=side?[mode===0?w*.44:0,0,w*.56,h]:[0,mode===3?h*.33:0,w,h*.67];
      const [dx,dy,dw,dh]=box;
      c.fillStyle=pair[0];c.fillRect(0,0,w,h);
      const sw=source.videoWidth||source.width,sh=source.videoHeight||source.height,r=Math.max(dw/sw,dh/sh);
      c.save();c.beginPath();c.rect(...box);c.clip();
      c.drawImage(source,dx+(dw-sw*r)*.5,dy+(dh-sh*r)*.5,sw*r,sh*r);c.restore();
      if(mode===2){
        c.fillStyle=pair[0];c.fillRect(0,h*.56,w,h*.44)
      }
      const left=mode===4?.595*w:w*.05,top=side?.18*h:mode===3?.04*h:mode===2?.61*h:.705*h;
      const width=side?.345*w:w*.9, available=side?h*.65:h*.235;
      const chars=Array.from(title).slice(0,42);
      const count=side?6:(vertical?9:14),lines=[];
      while(chars.length)lines.push(chars.splice(0,count).join(""));
      const lineHeight=Math.min(width/count*1.22,available/lines.length);
      c.fillStyle=pair[1];c.fillRect(left,top,w*.085,h*.011);
      c.font="900 "+lineHeight*.9+"px Microsoft YaHei, sans-serif";c.textBaseline="middle";
      lines.forEach((v,j)=>c.fillText(v,left,top+.025*h+lineHeight*(j+.55),width))
    }
    if(id){
      const v=document.createElement("video");v.muted=true;v.preload="auto";
      v.onloadedmetadata=()=>{v.currentTime=Math.min(v.duration-.04,Math.max(.04,v.duration*x.beat/100))};
      v.onseeked=()=>{compose(v);v.removeAttribute("src");v.load()};
      v.onerror=()=>{if(v.hasAttribute("src")&&stamp===ticket)say("无法读取本镜画面，请核对素材库。",true)};
      v.src="/api/materials/"+encodeURIComponent(id)+"/preview"
    }else{
      const a=document.createElement("canvas");a.width=w;a.height=h;
      FrameflowInk.draw(a,setup(board,i),Math.floor(x.frames*.65));compose(a)
    }
  }
  function samplePrompt(r){
    const b=r.board;
    return ["# "+b.title,"",b.style+" · "+aspect[b.aspect]+" · "+seconds(r.frames/30),"","角色设定　"+b.character,"",
      ...r.prompts.flatMap((v,i)=>["## 镜头 "+num(i),"",v.prompt,"","动作帧 "+v.cue+" · 音效 "+label("effect",v.effect),""])].join("\n")
  }
  async function open(subject){
    if(dlg.open)return;
    header();dlg.showModal();
    await run("正在读取画风与素材…",async()=>{
      catalog=await request("catalog");library=(await api("/api/materials")).items;
      try{
        const state=JSON.parse(localStorage.getItem(storeKey)||"null");
        if(state?.draft&&style(state.draft.style)){
          draft=state.draft;board=state.board;result=state.result;history=state.history||[];selected=state.selected||0
        }
      }catch{}
      if(typeof subject==="string"&&subject.trim()){
        draft={...fresh(),input:"topic",source:subject.trim()};navigate("start")
      }else if(board){navigate(result?"film":"board")}
      else navigate("start")
    })
  }
  function choose(i){
    selected=i;stop();clock=Math.round(shot().frames*.35);edit();save();
  }
  function applyInput(el){
    const k=el.dataset.v;
    if(!k)return;
    const v=el.type==="checkbox"?el.checked:el.type==="number"?el.valueAsNumber:el.value;
    if(k==="frame"){stop();plain();clock=minClock(Number(v));paint();return}
    if(view==="film"){if(["layout","coverShot","coverTitle"].includes(k))cover();return}
    if(view==="start"){
      draft[k]=v;
      if(k==="planner")start();
      save();return
    }
    if(k==="approved"){approved=v;return}
    if(k==="prop"&&v==="custom"&&!shot().drawing?.length){
      if(letter(board)==="A"||shot().material_id){el.value=shot().prop;say("自绘道具仅用于代码绘制的镜头。",true);return}
      el.value=shot().prop;ink();return
    }
    const x=shot(),global=["style","voice","actor","effects","captions","aspect","title"].includes(k);
    if(global)board[k]=v;
    else if(k==="material_id"){if(v)x.material_id=v;else delete x.material_id;x.start=0}
    else x[k]=v;
    if(k==="captions"||k==="title"){result=null;clearSample()}
    else dirty(!global);
    if(["frames","start","beat"].includes(k)&&!Number.isFinite(v))return;
    if(el.tagName==="SELECT"||el.type==="checkbox"||el.type==="number"){
      clock=minClock(Math.round(x.frames*x.beat/100));edit()
    }else{
      plain();paint();$(".di-rail").innerHTML=rail();
      $('[data-v=approved]').checked=false;
    }
    $('[data-di=film]').disabled=!result;
    say();save()
  }
  dlg.addEventListener("input",e=>{
    if(!busy&&["text","textarea","range"].includes(e.target.type))applyInput(e.target)
  });
  dlg.addEventListener("change",e=>{
    const el=e.target,k=el.dataset.file;
    if(busy)return;
    if(!k){
      if(el.type==="number"){
        if(!el.value||!el.checkValidity()){say("请在允许的范围内填写整数。",true);el.reportValidity();return}
      }
      if(!["text","textarea","range"].includes(el.type))applyInput(el);
      return
    }
    const f=el.files?.[0];el.value="";if(!f)return;
    run("正在读取文件…",async()=>{
      if(k==="board"){
        if(f.size>1024*1024)throw Error("导演稿超过 1 MiB");
        const incoming=JSON.parse(await f.text());
        const r=await request("prompts",{board:incoming.board||incoming});
        archive();board=r.board;selected=0;result=null;clearSample();navigate("board");return
      }
      if(!rights())return;
      const body=new FormData();body.append("file",f);body.append("rights_confirmed","true");
      if(k==="material"){
        const m=await api("/api/materials",{method:"POST",body});
        if(!m.duration_seconds)throw Error("请选择本机视频。");
        library.unshift(m);shot().material_id=m.id;shot().start=0;
      }else{
        const m=await api("/api/studio/"+k,{method:"POST",headers,body});
        if(k==="music")board.music=m.id;else shot().narration=m.id
      }
      dirty();edit()
    })
  });
  dlg.addEventListener("click",e=>{
    const b=e.target.closest("button");if(!b)return;
    const {di:op,input:kind,mode,style:id,shot:index,back}=b.dataset;
    if(op==="cancel"){cancel=true;say("正在完成当前镜头…");return}
    if(busy)return;
    if(op==="close"){dlg.close();return}
    if(["start","board","film","history"].includes(op)){navigate(op);return}
    if(back!=null){
      const item=(board?[{board,result},...history]:history)[Number(back)];
      if(item.board!==board){archive();board=structuredClone(item.board);result=item.result;if(item.draft)draft=structuredClone(item.draft)}
      selected=0;clearSample();navigate(result?"film":"board");save();return
    }
    if(index!=null){choose(Number(index));return}
    if(kind||mode||id||op==="demo"){
      if(kind){draft.input=kind;if(draft.source===demo&&kind!=="script")draft.source=""}
      if(op==="demo"){draft.input="script";draft.source=demo}
      if(mode&&mode!==letter(draft))draft.style=mode+"1";
      if(id)draft.style=id;
      if(id){
        all("[data-style]").forEach(el=>el.setAttribute("aria-pressed",String(el.dataset.style===id)));
        $("#di-style-note").textContent=style(id)[2]
      }else start();
      save();return
    }
    if(op==="plan")return run("正在编排镜头…",async()=>{
      if(!draft.source.trim())throw Error("先写一句想讲的内容。");
      if(!$("#di-body input[type=number]").checkValidity())throw Error("请填写 0–1800 的整数秒数。");
      const model_consent=draft.planner==="model"&&consent("将文稿和角色说明发送到已配置的文本模型。");
      const r=await request("plan",{...draft,model_consent});
      archive();clearSample();board=r.board;result=null;selected=0;clock=Math.round(shot().frames*.35);navigate("board");
      say("已生成 "+board.shots.length+" 镜。可先播放无声预演，再试听或看带声音的片头。")
    });
    if(!board)return;
    if(op==="ink")return ink();
    if(op==="share-prop"){
      const current=shot(),strokes=current.drawing;
      if(!strokes?.length||!confirm("将这一组笔画复制到其他使用自绘道具的镜头？"))return;
      for(const s of board.shots)if(s.prop==="custom"&&s!==current){s.drawing=structuredClone(strokes);delete s.take}
      clearSample();result=null;save();navigate("board");return
    }
    if(op==="play")return play();
    if(op==="json")return download(JSON.stringify({board},null,2),"application/json","导演稿.json");
    if(op==="srt")return download(result.srt,"application/x-subrip","字幕.srt");
    if(op==="copy")return download(["coverTitle","description","comment"].map(field).join("\n\n"),"text/plain","发布文案.txt");
    if(op==="cover")return $("#di-cover").toBlob(file=>download(file,"image/png","封面.png"));
    if(op==="timeline"){dlg.close();return window.openTimeline({project:result.project_id})}
    if(op==="prompts")return run("正在整理镜头说明…",async()=>download(samplePrompt(await request("prompts",{board})),"text/markdown","逐镜提示词.md"));
    if(op==="preview"||op==="sample")return run(op==="preview"?"正在制作本镜样片…":"正在制作最多 20 秒的片头样片…",()=>movie(op));
    if(op==="generate")return run("正在等待模型返回视频…",async()=>{
      if(!rights())return;
      const model_consent=consent("确认本镜分镜，将画面说明、台词及角色描述发送到视频模型生成一段新视频。");
      const r=await request("generate",{board,shot:selected+1,model_consent,approved:true,rights_confirmed:true});
      library=(await api("/api/materials")).items;shot().material_id=r.material_id;shot().start=0;dirty();edit();say("视频已入库，请检查播放效果并调整入点。")
    });
    if(op==="take")return run("正在绘制这一个镜头…",async()=>{
      validateReady();await take(selected,narrator([selected]));edit();say("镜头已保存，可在时间线的素材库搜索「火柴人导演」。")
    });
    if(op==="render")return run("正在准备成片…",produce,true);
    if(["add","up","down","remove","unmusic","unvoice"].includes(op)){
      let i=selected;const list=board.shots;
      if(op==="add"){
        if(list.length>=120)return say("最多 120 镜",true);
        list.splice(++i,0,{...shot(),line:"",label:"",take:undefined,narration:undefined,material_id:undefined,start:0})
      }else if(op==="remove"){
        if(list.length===1||!confirm("删除这一镜？已入库的素材保留。"))return;
        list.splice(i,1);i=Math.min(i,list.length-1)
      }else if(op==="up"||op==="down"){
        const to=i+(op==="up"?-1:1);if(!list[to])return;
        [list[i],list[to]]=[list[to],list[i]];i=to
      }else if(op==="unmusic")board.music=null;
      else if(op==="unvoice"){delete shot().narration;delete shot().take}
      result=null;clearSample();choose(i);$('[data-di=film]').disabled=true
    }
  });
  dlg.oncancel=e=>{if(busy)e.preventDefault()};
  dlg.onclose=()=>{stop();clearSample();dlg.innerHTML="";if(location.hash==="#director")historyReplace()};
  function historyReplace(){window.history.replaceState(null,"","#workspace")}
  window.openDirector=open;
  document.querySelectorAll("[data-director]").forEach(el=>el.onclick=()=>open());
  const route=()=>{if(location.hash==="#director")open()};
  window.addEventListener("hashchange",route);window.addEventListener("DOMContentLoaded",route)
})();
