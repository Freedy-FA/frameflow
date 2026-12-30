"use strict";

// The microphone belongs to this single take. Only an explicitly accepted
// recording goes to the local Rust service. Discarding revokes the blob URL.
class FrameflowVoice {
  constructor({dialog,limit,start,time,seconds,tick,stop,close,save}){
    this.limit=limit;
    this.first=start;
    this.tick=tick;
    this.time=time;
    this.onStop=stop;
    this.onClose=close;
    this.generation=0;
    const box=this.box=document.createElement("dialog");
    box.id="ed-voice";
    box.setAttribute("aria-label","录制旁白");
    box.innerHTML=`<header class="ed-row"><h3>录制旁白</h3><small>从 ${time(start)} 开始 · 最长 ${seconds(limit)} 秒</small><output></output></header>
      <p role="status"></p><audio controls hidden></audio>
      <div class="ed-row"><button type="button" class="ed-go" data-rec="start">开始录音</button>
      <button type="button" data-rec="stop" hidden>停止录音</button>
      <button type="button" class="ed-go" data-rec="save" hidden>加入音轨</button>
      <button type="button" data-rec="close">取消</button></div>`;
    const control=k=>box.querySelector('[data-rec="'+k+'"]');
    this.startBtn=control("start");
    this.saveBtn=control("save");
    this.stopBtn=control("stop");
    this.cancel=control("close");
    this.preview=box.querySelector("audio");
    this.clock=box.querySelector("output");
    this.note=box.querySelector("p");
    this.note.textContent="点击开始后请求麦克风权限。画面将静音播放，录音可先试听。点击「加入音轨」才会存到本机工程。";
    this.startBtn.onclick=()=>this.record();
    this.stopBtn.onclick=()=>this.stop();
    this.cancel.onclick=()=>this.close();
    box.oncancel=e=>{e.preventDefault();this.close();};
    this.saveBtn.onclick=async()=>{
      if(!this.blob||this.saving)return;
      this.preview.pause();
      this.saving=this.startBtn.disabled=this.saveBtn.disabled=this.cancel.disabled=true;
      this.note.textContent="正在保存本机旁白…";
      try{
        await save(this.blob);
        this.saving=false;
        this.close();
      }catch(e){
        this.saving=this.startBtn.disabled=this.saveBtn.disabled=this.cancel.disabled=false;
        this.note.textContent=e.message;
      }
    };
    dialog.append(box);
    box.showModal();
  }
  reset(){
    this.preview.pause();
    this.preview.hidden=true;
    if(this.url)URL.revokeObjectURL(this.url);
    this.preview.removeAttribute("src");
    this.url=this.blob=null;
    this.saveBtn.hidden=true;
  }
  release(){
    cancelAnimationFrame(this.animation);
    clearTimeout(this.timeout);
    this.stream?.getTracks().forEach(t=>t.stop());
    this.stream=null;
  }
  close(){
    if(this.saving||!this.box.isConnected)return;
    this.generation++;
    if(this.recorder?.state==="recording")this.recorder.stop();
    this.release();
    this.onStop();
    this.reset();
    this.box.close();this.box.remove();
    this.onClose();
  }
  stop(){
    if(this.recorder?.state==="recording"){
      this.recorder.stop();
      this.release();
      this.onStop();
      this.stopBtn.disabled=true;
      this.note.textContent="正在准备试听…";
    }else if(this.pending){
      this.generation++;
      this.pending=this.startBtn.disabled=this.saveBtn.disabled=false;
      this.note.textContent="已取消录音。";
    }
  }
  async record(){
    if(!navigator.mediaDevices?.getUserMedia||!window.MediaRecorder){
      this.note.textContent="该浏览器无法录音。请用本机浏览器打开工作台，或导入录好的音频。";
      return;
    }
    const gen=++this.generation;
    const current=()=>gen===this.generation&&this.box.isConnected;
    this.preview.pause();
    this.pending=this.startBtn.disabled=this.saveBtn.disabled=true;
    this.note.textContent="正在等待麦克风权限…";
    try{
      const stream=await navigator.mediaDevices.getUserMedia({audio:true,video:false});
      if(!current()||document.hidden){stream.getTracks().forEach(t=>t.stop());return;}
      this.stream=stream;
      const mimeType=["audio/webm;codecs=opus","audio/ogg;codecs=opus","audio/mp4"].find(m=>MediaRecorder.isTypeSupported(m));
      if(!mimeType)throw Error("format");
      const recorder=this.recorder=new MediaRecorder(stream,{mimeType,audioBitsPerSecond:128000});
      const chunks=[];
      let failed=false;
      recorder.ondataavailable=e=>{if(current()&&e.data.size)chunks.push(e.data);};
      recorder.onerror=()=>{failed=true;if(current())this.stop();};
      recorder.onstop=()=>{
        if(!current())return;
        this.release();
        this.onStop();
        this.stopBtn.hidden=true;
        this.startBtn.hidden=this.startBtn.disabled=this.saveBtn.disabled=false;
        this.startBtn.textContent="重新录制";
        if(failed||!chunks.length){
          this.note.textContent="录音未完成，请检查麦克风后重试。";
          return;
        }
        this.blob=new Blob(chunks,{type:recorder.mimeType});
        this.preview.src=this.url=URL.createObjectURL(this.blob);
        this.preview.hidden=this.saveBtn.hidden=false;
        this.note.textContent="麦克风已关闭。试听后可重录或加入音轨，超出选区的声音会被裁短。";
      };
      this.reset();
      recorder.start(500);
      this.pending=false;
      const from=performance.now();
      this.timeout=setTimeout(()=>this.stop(),this.limit*1000/30);
      this.startBtn.hidden=true;
      this.stopBtn.hidden=this.stopBtn.disabled=false;
      const draw=()=>{
        if(!current()||recorder.state!=="recording")return;
        const n=Math.floor((performance.now()-from)*30/1000);
        if(n>=this.limit){this.stop();return;}
        this.clock.textContent="● "+this.time(n);
        this.note.textContent=this.tick(this.first+n)||"录音中 · 原片已静音";
        this.animation=requestAnimationFrame(draw);
      };
      draw();
    }catch(e){
      if(!current())return;
      this.release();
      this.onStop();
      this.pending=this.startBtn.disabled=this.saveBtn.disabled=false;
      this.note.textContent=e.name==="NotAllowedError"?"未获麦克风权限。允许录音后可重试，或导入音频。":"无法启动录音，请检查麦克风和浏览器。";
    }
  }
}
