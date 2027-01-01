"use strict";

// Separate dialog so cancelling never navigates away from the cut in progress.
function createEpisodeTools({studio,request,stop,activate,url,aspect,styles,looks,seconds,time,esc,refreshLibrary,library}) {
  const apiPath="/api/studio/";
  const check=studio(apiPath+"editor-check").catch(()=>null);
  const capabilities=c=>!c?"未能检查剪辑环境，请检查本机服务。":
    !c.ffmpeg||!c.h264||!c.ffprobe?"需要 FFmpeg（含 libx264）和 FFprobe，请检查工作台配置。":
    !c.subtitles?"缺少 FFmpeg 的 ass 滤镜，暂时不能烧录字幕。":
    !c.model||!c.whisper?"本机剪辑可用 · 未配置离线识别，可导入 SRT":"本机剪辑、字幕与离线语音识别可用";
  check.then(c=>document.querySelector("#editor-check").textContent=capabilities(c));
  const select=(entries,key)=>entries.map(([v,t])=>`<option value="${esc(v)}" ${v===key?"selected":""}>${esc(t)}</option>`).join("");
  const media=m=>m.task?"task/"+m.task:"material/"+m.material;
  const parse=v=>{const [kind,id]=v.split("/");return {[kind]:id};};
  const sec=n=>seconds(n)+" 秒";
  async function open({id=null,version=null,speech=false,task=null,title=""}={}){
    stop();
    if(document.querySelector("#new-episode"))return;
    const box=document.createElement("dialog");
    box.id="new-episode";box.setAttribute("aria-labelledby","episode-label");
    box.className="studio st-modal";
    document.body.append(box);
    const $=q=>box.querySelector(q);
    box.innerHTML=`<header class="editor-heading"><div><div class="eyebrow">frameflow / edit</div><h2 id="episode-label">${speech?"剪口播":"做下一期"}</h2></div>
      <button class="icon-button" id="ep-close" aria-label="关闭">×</button></header>
      <div class="episode-form-area"></div><div role="status">正在读取本机工程…</div>`;
    let pending=false;
    box.oncancel=e=>{if(pending)e.preventDefault();};
    box.onclose=()=>box.remove();
    $("#ep-close").onclick=()=>{if(!pending)box.close();};
    box.showModal();
    const say=(msg,error=false)=>{
      const el=$("[role=status]");
      el.textContent=msg;el.classList.toggle("ed-error",error);
      if(error)el.scrollIntoView({block:"nearest"});
    };
    try{
      const startsUrl=apiPath+"episode-starts";
      const [projects,c,,saved]=await Promise.all([request(),check,refreshLibrary(),studio(startsUrl).catch(e=>e)]);
      if(!box.open)return;
      const {tasks,items}=library();
      const choices=[...items.map(m=>["material/"+m.id,m.name]),...tasks.map(t=>["task/"+t.id,t.title])];
      const names=new Map(choices);
      const exports=tasks.filter(t=>t.edit);
      const base=task?"export/"+task:speech?"":id||projects[0]?.id||(exports[0]?"export/"+exports[0].id:"");
      if(task&&!exports.some(t=>t.id===task))throw Error("所选成片暂不可用，请刷新后核对。");
      if(id&&!speech&&!projects.some(p=>p.id===id))throw Error("找不到所选上期工程，请重新打开工程库。");
      const exportLabel=t=>"成片 · "+t.title+" · v"+t.edit.revision+" · "+aspect[t.edit.timeline.aspect];
      $(".episode-form-area").innerHTML=`<form id="ep-form">
        <section>
        <div id="ep-starts" hidden><label>常用起点<select id="ep-favorite"></select></label>
          <button type="button" id="ep-remove" class="text-button" disabled>移除起点</button>
          <small id="ep-start-info"></small></div>
        <div class="ep-pair">
        <label>沿用剪法<select id="ep-base">${select([["","不沿用，从本期开始"],...projects.map(p=>[p.id,p.title+" · v"+p.revision]),...exports.map(t=>["export/"+t.id,exportLabel(t)])],base)}</select></label>
        <label id="ep-version-label">选择版本<select id="ep-version"></select></label></div>
        <div id="ep-cut"></div>
        <button type="button" id="ep-refresh" class="text-button" hidden>重新读取上期版本</button></section>
        <section><div class="ep-pair"><label>本期标题<input maxlength="120" required id="ep-title" placeholder="填写本期的新标题"></label>
        <label>画幅<select id="ep-aspect">${select(Object.entries(aspect),"vertical")}</select></label></div>
        <label>本期画面与原声<select id="ep-video">${select([["","纯色底，稍后配画面"],...choices],"")}</select></label>
        <div class="ep-files">
          <label>导入视频或图片<input id="ep-upload" type="file" accept=".mp4,.mov,.m4v,.webm,.mkv,.avi,.jpg,.png,.jpeg"></label>
          <label>独立口播 · 替代视频原声<input id="ep-audio" type="file" accept=".wav,.mp3,.flac,.m4a,.aac,.ogg"></label>
          <label>本期字幕 · UTF-8<input id="ep-srt" type="file" accept=".srt"></label></div>
        <label>正文剪法<select id="ep-pacing">
          <option value="follow">沿用上期切点，有字幕时对齐句首</option>
          <option value="sentences">按本期 SRT 一句一镜</option>
          <option value="continuous">连续口播，稍后手动切分</option>
        </select></label>
        <details id="ep-save-start" hidden><summary>把这套剪法存为常用起点</summary>
          <small>保存所选版本、画幅、正文剪法、片头尾段数和沿用选项。下次仍需核对片头尾原声。本期文件、标题和授权不会保存到起点。</small>
          <div class="st-row"><input id="ep-start-name" maxlength="60" aria-label="常用起点名称" placeholder="例如　每周测评 · 方形">
          <button type="button" class="mini-button" id="ep-pin">保存起点</button></div>
        </details>
        <div class="st-row"><small>视频、录音或 SRT 至少选一项。字幕从本期正文起算，片头自动顺延。</small>
          <button type="button" id="ep-reset" class="text-button">清空本期素材</button></div>
        <label class="st-check" id="ep-rights-row" hidden><input type="checkbox" id="ep-rights">我有权将所选文件导入本机工作台并用于剪辑。</label>
        <small>${esc(capabilities(c))}</small></section>
        <div id="ep-summary" tabindex="-1" hidden></div>
        <footer class="st-row"><small id="ep-info">核对时将所选音视频和图片导入本机，暂不建工程。</small>
          <button type="button" id="ep-back" class="mini-button" hidden>返回修改</button>
          <button type="submit" id="ep-submit" class="st-main">核对本期内容 →</button></footer>
      </form>`;
      if(!projects.length&&!exports.length&&!speech)$("#ep-base").insertAdjacentHTML("afterend",'<small>暂无时间线工程，可直接从本期口播开始。已有分镜请从首页「分镜草稿与版本」续作。</small>');
      let outline=null,source=null,payload=null,serial=0,starts=Array.isArray(saved)?saved:[];
      const uploads=new WeakMap();
      const form=$("#ep-form"),submit=$("#ep-submit"),result=$("#ep-summary");
      $("#ep-title").value=Array.from(title).slice(0,120).join("");
      const initialInfo=$("#ep-info").textContent;
      const file=id=>$(id).files[0];
      const invalidate=()=>{
        result.hidden=true;payload=null;submit.textContent="核对本期内容 →";
        form.classList.remove("ep-checking");$("#ep-back").hidden=true;
        $("#ep-info").textContent=initialInfo;
        $("#ep-rights-row").hidden=!file("#ep-upload")&&!file("#ep-audio")&&!file("#ep-srt");
        say("");
      };
      $("#ep-back").onclick=()=>{
        invalidate();box.scrollTop=0;$("#ep-title").focus({preventScroll:true});
      };
      const favorite=$("#ep-favorite"),remove=$("#ep-remove"),saveStart=$("#ep-save-start");
      const hint=msg=>$("#ep-start-info").textContent=msg;
      function showStarts(selected=""){
        $("#ep-starts").hidden=!starts.length&&!(saved instanceof Error);
        favorite.innerHTML=select([["","选取已存的栏目剪法…"],...starts.map(({id,setup})=>[id,setup.name])],selected);
        remove.disabled=!selected;
        hint(saved instanceof Error?"常用起点暂时无法读取，可直接选择上期。":"");
      }
      showStarts();
      const describe=setup=>{
        const version=$("#ep-version").value;
        const cut=outline?.versions.find(v=>String(v.revision)===version)?.cut||outline?.current;
        source=cut?{id:outline.id,revision:outline.revision,version:version?+version:null,export:outline.export}:null;
        $("#ep-aspect").value=setup?.aspect||cut?.aspect||"vertical";
        if(setup)$("#ep-pacing").value=setup.pacing;
        saveStart.hidden=!(source?.version||source?.export);
        saveStart.open=false;
        $("#ep-pacing").options[0].textContent=cut?"沿用上期切点，有字幕时对齐句首":"整段保留，按句配画面";
        if(!cut){$("#ep-cut").innerHTML="";return;}
        const limit=cut.clips.length;
        const overlayCount=cut.overlay_starts?.length??cut.layers.filter(l=>!l.hidden&&l.content.kind==="overlay"&&l.content.opacity!==0).length;
        const counts=[...Array(limit+1)].map((_,i)=>[String(i),i?i+" 段":"不沿用"]);
        let intro=0,outro=0;
        while(cut.clips[intro]?.bookend==="intro")intro++;
        while(cut.clips[limit-outro-1]?.bookend==="outro")outro++;
        $("#ep-cut").innerHTML=`<div class="ep-meter">${cut.clips.map((v,i)=>`<i title="${i+1} · ${sec(v.frames)}" style="flex:${v.frames}"></i>`).join("")}</div>
          <div class="st-row"><small>${limit} 段 · ${sec(cut.frames)} · ${esc(aspect[cut.aspect])}</small>
          <label class="st-check"><input type="checkbox" checked id="ep-style">沿用调色、转场和字幕 · ${esc(styles[cut.caption_style.preset])}</label></div>
          ${cut.terms.length?`<label class="st-check"><input type="checkbox" id="ep-terms" checked>沿用栏目专名表（${cut.terms.length} 条）</label>`:""}
          ${overlayCount?`<label class="st-check"><input type="checkbox" id="ep-guide">参考上期 ${overlayCount} 处配画的位置，按正文比例提示本期要找镜头的句子</label>`:""}
          <div class="ep-pair"><label>片头 · 从开头取<select id="ep-intro">${select(counts,String(intro))}</select></label>
          <label>片尾 · 从末尾取<select id="ep-outro">${select(counts,String(outro))}</select></label></div>
          <div id="ep-ends" hidden><div id="ep-media"></div>
          <label class="st-check"><input type="checkbox" id="ep-sound">保留所选片头尾的素材原声</label>
          <small>请核对画面里已有的文字与日期。上期绑定的混音不会带入。</small></div>
          <small>正文不带入上期台词、证据画面、标记、叠加轨道、片名和发布文案。</small>`;
        if(setup){
          $("#ep-intro").value=String(setup.intro);
          $("#ep-outro").value=String(setup.outro);
          $("#ep-style").checked=!setup.reset_style;
          if($("#ep-terms"))$("#ep-terms").checked=!setup.reset_terms;
          if($("#ep-guide"))$("#ep-guide").checked=setup.guide_overlays;
        }
        updateEnds(cut);
        $("#ep-intro").onchange=$("#ep-outro").onchange=()=>updateEnds(cut);
      };
      function updateEnds(cut){
        const a=+$("#ep-intro").value,b=+$("#ep-outro").value;
        const active=i=>i<a||i>=cut.clips.length-b;
        $("#ep-ends").hidden=!(a+b);
        $("#ep-sound").checked=false;
        $("#ep-media").innerHTML=cut.clips.map((v,i)=>{
          $(".ep-meter").children[i].classList.toggle("kept",active(i));
          if(!active(i))return "";
          const name=names.get(media(v.media))||"来源待核对";
          const img=items.find(it=>it.id===v.media.material)?.duration_seconds===null;
          const src=esc(url(v.media));
          const out=v.in_frame+Math.round(v.frames*(v.speed||100)/100);
          return `<div>${img?`<img alt="" src="${src}">`:`<video controls muted playsinline preload="metadata" src="${src}#t=${seconds(v.in_frame)},${seconds(out)}"></video>`}
            <small>第 ${i+1} 段 · ${esc(name)} · 入点 ${sec(v.in_frame)} · ${sec(v.frames)}</small></div>`;
        }).join("");
      }
      async function choose(rev=null,setup=null){
        const ticket=++serial;
        submit.disabled=true;
        source=null;saveStart.hidden=true;
        $("#ep-version").disabled=true;
        $("#ep-version").replaceChildren();
        const selected=$("#ep-base").value;
        $("#ep-version-label").hidden=!selected;
        $("#ep-cut").replaceChildren();
        try{
          const output=exports.find(t=>"export/"+t.id===selected),snap=output?.edit;
          const next=snap?{id:snap.project_id,revision:snap.revision,export:output.id,versions:[],
            current:{...snap.timeline,terms:snap.timeline.terms||[],frames:snap.timeline.clips.reduce((n,c)=>n+c.frames,0)}}
            :selected?await request("/"+selected+"/outline"):null;
          if(ticket!==serial||!box.open)return;
          outline=next;
          $("#ep-version").innerHTML=select([["",snap?"已导出的版本":"当前剪辑"],...(outline?.versions||[]).map(v=>[String(v.revision),v.name+" · v"+v.revision])],String(rev));
          if(outline&&!snap)$("#ep-base").selectedOptions[0].textContent=outline.current.title+" · v"+outline.revision;
          if(rev&&+$("#ep-version").value!==rev){
            $("#ep-refresh").hidden=true;
            $("#ep-version").disabled=false;
            $("#ep-version").selectedIndex=-1;
            throw Error("所选命名版本已移除，请重新选择上期。");
          }
          describe(setup);$("#ep-version").disabled=false;submit.disabled=false;
          if(setup?.name)hint("已套用「"+setup.name+"」。片头尾默认静音，沿用项仍可修改。");
        }catch(e){if(ticket===serial)say(e.message,true);}
      }
      const detach=()=>{favorite.value="";remove.disabled=true;hint("");};
      $("#ep-base").onchange=()=>{detach();$("#ep-refresh").hidden=true;choose();};
      $("#ep-version").onchange=()=>{detach();$("#ep-refresh").hidden=true;describe();submit.disabled=false;};
      favorite.onchange=()=>{
        invalidate();hint("");$("#ep-refresh").hidden=true;
        const setup=starts.find(v=>v.id===favorite.value)?.setup;
        remove.disabled=!setup;
        if(!setup)return choose();
        const src=setup.source,base=$("#ep-base");
        base.value=src.export?"export/"+src.export:src.id;
        if(!base.value){
          serial++;source=null;saveStart.hidden=true;submit.disabled=true;
          $("#ep-version").replaceChildren();$("#ep-cut").replaceChildren();
          hint("此起点的上期已不可用。请另选工程、成片或移除起点。");
          return;
        }
        choose(src.version,setup);
      };
      const reuseOptions=()=>({
        aspect:$("#ep-aspect").value,source,pacing:$("#ep-pacing").value,
        intro:Number($("#ep-intro")?.value||0),outro:Number($("#ep-outro")?.value||0),
        guide_overlays:!!$("#ep-guide")?.checked,reset_style:$("#ep-style")?.checked===false,
        reset_terms:$("#ep-terms")?.checked===false
      });
      const startName=$("#ep-start-name");
      startName.onkeydown=e=>{if(e.key==="Enter"&&!e.isComposing){e.preventDefault();$("#ep-pin").click();}};
      async function editStarts(adding){
        if(pending)return;
        const name=startName.value.trim();
        if(adding&&!name){startName.focus();return say("请填写常用起点名称。",true);}
        if(!adding&&(!favorite.value||!confirm("只移除常用起点，保留上期工程、版本和所有素材？")))return;
        pending=true;form.inert=true;
        try{
          starts=adding?await studio(startsUrl,{name,...reuseOptions()}):
            await api(startsUrl+"/"+encodeURIComponent(favorite.value),{method:"DELETE",headers:{"X-Frameflow":"studio"}});
          startName.value="";saveStart.open=false;
          showStarts(adding?starts[0].id:"");
          if(adding)hint("已保存。下次在这里选择它即可沿用这套剪法。");
          say(adding?"常用起点已保存在本机。":"已移除起点，本次选择仍保留。");
        }catch(e){
          if(e.status===409){$("#ep-refresh").hidden=false;submit.disabled=true;}
          say(e.message,true);
        }finally{pending=false;form.inert=false;}
      }
      $("#ep-pin").onclick=()=>editStarts(true);
      remove.onclick=()=>editStarts(false);
      $("#ep-refresh").onclick=async()=>{
        invalidate();$("#ep-refresh").hidden=true;
        const setup=source?.version?{...reuseOptions(),name:starts.find(v=>v.id===favorite.value)?.setup.name}:null;
        if(!setup)detach();
        await choose(source?.version,setup);
        if(!submit.disabled)say("已重新读取上期。请核对版本、画幅与片头尾，本期文件已保留。");
      };
      form.oninput=invalidate;
      form.onchange=e=>{
        invalidate();
        if(e.target.matches("#ep-aspect,#ep-pacing,#ep-intro,#ep-outro,#ep-style,#ep-terms,#ep-guide"))detach();
        if(e.target.id==="ep-video"){$("#ep-upload").value="";invalidate();}
        if(e.target.id==="ep-upload"&&file("#ep-upload"))$("#ep-video").value="";
        if(e.target.type==="file")$("#ep-rights").checked=false;
      };
      $("#ep-reset").onclick=()=>{
        form.querySelectorAll("input[type=file],#ep-video").forEach(el=>el.value="");
        $("#ep-rights").checked=false;invalidate();
      };
      async function upload(f,audio=false){
        if(uploads.has(f))return uploads.get(f);
        say("正在导入 "+f.name+"…");
        const body=new FormData();body.append("file",f);body.append("rights_confirmed","true");
        const item=audio?await studio(apiPath+"narration",body):await api("/api/materials",{method:"POST",body});
        uploads.set(f,item.id);return item.id;
      }
      async function collect(){
        const s=file("#ep-srt"),v=file("#ep-upload"),a=file("#ep-audio");
        if((s||v||a)&&!$("#ep-rights").checked)throw Error("请确认所选素材的使用授权。");
        if(!(s||v||a||$("#ep-video").value))throw Error("请先选择口播视频、录音或 SRT。");
        if(!$("#ep-title").value.trim())throw Error("请填写本期标题。");
        if($("#ep-pacing").value==="sentences"&&!s)throw Error("一句一镜需要本期 SRT，请导入字幕或更换剪法。");
        if(source&&Number($("#ep-intro").value)+Number($("#ep-outro").value)>$("#ep-intro").length-1)throw Error("片头和片尾不能重叠。");
        let srt;
        if(s){
          if(s.size>512000)throw Error("SRT 最大 512 KB。");
          try{srt=new TextDecoder("utf-8",{fatal:true}).decode(await s.arrayBuffer());}
          catch{throw Error("请将字幕保存为 UTF-8。");}
        }
        return {title:$("#ep-title").value.trim(),...reuseOptions(),bookend_audio:!!$("#ep-sound")?.checked,srt,
          video:v?{material:await upload(v)}:$("#ep-video").value?parse($("#ep-video").value):null,
          narration:a?await upload(a,true):null};
      }
      form.onsubmit=async e=>{
        e.preventDefault();if(pending||submit.disabled)return;
        pending=true;form.inert=true;
        try{
          if(payload){
            say("正在保存到本机…");
            const p=await studio(apiPath+"episodes",payload);
            box.close();
            await activate(p);
            return;
          }
          const data=await collect();
          say("正在核对时长与素材…");
          const r=await studio(apiPath+"episodes",{...data,dry_run:true});
          const picture=file("#ep-upload")?.name||$("#ep-video").selectedOptions[0].textContent;
          const voice=file("#ep-audio")?.name|| (r.audible?"视频原声":"正文无声");
          const imported=file("#ep-srt")?.name;
          const previous=data.source?$("#ep-base").selectedOptions[0].textContent:"";
          const terms=r.terms.filter(rule=>r.transcript.some(l=>l.text.includes(rule.from)));
          result.innerHTML=`<h3>${esc(data.title)} · ${aspect[r.aspect]} · ${sec(r.frames)}</h3>
            <div class="ep-meter">${r.clips.map(v=>`<i class="${v.bookend?"kept":""}" style="flex:${v.frames}" title="${sec(v.frames)} · ${looks[v.look]}"></i>`).join("")}</div>
            <dl>${data.source?`<dt>沿用</dt><dd>${esc(data.source.version?outline.current.title+" · "+$("#ep-version").selectedOptions[0].textContent:previous)}</dd>`:""}
            <dt>画面</dt><dd>${esc(picture)}</dd><dt>声音</dt><dd>${esc(voice)}</dd>
            <dt>字幕</dt><dd>${esc(imported||"未导入，可稍后添加")}</dd></dl>
            ${data.intro||data.outro?`<p>保留片头 ${data.intro} 段、片尾 ${data.outro} 段 · ${data.bookend_audio?"使用素材原声":"片头尾静音"}</p>`:""}
            ${data.source?`<small>未沿用上期 ${r.cleared_lines} 句字幕、${r.cleared_layers} 个附加片段与发布文案。</small>`:""}
            ${data.guide_overlays?`<p>本期标出 ${r.guides} 处待配画，只提示位置，请按台词核对。</p>`:""}
            ${terms.length?`<p>专名待核对 · ${esc(terms.slice(0,3).map(rule=>rule.from+" → "+rule.to).join("、"))}${terms.length>3?" 等 "+terms.length+" 条":""}</p>`:""}
            <h4>${r.clips.length} 段 · ${r.transcript.length} 句${r.transcript.length?" · 分 / 秒 / 帧":""}</h4>
            <div class="ep-lines">${r.transcript.map(l=>`<div><time>${time(l.start)} – ${time(l.end)}</time>${esc(l.text)}</div>`).join("")}</div>
            <details><summary>逐镜核对 · ${r.clips.length} 段</summary><div class="ep-lines">${r.clips.map((v,i)=>`<div>第 ${i+1} 镜　${sec(v.frames)} · ${looks[v.look]}${v.bookend==="intro"?" · 片头":v.bookend?" · 片尾":""}</div>`).join("")}</div></details>`;
          payload=data;
          form.querySelectorAll("video").forEach(v=>v.pause());
          form.classList.add("ep-checking");$("#ep-back").hidden=false;
          $("#ep-info").textContent="只在本机新建工程，保留上期原版。";
          result.hidden=false;submit.textContent="创建独立工程";say("");box.scrollTop=0;
        }catch(e){
          if(source&&!source.export&&e.status===409){
            invalidate();submit.disabled=true;$("#ep-refresh").hidden=false;
            say("上期工程已在其他窗口修改。请重新读取上期版本，本期文件已保留。",true);
            $("#ep-refresh").scrollIntoView({block:"center"});
          }else say(e.message,true);
        }
        finally{pending=false;form.inert=false;if(payload&&box.open)result.focus({preventScroll:true});}
      };
      say("");await choose(version);
    }catch(e){say(e.message,true);}
  }
  return {open};
}
