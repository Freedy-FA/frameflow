"use strict";

// Keep audition state private. The caller decides whether a confirmed pair
// of text and frame ranges describes a cut or a subtitle highlight.
window.FrameflowPhrase=function({dialog,line,row,time,seconds,headers,ripple,selection,previous,url,revision,language,done,review,buttonLabel,emphasis=false}){
  const box=document.createElement("dialog");
  box.id="ed-phrase";
  box.setAttribute("aria-labelledby","ed-phrase-title");
  box.innerHTML=`<header class="ed-row"><h3 id="ed-phrase-title">句内精剪 <small>第 ${line} 句 · ${seconds(row.end-row.start)} 秒</small></h3>
      <button type="button" class="ed-close" aria-label="关闭句内精剪">×</button></header>
    <div class="ep-body">
      <div class="ed-row ep-tools"><b>选中要剪掉的字词</b><button type="button" id="ep-align" disabled>本机定位字词</button></div>
      <div class="ep-text" role="group" aria-label="选择要剪掉的文字"></div>
      <small id="ep-help">点选或拖选连续文字。按住 Shift 可扩展选区。</small>
      <div class="ep-wave">
        <canvas aria-label="主轨波形，拖动设置切点"></canvas>
        <div class="ep-span"></div><i hidden></i>
      </div>
      <div class="ep-clock"><span>${time(row.start)}</span><b></b><span>${time(row.end)}</span></div>
      <div class="ep-trim">
        <label for="ep-in">起点</label><input type="range" id="ep-in" step="1"><output for="ep-in"></output>
        <label for="ep-out">终点</label><input type="range" id="ep-out" step="1"><output for="ep-out"></output>
      </div>
      <div class="ed-row ep-listen">
        <button type="button" data-hear="full">▶ 听原句</button>
        <button type="button" data-hear="cut">▶ 听选区</button>
        <button type="button" data-hear="join">▶ 听剪后</button>
        <small>仅主轨 · 方向键微调 1 帧</small>
      </div>
      <div class="ep-result"><small>剪后字幕</small><p></p></div>
      <small id="ep-note" role="status">正在读取本机主轨…</small>
    </div>
    <footer class="ed-row"><small>${ripple?"联动未锁定的附加片段":"仅剪主轨"}</small>
      <button type="button" id="ep-back">返回</button>
      <button type="button" id="ep-review" class="ed-go" disabled>生成试剪</button></footer>`;
  dialog.append(box);
  if(buttonLabel)box.querySelector("#ep-review").textContent=buttonLabel;
  const find=q=>box.querySelector(q);
  const all=q=>Array.from(box.querySelectorAll(q));
  if(emphasis){
    find("h3").firstChild.data="字幕高亮 ";
    find(".ed-close").setAttribute("aria-label","关闭字幕高亮");
    find(".ep-tools b").textContent="选中文字，再拖动波形设置高亮时段";
    find(".ep-text").setAttribute("aria-label","选择要高亮的文字");
    find('[data-hear="join"]').hidden=true;
    find(".ep-result small").textContent="高亮预览";
    find("footer small").textContent="只改字幕颜色，替换重叠时段的高亮";
  }
  const {start,end}=row,len=end-start;
  const chars=Array.from(row.text),chosen=previous||selection;
  let from=chosen?.from??0,to=chosen?.to??0,anchor=from;
  let left=previous?.start??start,right=previous?.end??end,adjusted=!!previous;
  let words=[],peaks=[],samples=null,ac=null,playing=null,timer,drag=null,loading=false;
  const ctrl=new AbortController(),signal=ctrl.signal;
  const first=find("#ep-in"),last=find("#ep-out"),align=find("#ep-align");
  const note=(s,error=false)=>{
    find("#ep-note").textContent=s;
    find("#ep-note").classList.toggle("ed-error",error);
  };
  const range=(el,min,max)=>{el.min=min;el.max=max;};
  range(first,start,end-1);range(last,start+1,end);
  const text=find(".ep-text");
  const buttons=[];
  let pos=0;
  for(const unit of new Intl.Segmenter(undefined,{granularity:"grapheme"}).segment(row.text)){
    const b=document.createElement("button");
    b.type="button";b.textContent=unit.segment;
    b.dataset.from=pos;pos+=Array.from(unit.segment).length;b.dataset.to=pos;
    text.append(b);buttons.push(b);
  }
  const stop=()=>{
    cancelAnimationFrame(timer);
    if(playing){playing.sources.forEach(s=>s.stop());playing=null;}
    find(".ep-wave i").hidden=true;
    for(const b of all("[data-hear]")){b.setAttribute("aria-pressed","false");b.textContent=b.dataset.label;}
    for(const b of buttons)b.classList.remove("ep-current");
  };
  const rest=()=>chars.slice(0,from).concat(chars.slice(to)).join("").trim().replace(/\s+/gu," ");
  const selected=()=>chars.slice(from,to).join("").trim();
  function update(){
    stop();
    for(const b of buttons){
      b.setAttribute("aria-pressed",+b.dataset.from<to&&+b.dataset.to>from);
      b.classList.toggle("ep-timed",words.some(w=>w.from<=+b.dataset.from&&w.to>=+b.dataset.to));
    }
    first.value=left;last.value=right;
    find('[for="ep-in"]:is(output)').textContent=time(left);
    find('[for="ep-out"]:is(output)').textContent=time(right);
    find(".ep-span").style.cssText="left:"+100*(left-start)/len+"%;width:"+100*(right-left)/len+"%";
    find(".ep-clock b").textContent=(emphasis?"高亮 ":"剪掉 ")+(right-left)+" 帧 · "+seconds(right-left)+" 秒";
    if(emphasis){
      const mark=document.createElement("mark");
      mark.textContent=chars.slice(from,to).join("");
      find(".ep-result p").replaceChildren(chars.slice(0,from).join(""),mark,chars.slice(to).join(""));
    }else find(".ep-result p").textContent=rest()||"（移除本句字幕）";
    const whole=right-left===len;
    find("#ep-review").disabled=loading||!selected()||(!emphasis&&whole&&!!rest());
    for(const b of all("[data-hear]"))b.disabled=!samples||b.dataset.hear==="join"&&whole;
  }
  function match(){
    const match=words.filter(w=>w.from<to&&w.to>from);
    const first=match[0],last=match.at(-1);
    const missing=chars.slice(from,to).some((ch,i)=>/[\p{L}\p{N}]/u.test(ch)&&
      !match.some(w=>w.from<=from+i&&from+i<w.to));
    if(first&&!missing&&first.from>=from&&last.to<=to){
      adjusted=false;left=first.start;right=last.end;
      note("已按本机识别定位。请试听切口，必要时拖动调整。");
    }else{
      if(!adjusted){left=start;right=end;}
      note(words.length?"所选文字没有独立的时间码，请拖选波形。":"请在波形上拖选音画范围，或先定位字词。");
    }
  }
  function select(b,extend){
    if(!extend)anchor=+b.dataset.from;
    from=Math.min(anchor,+b.dataset.from);
    to=Math.max(+b.dataset.to,+buttons.find(x=>+x.dataset.from<=anchor&&+x.dataset.to>anchor).dataset.to);
    match();update();
  }
  text.onpointerdown=e=>{
    const b=e.target.closest("button");
    if(!b||e.button!==0)return;
    b.focus({preventScroll:true});
    text.setPointerCapture(e.pointerId);
    drag=e.pointerId;
    select(b,e.shiftKey);
  };
  text.onpointermove=e=>{
    if(e.pointerId!==drag)return;
    const b=document.elementFromPoint(e.clientX,e.clientY)?.closest(".ep-text button");
    if(b&&text.contains(b))select(b,true);
  };
  text.onlostpointercapture=()=>{drag=null;};
  text.onclick=e=>{if(!e.detail&&e.target.matches("button"))select(e.target,e.shiftKey);};
  function manual(){
    adjusted=true;
    note(emphasis?"已调整高亮时段。终点不包含在内。":selected()?"切点已手动调整。终点对应剪后保留的第一帧。":"请先选中要剪掉的字词。");
    update();
  }
  first.oninput=()=>{left=Math.min(first.valueAsNumber,right-1);manual();};
  last.oninput=()=>{right=Math.max(last.valueAsNumber,left+1);manual();};
  const wave=find(".ep-wave"),canvas=find("canvas");
  const at=e=>{
    const r=wave.getBoundingClientRect();
    return Math.max(start,Math.min(end-1,start+Math.floor(len*(e.clientX-r.left)/r.width)));
  };
  let down=null;
  wave.onpointerdown=e=>{
    if(e.button!==0)return;
    wave.setPointerCapture(e.pointerId);down=at(e);
    left=down;right=left+1;manual();
  };
  wave.onpointermove=e=>{
    if(down===null||!wave.hasPointerCapture(e.pointerId))return;
    left=Math.min(down,at(e));right=Math.max(down,at(e))+1;manual();
  };
  wave.onlostpointercapture=()=>{down=null;};
  function draw(){
    const w=canvas.width=canvas.clientWidth*2,h=canvas.height=canvas.clientHeight*2;
    const ctx=canvas.getContext("2d");
    ctx.fillStyle="#b8cead";ctx.fillRect(0,h/2,w,2);
    const max=Math.max(1,...peaks);
    ctx.fillStyle="#386348";
    peaks.forEach((n,i)=>{
      const v=Math.max(2,Math.sqrt(n/max)*(h-16));
      ctx.fillRect(i*w/len,(h-v)/2,Math.max(1,w/len-2),v);
    });
  }
  const resize=new ResizeObserver(draw);
  resize.observe(canvas);
  const hear=async b=>{
    const was=playing?.button;
    stop();
    if(b===was||!samples)return;
    ac??=new AudioContext();
    await ac.resume();
    if(signal.aborted||playing)return;
    const buffer=ac.createBuffer(2,samples.length/2,48000);
    for(let channel=0;channel<2;channel++){
      const floats=buffer.getChannelData(channel);
      for(let i=0;i<floats.length;i++)floats[i]=samples[2*i+channel]/32768;
    }
    const segments=b.dataset.hear==="join"?[[start,left],[right,end]]:b.dataset.hear==="cut"?[[left,right]]:[[start,end]];
    const origin=ac.currentTime+.03;
    const sources=[];
    let duration=0;
    for(const [a,z] of segments){
      if(z<=a)continue;
      const src=ac.createBufferSource();src.buffer=buffer;src.connect(ac.destination);
      src.start(origin+duration/30,(a-start)/30,(z-a)/30);
      sources.push(src);duration+=z-a;
    }
    playing={button:b,sources};
    b.textContent="Ⅱ 停止";b.setAttribute("aria-pressed","true");
    const marker=find(".ep-wave i");
    const tick=()=>{
      let n=Math.max(0,Math.floor((ac.currentTime-origin)*30));
      if(n>=duration)return stop();
      for(const [a,z] of segments){
        if(n<z-a){n+=a;break;}
        n-=z-a;
      }
      marker.hidden=false;marker.style.left=100*(n-start)/len+"%";
      const w=words.find(w=>w.start<=n&&n<w.end);
      for(const x of buttons)x.classList.toggle("ep-current",!!w&&w.from<+x.dataset.to&&w.to>+x.dataset.from);
      timer=requestAnimationFrame(tick);
    };
    tick();
  };
  for(const b of all("[data-hear]")){
    b.dataset.label=b.textContent;
    b.onclick=()=>hear(b).catch(()=>note("试听失败，请检查浏览器声音权限。",true));
  }
  async function load(alignWords){
    loading=true;align.disabled=true;update();
    if(alignWords)note("正在本机识别字词，关闭面板可取消。");
    try{
      const resp=await fetch(url,{method:"POST",signal,headers:{...headers,"Content-Type":"application/json"},
        body:JSON.stringify({revision,line,language,audio:!alignWords,align:alignWords})});
      const data=await resp.json();
      if(!resp.ok)throw Error(data.error||"无法读取主轨声音");
      if(signal.aborted)return;
      peaks=data.levels;draw();
      if(data.pcm){
        const raw=atob(data.pcm);
        const bytes=new Uint8Array(raw.length);
        for(let i=0;i<raw.length;i++)bytes[i]=raw.charCodeAt(i);
        samples=new Int16Array(bytes.buffer);
      }
      const audible=peaks.some(n=>n>0);
      if(alignWords){
        words=data.words;
        if(words.length){
          find("#ep-help").textContent="下划线表示有时间码。拖选文字或用 Shift 扩选，试听时跟随原声高亮。";
          if(selected()&&!adjusted)match();else note("识别出 "+words.length+" 个时间区间，点选带下划线的字词定位。");
        }else note(data.note||"没有可靠的时间码，请拖选波形。",true);
      }else if(!audible)note("此句主轨没有声音，可手动调整帧范围。");
      else if(!data.available)note("未配置本机字词识别，可按波形和试听调整切点。");
      else note("可先定位字词，或在波形上拖选。时间码的最后两位是帧。");
      align.disabled=!data.available||!audible||!!words.length;
      if(words.length)align.textContent="已定位 "+words.length+" 处";
    }catch(e){
      if(!signal.aborted){note(e.message,true);align.disabled=!samples;}
    }finally{loading=false;if(!signal.aborted)update();}
  }
  const close=()=>{
    if(signal.aborted)return;
    ctrl.abort();stop();resize.disconnect();ac?.close();box.close();box.remove();done();
  };
  align.onclick=()=>load(true);
  find("#ep-back").onclick=find(".ed-close").onclick=close;
  box.oncancel=e=>{e.preventDefault();close();};
  box.onkeydown=e=>{
    e.stopPropagation();
    if(e.code==="Space"&&!e.target.matches("button")){
      e.preventDefault();(playing?.button||find('[data-hear="cut"]')).click();
    }
  };
  box.onpointerdown=box.oninput=box.onchange=e=>e.stopPropagation();
  find("#ep-review").onclick=async()=>{
    stop();
    const op={op:"cut_words",line,from,to,start:left,end:right,ripple};
    const summary="剪掉第 "+line+" 句的「"+selected()+"」"+(rest()?"，保留「"+rest()+"」":"，移除本句字幕");
    find("#ep-review").disabled=true;
    try{await review(op,summary);close();}
    catch(e){note(e.message,true);update();}
  };
  box.showModal();load(false);
  return {close,pause:stop};
};
