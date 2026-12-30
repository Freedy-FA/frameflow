"use strict";

// Fast monitor for the local, server-validated timeline. Native media elements
// own decoding. Keep them alive across ticks, seek only on cuts or actual drift.
// The FFmpeg monitor remains the reference for transitions, text and mixing.
class FrameflowMonitor {
  constructor({stage,asset,url,musicUrl,error}) {
    this.stage=stage;
    this.asset=asset;
    this.url=url;
    this.musicUrl=musicUrl;
    this.error=error;
    this.raw=stage.querySelector("#ed-raw,.ed-raw");
    this.pip=stage.querySelector("#ed-pip,.ed-pip");
    this.letters=stage.querySelector("#ed-letters,.ed-letters");
    this.sources=new Map();
    this.music=new Map();
    this.nodes=new Map();
    this.abort=new AbortController();
    this.duck=1;
    this.warned=false;
  }

  static camera(c,at) {
    if(!c.motion||c.frames<2)return {zoom:c.zoom,x:c.x,y:c.y};
    let from=c,to=c.motion,a=0,b=c.frames-1;
    for(const k of c.keys||[]){
      if(k.at>at){b=k.at;to=k.camera;break;}
      a=k.at;from=k.camera;
    }
    const f=Math.max(0,Math.min(1,(at-a)/(b-a)));
    const val=k=>from[k]+(to[k]-from[k])*f;
    return {zoom:val("zoom"),x:val("x"),y:val("y")};
  }

  static pose(layer,local){
    const a=layer.animation;
    const resting={x:0,y:0,alpha:1};
    if(!a)return resting;
    const last=(a.span??layer.frames)-1,at=local+(a.offset||0);
    const enter=Math.min(a.enter_frames,Math.floor(last/2));
    const exit=Math.min(a.exit_frames,Math.floor(last/2));
    const entering=at<enter;
    const fx=entering?a.enter:a.exit;
    if(!fx||fx==="none"||(!entering&&last-at>=exit))return resting;
    const alpha=entering?at/enter:(last-at)/exit;
    const distance=12*(1-alpha)**2;
    return {x:fx==="left"?-distance:fx==="right"?distance:0,
      y:fx==="top"?-distance:fx==="bottom"?distance:0,alpha};
  }

  async musicSource(id){
    const response=await fetch(this.musicUrl(id),{headers:{"X-Frameflow":"studio"},signal:this.abort.signal});
    if(!response.ok)throw Error("音频不可用");
    const blob=await response.blob();
    this.abort.signal.throwIfAborted();
    return URL.createObjectURL(blob);
  }
  warn(){
    if(!this.warned&&!this.abort.signal.aborted){
      this.warned=true;
      this.error("浏览器无法实时解码部分素材，请切换到「精确合成」播放。");
    }
  }
  release(rec){
    const el=rec.el;
    rec.gain?.disconnect();
    rec.input?.disconnect();
    rec.meter?.disconnect();
    el.pause?.();
    el.removeAttribute("src");
    el.load?.();
    el.remove();
    rec.detached=true;
  }
  stop(){
    this.sources.forEach(r=>r.el.pause?.());
    this.live=false;
  }
  close(){
    this.abort.abort();
    this.sources.forEach(r=>this.release(r));
    this.music.forEach(p=>p.then(u=>URL.revokeObjectURL(u)).catch(()=>{}));
    this.music.clear();
    this.ctx?.close().catch(()=>{});
  }
  start(){
    this.warned=false;
    if(!this.ctx&&window.AudioContext){
      try{this.ctx=new AudioContext();}catch{this.ctx=null;}
    }
    this.ctx?.resume().catch(()=>this.warn());
  }
  get(slot,media,parent){
    const id=media.material||media.task||media.music;
    let rec=this.sources.get(slot);
    if(rec&&rec.id!==id){this.release(rec);rec=null;}
    if(!rec){
      const visual=!!parent;
      const tag=visual?(this.asset(media).frames==null?"img":"video"):"audio";
      const el=document.createElement(tag);
      rec={el,id,slot};
      el.onerror=()=>{if(!rec.detached)this.warn();};
      if(tag!=="img"){
        el.muted=true;
        el.playsInline=true;
        el.preload="auto";
      }
      if(media.music){
        const p=this.music.get(id)||this.musicSource(id);
        this.music.set(id,p);
        p.then(u=>{if(!rec.detached){el.src=u;this.sync(rec,true);}}).catch(()=>{
          if(this.music.get(id)===p)this.music.delete(id);
          this.warn();
        });
      }else el.src=this.url(media);
      this.sources.set(slot,rec);
    }
    if(parent&&rec.el.parentElement!==parent)parent.replaceChildren(rec.el);
    this.alive.add(slot);
    return rec;
  }
  sound(rec,amount){
    const el=rec.el;
    el.muted=this.muted||amount<=0;
    if(el.muted)return;
    if(this.ctx&&!rec.gain){
      try{
        rec.input=this.ctx.createMediaElementSource(el);
        rec.gain=this.ctx.createGain();
        rec.meter=this.ctx.createAnalyser();
        rec.meter.fftSize=512;
        rec.samples=new Float32Array(rec.meter.fftSize);
        rec.input.connect(rec.gain).connect(rec.meter).connect(this.ctx.destination);
      }catch{this.warn();}
    }
    if(rec.gain)rec.gain.gain.setTargetAtTime(amount,this.ctx.currentTime,.008);
    else el.volume=Math.min(1,amount);
  }
  sync(rec,force=false){
    const {el,offset,rate,running,amount,repeat}=rec;
    if(el.tagName==="IMG"||!el.src)return;
    el.loop=!!repeat;
    const pos=repeat&&Number.isFinite(el.duration)&&el.duration>0?offset%el.duration:offset;
    if(Math.abs(el.playbackRate-rate)>.001)el.playbackRate=rate;
    if(force||Math.abs(el.currentTime-pos)>(running?.09*rate+.02:.001)){
      try{el.currentTime=pos;}catch{/* Metadata is still loading. */}
    }
    if(!running||!this.live){
      el.pause();
      return;
    }
    this.sound(rec,amount);
    if(el.paused&&!el.ended&&!rec.pending){
      rec.pending=el.play().catch(e=>{
        if(!rec.detached&&e.name!=="AbortError")this.warn();
      }).finally(()=>rec.pending=null);
    }
  }
  place(slot,media,parent,frames,rate,amount,repeat=false,frozen=false){
    const r=this.get(slot,media,parent),now=frames/30;
    const discontinuity=frozen?r.offset!==now||r.running:!this.live||!r.running||Math.abs(now-r.offset)>Math.max(.15,rate*.1);
    Object.assign(r,{offset:now,rate,amount,repeat,running:this.live&&!frozen});
    this.sync(r,discontinuity);
    return r;
  }
  node(i,kind,active){
    let el=this.nodes.get(i);
    const parent=kind==="overlay"?this.pip:this.letters;
    if(!el||el.parentElement!==parent){
      el?.remove();
      el=document.createElement(kind==="overlay"?"div":"span");
      el.dataset.stageLayer=i;
      this.nodes.set(i,el);
      parent.append(el);
    }
    active.add(i);
    return el;
  }
  shot(box,c,at,ratio,frozen){
    if(!box.querySelector(".ed-face"))box.innerHTML='<canvas width="240" height="135" hidden></canvas><div class="ed-face"></div>';
    const a=this.asset(c.media),cam=FrameflowMonitor.camera(c,at),face=box.lastElementChild,bed=box.firstElementChild;
    const fade=Math.min(1,c.fade_in?at/c.fade_in:1,c.fade_out?(c.frames-at)/c.fade_out:1);
    const source=a.width/a.height/ratio;
    const full=!c.fit||c.fit==="cover";
    face.style.width=(full?100:100*Math.min(1,source))+"%";
    face.style.height=(full?100:100*Math.min(1,1/source))+"%";
    face.style.transform=c.mirror?"scaleX(-1)":"";
    const main=this.place(frozen?"previous":"video",c.media,face,c.in_frame+at*c.speed/100,c.speed/100,
      frozen||c.mix||!a.has_audio?0:fade*c.volume/100,false,frozen);
    const anchor=(c.mirror?100-cam.x:cam.x)+"% "+cam.y+"%";
    const g=c.grade;
    const preset={vivid:"contrast(1.1) saturate(1.18)",soft:"contrast(.93) saturate(.82) brightness(1.025)",mono:"grayscale(1)"}[c.look]||"";
    const correction=g?" brightness("+(100+g.brightness)+"%) contrast("+(100+g.contrast)+"%) saturate("+(100+g.saturation)+"%)":"";
    Object.assign(main.el.style,{objectPosition:anchor,transformOrigin:anchor,transform:"scale("+cam.zoom/100+")",filter:(preset+correction).trim()});
    box.style.opacity=fade;
    bed.hidden=c.fit!=="blur"||Math.abs(source-1)<.001;
    if(!bed.hidden){
      const el=main.el;
      const paint=()=>{
        if(bed.hidden||!el.isConnected||!(el.videoWidth||el.naturalWidth))return;
        const w=el.videoWidth||el.naturalWidth,h=el.videoHeight||el.naturalHeight;
        const sw=Math.min(w,h*ratio),sh=Math.min(h,w/ratio);
        bed.getContext("2d").drawImage(el,(w-sw)/2,(h-sh)/2,sw,sh,0,0,bed.width,bed.height);
      };
      el.onload=el.onseeked=el.onloadeddata=paint;
      bed.style.transform=c.mirror?"scale(-1.15,1.15)":"scale(1.15)";
      bed.style.filter="blur(calc(var(--unit) * 28)) brightness(.75) "+main.el.style.filter;
      paint();
    }
    return {main,fade};
  }
  transition(now,previous,at,ratio){
    const n=Math.min(now.transition_frames,Math.floor(now.frames/2));
    const entry=this.raw;
    Object.assign(entry.style,{transform:"",clipPath:"",filter:"",background:"#000"});
    if(!previous||now.transition==="cut"||at>=n){
      this.outgoing?.remove();this.outgoing=null;
      return;
    }
    if(!this.outgoing){
      this.outgoing=document.createElement("div");
      this.outgoing.className="ed-pass";
      entry.before(this.outgoing);
    }
    const exit=this.outgoing,t=at/n;
    this.shot(exit,previous,previous.frames-1,ratio,true);
    const a=Number(entry.style.opacity),b=Number(exit.style.opacity);
    Object.assign(exit.style,{transform:"",filter:""});
    switch(now.transition){
      case "wipe":entry.style.clipPath=`inset(0 0 0 ${(1-t)*100}%)`;break;
      case "slide":
        exit.style.transform=`translateX(${-t*100}%)`;
        entry.style.transform=`translateX(${(1-t)*100}%)`;break;
      case "smooth_up":{
        const k=t*t*(3-2*t);
        exit.style.transform=`translateY(${-k*100}%)`;
        entry.style.transform=`translateY(${(1-k)*100}%)`;break;
      }
      case "circle":entry.style.clipPath=`circle(${71*t}% at 50% 50%)`;break;
      case "fade_white":case "fade_black":
        this.raw.parentElement.style.background=now.transition==="fade_white"?"white":"black";
        exit.style.opacity=b*Math.max(0,1-2*t);
        entry.style.opacity=a*Math.max(0,2*t-1);break;
      case "pixelize":{
        const k=Math.sin(Math.PI*t);
        entry.style.filter=exit.style.filter=`blur(${k*7}px)`;
        entry.style.opacity=a*t;break;
      }
      default:entry.style.opacity=a*t;
    }
  }
  draw(t,head,line,live,selected){
    this.live=live;
    this.alive=new Set();
    let at=head,now,previous;
    for(const c of t.clips){if(at<c.frames){now=c;break;}at-=c.frames;previous=c;}
    const activeNodes=new Set();
    this.stage.style.background="black";
    if(now){
      const ratio=t.aspect==="landscape"?16/9:t.aspect==="vertical"?9/16:1;
      const {main,fade}=this.shot(this.raw,now,at,ratio,false);
      this.transition(now,previous,at,ratio);
      const gain=fade*now.volume/100;
      const voice=now.mix&&now.volume&&live?
        this.place("mix",now.mix.source||{task:now.mix.task},null,now.mix.in_frame+at*now.speed/100,now.speed/100,gain):main;
      if(live){
        let high=false;
        const sources=[voice];
        t.layers.forEach((l,i)=>{
          if(!l.hidden&&l.content.voice&&head>=l.start&&head<l.start+l.frames)sources.push(this.sources.get("sound-"+i));
        });
        for(const rec of sources){
          if(rec?.meter&&rec.amount>0){
            rec.meter.getFloatTimeDomainData(rec.samples);
            high=rec.samples.some(n=>Math.abs(n)>.04);
            if(high)break;
          }
        }
        this.duck=high?.32:Math.min(1,this.duck+.055);
      }
    }else if(!this.raw.querySelector("span")){
      this.outgoing?.remove();this.outgoing=null;
      this.raw.removeAttribute("style");this.raw.innerHTML="<span>添加素材开始剪辑</span>";
    }

    const style=t.caption_style;
    if(line&&!style.hidden){
      const wide=t.aspect==="landscape",size=style.size||(t.aspect==="vertical"?62:52);
      const width=Math.min(wide?40:26,Math.floor(((wide?1920:1080)-150)*2/size));
      const cs=Array.from(line.text.trim().replace(/\s+/g," "));
      let active=line.words?.find(w=>w.start<=head&&head<w.end);
      if(active&&Array.from(line.text).length!==cs.length){
        const raw=Array.from(line.text);
        const index=n=>Array.from(raw.slice(0,n).join("").trimStart().replace(/\s+/gu," ")).length;
        let {from,to}=active;
        while(from<to&&/\s/u.test(raw[from]))from++;
        while(to>from&&/\s/u.test(raw[to-1]))to--;
        active={from:index(from),to:index(to)};
      }
      let start=active?Math.floor(active.from/width)*width:
        Math.floor((head-line.start)*Math.ceil(cs.length/width)/(line.end-line.start))*width;
      if(active&&active.to>start+width)start=active.from;
      const el=this.node(-1,"caption",activeNodes);
      el.removeAttribute("data-stage-layer");
      el.className="ed-sub ed-sub-"+style.preset;
      el.style.fontSize="calc(var(--unit) * "+size+")";
      el.style.bottom=style.bottom+"%";
      const text=cs.slice(start,start+width).join("");
      const range=active?[active.from-start,active.to-start].join("-"):"";
      if(el.textContent!==text||el.dataset.focus!==range){
        el.dataset.focus=range;
        if(active){
          const focus=document.createElement("span");
          focus.className="ed-word";
          focus.textContent=cs.slice(active.from,Math.min(start+width,active.to)).join("");
          el.replaceChildren(cs.slice(start,active.from).join(""),focus,cs.slice(active.to,start+width).join(""));
        }else el.textContent=text;
      }
    }
    t.layers.forEach((l,i)=>{
      if(l.hidden||head<l.start||head>=l.start+l.frames)return;
      const c=l.content,local=head-l.start;
      if(c.kind==="sound"){
        if(!live||!c.volume||this.muted)return;
        const tail=c.fade_out??c.fade;
        const fade=Math.min(1,c.fade?local/c.fade:1,tail?(l.frames-local)/tail:1);
        this.place("sound-"+i,c.media,null,c.in_frame+local,1,c.volume/100*fade*(c.duck?this.duck:1),c.repeat);
        return;
      }
      const box=this.node(i,c.kind,activeNodes);
      const pose=FrameflowMonitor.pose(l,local);
      box.style.opacity=pose.alpha*(c.kind==="overlay"?c.opacity/100:1);
      box.classList.toggle("ed-transparent",pose.alpha===0);
      // Keep the drag coordinates relative to the resting position.
      box.style.marginLeft=pose.x+"%";
      box.style.marginTop="calc(var(--unit) * "+pose.y*(t.aspect==="vertical"?19.2:10.8)+")";
      box.classList.toggle("ed-picked",selected===i);
      box.classList.toggle("ed-locked",l.locked);
      box.style.zIndex=i+1;
      if(c.kind==="text"){
        box.dataset.plate=c.plate||"plain";
        Object.assign(box.style,{left:c.x+"%",top:c.y+"%",fontSize:"calc(var(--unit) * "+c.size+")",color:c.plate==="sun"?"#1c2316":c.yellow?"#ffe560":"white"});
        if(box.textContent!==c.text)box.textContent=c.text;
      }else{
        const a=this.asset(c.media);
        const ratio=t.aspect==="landscape"?16/9:t.aspect==="vertical"?9/16:1;
        const w=c.cover?100:Math.min(c.width,100*a.width/a.height/ratio),h=c.cover?100:w*ratio*a.height/a.width;
        Object.assign(box.style,{width:w+"%",height:h+"%",top:(100-h)*c.y/100+"%",left:(100-w)*c.x/100+"%"});
        const pic=this.place("pip-"+i,c.media,box,c.in_frame+local,1,0);
        pic.el.style.objectPosition=c.cover?c.x+"% "+c.y+"%":"50% 50%";
        box.classList.toggle("ed-cover",!!c.cover);
      }
    });
    for(const [i,el] of this.nodes)if(!activeNodes.has(i)){el.remove();this.nodes.delete(i);}
    for(const [slot,r] of this.sources)if(!this.alive.has(slot)){this.release(r);this.sources.delete(slot);}
  }
}
