/* Frameflow Ink. Deterministic frame-addressable drawing for the editor and encoder.
   A frame is a function of the storyboard, integer clock and measured speech envelope. */
"use strict";
globalThis.FrameflowInk=(()=>{
  const pi=Math.PI,tau=2*pi,{sin,cos,abs,max,min,pow,sqrt}=Math;
  const clamp=x=>max(0,min(1,x)), mix=(a,b,u)=>a+(b-a)*u;
  const tween=(a,b,t)=>{const f=clamp((t-a)/(b-a));return f*f*(3-2*f)};
  const hash=i=>{let n=sin(431*i+47.4)*90001;return n-Math.floor(n)};
  const arc=(t,a,b)=>sin(pi*clamp((t-a)/(b-a)));
  const palette={
    B1:["#fffefa","#212629","#ffffff","#ffb72e","#ed6045","#9ed6ca","#efeee6"],
    B2:["#ffefd6","#162e43","#fffdf4","#ffcc38","#fa6046","#47ba9b","#b8e7ee"],
    B3:["#0a171b","#99f5cc","#133537","#ffe16a","#ff845b","#3fd9cb","#193637"],
    B4:["#0b1119","#d7dde8","#17202a","#f6d191","#fa4d33","#7c9eab","#213447"],
    B5:["#f6f0df","#1b2235","#fffcf3","#ffc83e","#ef5547","#4c9ed6","#ebe2c9"],
    B6:["#ffe360","#14162c","#fffdf5","#55e6db","#fa5341","#577bff","#f79bd1"],
    B7:["#243767","#fffcdb","#313268","#ffcf53","#ff7368","#60d4ad","#554688"],
    B8:["#172331","#ffda88","#243042","#ffc45c","#ed7941","#64978e","#563e3e"],
    B9:["#fefefc","#172634","#ffffff","#ffc53e","#f05843","#3daba2","#e6f3e7"],
    B10:["#653d4b","#392539","#fff1cb","#ffd082","#f37858","#89b2ae","#d49877"],
    B11:["#192036","#f8e4bd","#25233a","#e9ba64","#d85749","#558494","#373a50"],
    B12:["#ffd396","#142d35","#fff2d0","#ffc45c","#ed5947","#367f76","#ee9668"],
    B13:["#f6e5bd","#473123","#fff6d8","#e5b044","#ae3d30","#70968c","#e6cd99"],
    B14:["#f6c273","#233432","#fff2d0","#ffd644","#ec5f39","#397363","#d2935c"],
    B15:["#f7ebd3","#292e40","#fffbed","#fac643","#ef5b41","#409d7d","#96ccca"]
  };
  function draw(canvas,setup,frame){
    const {shot:q,style:S,index=0,frames,actor="plain",language="zh",mouth=[]}=setup;
    const portrait=canvas.width<canvas.height,W=portrait?540:960,H=portrait?960:540;
    const low=S==="B7", plane=low?(draw.pixel??=document.createElement("canvas")):canvas;
    if(low){plane.width=W/3;plane.height=H/3}
    const c=plane.getContext("2d",{alpha:false});
    c.setTransform(plane.width/W,0,0,plane.height/H,0,0);
    c.lineCap="round";c.lineJoin="round";c.globalAlpha=1;c.shadowBlur=0;
    const [bg,ink,skin,gold,red,teal,soft]=palette[S]||palette.B1;
    const dark=["B3","B4","B7","B8","B11"].includes(S);
    const f=low?Math.floor(frame/3)*3:frame;
    const t=f/30,u=clamp(f/max(1,frames-1)),beat=q.beat/100;
    const move=tween(0.02,0.96,u), change=tween(beat-.14,beat+.05,u),after=tween(beat,.98,u);
    const hit=arc(u,beat-.025,beat+.17),build=tween(.02,beat,u),sway=sin(t*3+index);
    const ground=portrait?674:399, center=W/2, lang=language==="en";
    const save=(x,y,scale,a,fn,ys=scale)=>{c.save();c.translate(x,y);c.rotate(a);c.scale(scale,ys);fn();c.restore()};
    function paint(fill,stroke,width=3){if(fill){c.fillStyle=fill;c.fill()}if(stroke){c.strokeStyle=stroke;c.lineWidth=width;c.stroke()}}
    function rect(x,y,w,h,fill,stroke=null,lw=3,r=0){c.beginPath();c.roundRect(x,y,w,h,r);paint(fill,stroke,lw)}
    function oval(x,y,rx,ry,fill,stroke=null,lw=3){c.beginPath();c.ellipse(x,y,max(.01,rx),max(.01,ry),0,0,tau);paint(fill,stroke,lw)}
    function line(points,col=ink,width=4,fill=null,close=false){
      c.beginPath();c.moveTo(...points[0]);
      for(const p of points.slice(1)){if(p.length===4)c.quadraticCurveTo(...p);else if(p.length===6)c.bezierCurveTo(...p);else c.lineTo(...p)}
      if(close)c.closePath();paint(fill,col,width)
    }
    function poly(points,color,edge=null,w=3){line(points,edge,w,color,true)}
    function text(str,x,y,size,color=ink,width=W,align="center"){
      c.fillStyle=color;c.textAlign=align;c.textBaseline="middle";
      c.font='bold '+size+'px "Microsoft YaHei","Noto Sans CJK SC",Arial,sans-serif';
      c.fillText(str,x,y,width)
    }
    function gradient(top,bottom,h=H){
      const g=c.createLinearGradient(0,0,0,h);g.addColorStop(0,top);g.addColorStop(1,bottom);return g
    }
    function alpha(v,fn){c.save();c.globalAlpha*=clamp(v);fn();c.restore()}
    function ray(x,y,r,n,color=gold,len=15){
      for(let i=0;i<n;i++){const a=i*tau/n;line([[x+r*cos(a),y+r*sin(a)],[x+(r+len)*cos(a),y+(r+len)*sin(a)]],color,3)}
    }
    function pine(x,y,h,col){
      rect(x-2,y-h*.64,4,h*.64,col);
      for(let i=0;i<3;i++){
        const b=h*(.16+i*.05),a=y-h+i*h*.21;
        poly([[x,a],[x-b,a+h*.47],[x+b,a+h*.47]],col)
      }
    }
    function nightSky(){
      for(let i=0;i<48;i++)alpha(.5+.4*sin(i+2*t),()=>oval(W*hash(i),ground*hash(70+i),1+i%3,1+i%3,skin===bg?gold:"#fff7cb"))
    }
    function depth(){
      const dusk=q.scene==="night" || S==="B4" || S==="B14" && index%2;
      const sky=dusk?"#101d34":low?"#2e315d":bg;
      rect(0,0,W,ground+2,gradient(sky,dusk?"#536378":soft,ground));
      if(dusk||low)nightSky();
      const x=W*.69-18*move;
      oval(x,H*.275,portrait?78:59,portrait?78:59,dusk?"#e7e1cd":gold);
      if(dusk)oval(x+18,H*.275-10,portrait?73:53,portrait?73:53,"#27384e");
      for(let j=0;j<3;j++){
        const color=dusk?["#36485a","#233143","#121f2b"][j]:low?["#78619c","#50487d","#2e3455"][j]:["#c58977","#6b897c","#36655e"][j];
        const shift=move*(20+48*j),base=ground-97+35*j;
        const points=[[-10,H]];
        for(let k=-1;k<=14;k++)points.push([k*101-shift,base-hash(k+15*j)*(j===0?138:66)]);
        poly([...points,[W+30,H]],color);
        if(j>0 && q.scene!=="desert")for(let k=0;k<26;k++)pine(k*58-shift,base+4,32+hash(k*41+j)*90,color)
      }
      rect(0,ground,W,H-ground,dusk?"#0c1725":low?"#201e4d":"#284941");
      if(low){
        for(let j=0;j<6;j++)for(let i=-2;i<W/49+3;i++){
          const x=i*49-((move*150)%49)+(j%2)*24,y=ground+j*23;
          rect(x,y,47,21,j===0?"#59c78a":"#3b325a");rect(x,y,47,5,j===0?"#ffdd76":"#765277");
        }
      } else for(let i=0;i<60;i++)rect(hash(i*2)*W,ground+hash(i*5)*(H-ground),4+hash(i)*18,2,"#ffffff16")
    }
    function room(){
      rect(0,0,W,H,gradient(S==="B10"?"#533448":bg,soft));
      const wx=W*.55,wy=H*.13,ww=W*.35,wh=ground*.62;
      rect(wx,wy,ww,wh,gradient("#223358","#b58a85",ground),ink,6,4);
      for(let i=0;i<15;i++)oval(wx+10+hash(i)*(.9*ww),wy+7+hash(i*4)*(.8*wh),2,2,"#fffac8");
      oval(wx+.72*ww,wy+.22*wh,22,22,"#ffe2ac");
      line([[wx+ww*.5,wy],[wx+ww*.5,wy+wh]],ink,5);line([[wx,wy+wh*.48],[wx+ww,wy+wh*.48]],ink,5);
      rect(wx-13,wy+wh,ww+26,12,ink);
      rect(0,ground,W,H-ground,"#ad7558");line([[0,ground],[W,ground]],ink,4);
      let lx=W*.12;
      line([[lx,ground],[lx,ground-230]],ink,6);
      poly([[lx-37,ground-209],[lx+37,ground-209],[lx+126,ground],[lx-135,ground]],"#ffe49e55");
      poly([[lx-22,ground-258],[lx+22,ground-258],[lx+40,ground-206],[lx-40,ground-206]],gold,ink)
    }
    function classical(){
      if(S==="B13"){
        for(let i=0;i<11;i++)alpha(.13,()=>line([[0,ground*.12+28*i],[250,ground*.3+35*i,390,40+33*i],[600,45+30*i,W,135+24*i]],ink,1.4));
        alpha(.24,()=>poly([[0,0],[W*.38,H*.04],[W*.3,H*.24],[W*.54,H*.37],[W*.28,H*.54],[W*.27,H],[0,H]],teal));
        save(W*.82,H*.21,1,-.18,()=>{oval(0,0,46,46,null,red,3);oval(0,0,38,38,null,red,2);text("X"+(index+1),0,1,29,red)});
      }else{
        rect(0,0,W,H,gradient(bg,soft));oval(W*.54,ground*.53,155,155,"#e68d42");
        for(let x of [W*.028,W*.93]){
          rect(x,ground-341,37,341,bg,ink,3);for(let k=0;k<3;k++)rect(x+6+k*11,ground-328,3,312,ink);
          for(let y of [ground,ground-341])rect(x-11,y-8,59,15,bg,ink,2);
        }
        for(let i=0;i<W/44;i++)line([[44*i,H-22],[44*i,H-47],[44*i+32,H-47],[44*i+32,H-30],[44*i+12,H-30],[44*i+12,H-38],[44*i+20,H-38]],gold,3)
      }
      rect(0,ground,W,7,ink)
    }
    function street(){
      const shop=S==="B15"||q.scene==="shop";
      rect(0,0,W,H,gradient(soft,bg,ground));
      for(let i=-1;i<15;i++){
        const x=i*96-30*move,h=80+hash(i+22)*190;
        alpha(.25,()=>{rect(x,ground-h,92,h,teal);for(let j=1;j<4;j++)for(let a=0;a<3;a++)rect(x+10+26*a,ground-h+21*j,13,12,skin)})
      }
      if(shop){
        rect(.085*W,ground-313,W*.83,313,"#fff3cf",ink,4,5);
        for(let i=0;i<12;i++)rect(.07*W+i*W*.86/12,ground-315,W*.86/12+1,60,i%2?red:skin,ink,2,[3,3,15,15]);
        if(S==="B15")for(let j=0;j<4;j++){let h=(22+j*22)*tween(j*.1,.76+j*.055,u);rect(W*.68+j*W*.043,ground-11-h,.031*W,h,j===3?red:teal,ink,2,3)}
      }
      rect(0,ground,W,H-ground,bg);line([[0,ground],[W,ground]],ink,4)
    }
    function sky(){
      if(q.scene==="night"){rect(0,0,W,H,"#27415a");nightSky();oval(W*.7,H*.23,48,48,"#ffdc8e")}
      else if(q.scene==="sea"){
        rect(0,0,W,H,gradient("#9ad6ea","#ffdfae",ground));oval(W*.68,H*.27,64,64,gold);
        rect(0,ground-137,W,169,"#329aaf");
        for(let i=0;i<34;i++)rect((hash(i)*W+36*t)%W,ground-135+hash(51+i)*120,20+hash(i)*80,3,"#d5f9f0");
        rect(0,ground,W,H-ground,"#f1cf91")
      }else{
        if(S==="B2"||q.scene==="rain"){
          rect(0,0,W,H,gradient(q.scene==="rain"?"#92a8b5":soft,bg,ground));
          for(let i=0;i<4;i++){
            const x=(.12+.25*i)*W-24*move,y=H*(.17+i%2*.09);
            for(const [dx,dy,r] of [[-31,0,23],[0,-12,34],[34,1,20]])oval(x+dx,y+dy,r,r,"#ffffffcf")
          }
          for(let i=0;i<5;i++)oval(W*i/4,ground+29,190,82+22*sin(i),i%2?"#71b59a":"#bcd9a3");
          rect(0,ground,W,H-ground,"#ffd994")
        }else{
          if(S==="B5"||S==="B6")for(let i=4;i<W;i+=19)for(let j=2;j<H;j+=19)oval(i,j,1,1,"#12203519");
          if(S==="B5"){rect(portrait?178:443,ground-(portrait?422:325),portrait?329:421,portrait?268:261,"#fffefa",ink,4,12)}
          if(S==="B11"){
            rect(0,0,center,H,"#553248");rect(center,0,center,H,"#193e51");
            poly([[W*.25,0],[W*.75,0],[W*.92,ground],[W*.08,ground]],"#ffedb51f")
          }
          if(S==="B3"){
            c.shadowBlur=8;c.shadowColor=teal;
            for(let i=0;i<W;i+=42)rect(i,0,.7,H,"#83eab31d");
            for(let i=0;i<H;i+=42)rect(0,i,W,.7,"#83eab31d");
            rect(20,23,W-40,H-46,null,teal,2,16);
            text("CH "+String(index+1).padStart(2,"0"),44,55,18,teal,112,"left");
            c.shadowBlur=0
          }
          if(S==="B1")rect(W*.14,ground,W*.72,2,ink,null,0,1);
        }
      }
    }
    function scenery(){
      rect(0,0,W,H,bg);
      if(["B4","B7","B12","B14"].includes(S))depth();
      else if(S==="B8"||S==="B13")classical();
      else if(S==="B10")room();
      else if(S==="B15"||S==="B6")street();
      else if(["B3","B5","B11"].includes(S))sky();
      else if(q.scene==="room")room();
      else if(["forest","desert"].includes(q.scene))depth();
      else if(q.scene==="temple")classical();
      else if(["city","shop"].includes(q.scene))street();
      else sky();
      if(S==="B4"){
        poly([[0,H*.14],[0,H*.3],[W*.83,ground-30],[W*.81,ground-230]],"#ffebbb28");
        if(hit>.4)alpha((hit-.4)*.45,()=>rect(0,0,W,H,"#d6e3ff"))
      }
      if(S==="B14"){
        rect(34,42,146,48,"#192e2e",null,0,5);text(lang?"DAY "+(index+1):"第 "+(index+1)+" 天",107,66,25,skin);
        for(let j=0;j<6;j++)rect(36+24*j,97,20,7,j<6-index%6?gold:ink)
      }
    }
    function finale(){
      if(q.scene==="rain"||S==="B4")for(let i=0;i<91;i++){
        const x=(hash(i+90)*W+2*W-75*t)%W,y=(hash(i+42)*H+t*(318+hash(i)*150))%H;
        line([[x,y],[x-5,y+15]],"#d4f5ff99",1.5)
      }
      if(S==="B12"||S==="B14"){
        for(let i=0;i<7;i++)pine(i*212-195*move-22,H+20,(H-ground)*(1.1+hash(i)*.5),"#152f2b");
        if(S==="B14")save(W*.85,ground+10,1,0,()=>prop("fire"))
      }
      if(S==="B3"){
        for(let y=0;y<H;y+=3)rect(0,y,W,.8,"#06131268");
        rect(0,(t*62)%H,W,12,"#e0ffeb08")
      }
      if(["B3","B4","B11","B10"].includes(S)){
        const g=c.createRadialGradient(center,H*.51,W*.15,center,H*.51,max(W,H)*.67);
        g.addColorStop(0,"#02030000");g.addColorStop(1,"#02090dba");rect(0,0,W,H,g)
      }
      if(S==="B8"||S==="B13"||S==="B15")for(let i=0;i<590;i++)rect(W*hash(i),H*hash(i+34),2,1,"#2e261921")
    }
    const rim=dark?"#181f2a":ink;
    // User drawings are normalized point lists. No SVG, CSS or code is evaluated.
    function custom(progress=1){
      let tip=[0,0];
      const strokes=q.drawing||[];
      for(const [j,s] of strokes.entries()){
        const frac=clamp(progress*strokes.length-j);
        if(!frac)break;
        const points=s.points.map(([x,y])=>[(x-50)*.8,(y-50)*.8]);
        const at=frac*(points.length-1),end=Math.floor(at);
        const visible=points.slice(0,end+1);
        if(end+1<points.length)visible.push(points[end].map((v,i)=>mix(v,points[end+1][i],at-end)));
        line(visible,s.color,.8*s.width,frac===1?s.fill:null,!!s.fill&&frac===1);
        tip=visible.at(-1)
      }
      return tip
    }
    function prop(kind){
      const r=rim, paper="#fff9e9";
      switch(kind){
        case "none":break;
        case "custom":custom();break;
        case "idea":
          if(change>.2)ray(0,-8,36+3*sway,10,gold,7+hit*13);
          oval(0,-8,25,26,gold,r,3.7);line([[-9,-11],[0,2],[9,-11]],r,3);
          rect(-11,12,22,14,teal,r,3,4);line([[-8,18],[8,18]],r,2);rect(-6,27,12,4,r);break;
        case "clock":
          oval(-20,-23,12,9,red,r);oval(20,-23,12,9,red,r);line([[-19,23],[-23,32]],r);line([[19,23],[23,32]],r);
          oval(0,1,28,28,paper,r,4);
          for(let i=0;i<12;i++)oval(cos(tau*i/12)*22,1+sin(tau*i/12)*22,1.7,1.7,r);
          line([[cos(t*2.6)*18,1+sin(t*2.6)*18],[0,1],[-8,-7]],r,3);oval(0,1,3,3,red);break;
        case "phone":
          rect(-18,-34,36,68,r,r,3,6);rect(-14,-27,28,51,paper,null,1,2);oval(0,29,2,2,skin);
          for(let i=0;i<3;i++)rect(-10+(i%2)*4,-20+13*i,16,9,i%2?teal:gold,null,1,3);
          oval(16,-29,10,10,red,paper,2);text(String(1+Math.floor(8*move)),16,-29,12,paper);break;
        case "book":
          for(const d of [-1,1])save(0,0,d,0,()=>{
            poly([[0,-18],[35,-24],[35,23],[0,27]],teal,r);
            line([[0,22],[14,14,32,17],[32,-24],[16,-28,0,-18]],r,2,paper,true);
            for(let j=0;j<4;j++)line([[7,j*7-13],[15,j*7-17,26,j*7-16]],"#74756f",1.5);
          },1);break;
        case "coin":
          oval(0,0,30,30,"#d99020",r,3);oval(-2,-3,27,27,gold,r,3);oval(-2,-3,20,20,null,"#d6861f",2);
          text(lang?"$":"¥",-2,-2,29,"#764014");break;
        case "ball":
          oval(0,0,29,29,red,r,3);line([[-29,0],[29,0]],r,2);
          line([[-13,-25],[6,-5,6,5,-13,25]],r,2);line([[13,-25],[-6,-5,-6,5,13,25]],r,2);break;
        case "box":
          rect(-32,-20,64,49,"#e0a751",r,3,2);rect(-5,-20,10,48,"#ffdd88");
          for(const d of [-1,1])save(d*32,-20,d,change*d*(q.action==="open"?1.96:0),()=>rect(-31,-5,31,8,gold,r,2),1);
          line([[14,19],[25,19]],r,2);break;
        case "plant":{
          const h=q.action==="grow"?(.1+.9*tween(.14,.86,u)):1;
          save(0,10,h,.06*sway,()=>{
            line([[0,0],[0,-46]],"#317052",4);
            line([[0,-8],[-23,-8,-27,-27],[-4,-29,0,-8]],r,2,teal);
            line([[1,-16],[24,-13,27,-35],[7,-36,1,-16]],r,2,teal);
            for(let k=0;k<6;k++)oval(12*cos(k*pi/3),-48+12*sin(k*pi/3),9,9,red,r,1.8);
            oval(0,-48,8,8,gold,r,2)
          });
          poly([[-21,9],[21,9],[15,33],[-15,33]],"#de8961",r);rect(-24,5,48,8,"#f9b274",r,2,2);break
        }
        case "rain":
          line([[-29,4],[-50,0,-39,-25,-21,-22],[-16,-43,17,-41,20,-22],[43,-28,51,3,26,5]],r,3,"#9fcfe3",true);
          for(let i=0;i<4;i++){const y=(i*7+t*45)%22;line([[-19+13*i,11+y],[-23+13*i,18+y]],teal,3)}break;
        case "umbrella":
          line([[0,-32],[0,27],[0,42,12,37,12,29]],r,4);
          save(0,-5,q.action==="open"?.09+.91*change:1,0,()=>{
            line([[-45,4],[-34,-48,32,-48,45,4],[31,-4,22,4],[10,-4,0,4],[-13,-4,-22,4],[-32,-3,-45,4]],r,3,red,true);
            line([[-22,3],[-16,-30,0,-34],[17,-31,22,3]],r,2)
          },1);break;
        case "star":
          poly(Array.from({length:10},(_,i)=>[(i%2?15:34)*sin(i*pi/5),-(i%2?15:34)*cos(i*pi/5)]),gold,r);break;
        case "heart":
          line([[0,30],[-68,-11,-21,-46,0,-19],[21,-46,68,-11,0,30]],r,3,red,true);break;
        case "rocket":
          poly([[-13,14],[-28,30],[-16,0],[16,0],[28,30],[13,14]],red,r);
          poly([[-9,18],[0,38+8*sin(26*t)],[9,18]],gold,r,2);
          line([[-13,20],[-24,-10,-2,-39,0,-39],[3,-39,24,-10,13,20]],r,3,paper,true);
          poly([[-11,-24],[0,-39],[11,-24]],red,r,2);oval(0,-4,8,8,teal,r,2);break;
        case "chart":
          rect(-38,-30,76,60,paper,r,3,5);
          for(let k=0;k<4;k++){const h=(10+8*k)*(.4+.6*build);rect(-29+16*k,22-h,11,h,k===3?red:teal,r,1.4,2)}
          line([[-27,0],[-12,-9],[1,-5],[26,-24]],r,2);break;
        case "screen":
          rect(-34,-26,68,46,r,r,3,4);rect(-29,-21,58,35,"#395565");
          for(let i=0;i<4;i++)rect(-22+4*(i%2),-15+i*6,17+9*sin(i+u*4),2.5,i%2?gold:"#97e8d4");
          rect(-41,20,82,7,"#c4cace",r,2,3);break;
        case "cup":
          oval(21,1,13,12,null,r,5);rect(-23,-16,45,43,teal,r,3,[3,3,14,14]);oval(0,-16,22,5,"#854829",r,2);
          for(let i=-1;i<2;i++)line([[i*10,-25],[9*sway+i*10,-33,i*10,-40]],ink,2);break;
        case "key":
          line([[-15,0],[32,0],[32,12]],r,10);line([[-15,0],[32,0],[32,12]],gold,6);
          oval(-19,0,17,17,gold,r);oval(-19,0,6,6,paper,r,2);line([[19,0],[19,11]],gold,5);break;
        case "door":
          rect(-27,-44,54,87,"#334251",r,3);
          save(-24,0,q.action==="open"?max(.1,1-.9*change):1,0,()=>{
            rect(0,-42,47,85,"#d89c56",r,3);oval(36,4,4,4,gold,r,2)
          },1);break;
        case "paper":
          poly([[-35,-29],[41,-7],[-32,24],[-16,-4]],paper,r,3);
          poly([[-16,-4],[41,-7],[-12,10],[-15,19]],teal,r,2);break;
        case "sun":ray(0,0,26+2*sway,12,gold,10);oval(0,0,21,21,gold,r);break;
        case "moon":line([[9,-31],[-5,-10,3,14,30,14],[-12,62,-60,-18,9,-31]],r,3,gold,true);break;
        case "fire":
          line([[0,31],[-17,30,-31,16,-21,-10],[-9,4,-9,-24,-11,-41+6*sway],[11,-27,5,-20,17,-10],[36,5,22,30,0,31]],r,2,red,true);
          oval(1,14,10,14+4*sin(t*9),gold);break;
        case "flag":
          line([[-19,-38],[-19,35]],r,5);poly([[-17,-37],[32,-30+5*sway],[17,-17],[32,-2],[-17,-6]],red,r,3);break;
        case "battery":
          rect(-34,-17,63,34,paper,r,3,5);rect(30,-8,6,16,r);
          for(let j=0;j<4;j++)rect(-29+j*14,-11,11,22,j<1+3*change?teal:"#e3dac9");break;
        case "bag":
          oval(0,-23,11,12,null,r,4);rect(-25,-29,50,61,teal,r,3,12);rect(-18,3,36,21,gold,r,2,5);
          line([[-14,9],[14,9]],r,2);break;
        case "apple":
          line([[0,-19],[0,-29,6,-35]],r,4);oval(-10,-29,10,5,teal,r,2);
          line([[0,-16],[-34,-32,-38,23,-11,28],[2,23,10,28],[36,14,33,-31,0,-16]],r,3,red,true);break;
        case "water":
          line([[0,-35],[-12,-15,-42,17,-10,29],[19,40,35,11,18,-9],[0,-35]],r,3,"#66cbe0",true);
          line([[-11,4],[-14,11,-7,17]],paper,4);break;
        case "letter":
          rect(-36,-21,72,45,paper,r,3,4);line([[-33,-20],[0,5],[33,-20]],r,2);oval(0,4,7,7,red);break;
        case "gear":
          save(0,0,1,t,()=>{ray(0,0,22,12,ink,8);oval(0,0,23,23,teal,r,3);oval(0,0,10,10,skin,r)});break;
        case "mountain":
          poly([[-42,24],[-10,-34],[5,-9],[16,-24],[43,24]],teal,r);
          poly([[-22,-12],[-10,-34],[2,-13],[-7,-17],[-11,-12],[-16,-17]],paper,r,1.5);break;
      }
    }
    // Solve two equal rigid links. The bend sign picks the elbow/knee side.
    function joint(a,b,l,bend){
      const dx=b[0]-a[0],dy=b[1]-a[1],d=max(.01,Math.hypot(dx,dy)),h=sqrt(max(0,l*l-d*d/4))*bend;
      return [(a[0]+b[0])*.5-dy/d*h,(a[1]+b[1])*.5+dx/d*h]
    }
    function limb(a,b,l,bend,col,w){
      const mid=joint(a,b,l,bend);
      line([a,mid,b],col,w)
    }
    function face(x,y,tilt,look,kind,other=false){
      save(x,y,S==="B6"?1+.18*hit:1,tilt,()=>{
        const open=mouth[frame]||0, blink=sin(2.9*t+1.3*index)>.985;
        oval(0,0,47,46,skin,ink,5);
        const accent=other?teal:red;
        if(kind==="scarf"){
          line([[-10,40],[-32-4*sway,66,-55,56+5*sway],[-43,50],[-47,43],[-26,49,-17,33]],rim,2,accent,true);
          line([[-24,38],[2,51,23,37]],rim,14);line([[-24,38],[2,51,23,37]],accent,10)
        }
        if(kind==="cap"){
          line([[-46,-16],[-30,-69,33,-65,46,-16]],ink,4,accent,true);rect(-48,-22,108,10,gold,ink,3,4)
        }else if(kind==="crown"){
          poly([[-30,-35],[-38,-65],[-13,-50],[0,-73],[14,-50],[36,-66],[30,-35]],gold,rim)
        }else if(kind==="leaf"){
          for(const d of [-1,1])for(let i=0;i<5;i++)save(d*(44-i*7),-8-i*10,1,d*.75,()=>oval(0,0,6,12,gold,rim,1.6))
        }else{
          for(let j=0;j<3;j++)line([[-9+7*j,-45],[-14+10*j,-54,-19+j*15,-57-2*(j%2)]],ink,3.5)
        }
        const drowsy=q.action==="sleep"&&change>.5;
        const happy=["cheer","wave"].includes(q.action)||q.action==="catch"&&after>.15;
        for(const d of [-1,1]){
          const ex=10*look+d*15,ey=-3;
          if(kind==="glasses")oval(ex,ey,14,13,null,ink,3);
          if(blink||drowsy)line([[ex-5,ey],[ex,ey+4,ex+5,ey]],ink,3);
          else if(happy)line([[ex-5,ey],[ex,ey-10,ex+5,ey]],ink,3);
          else oval(ex+2*look,ey,3.7,S==="B6"?10:7,ink);
          if(q.action==="think"||S==="B11"||S==="B4")line([[ex-6,-16+3*d],[ex+6,-16-2*d]],ink,2.7);
          if(happy)oval(ex+d*8,10,5,2.5,accent)
        }
        if(kind==="glasses")line([[10*look-2,-4],[10*look+2,-4]],ink,3);
        if(open&&!other&&!drowsy)oval(10*look,18,5+open,3*open,ink);
        else if(drowsy||q.action==="fall"||q.action==="hide")oval(10*look,17,5,4,null,ink,2.5);
        else if(S==="B13"||q.action==="think")line([[10*look-6,17],[10*look+6,16]],ink,3);
        else line([[10*look-10,15],[10*look,22+(happy?7:0),10*look+9,14]],ink,3);
      })
    }
    function character(x,y,a,other=false){
      save(x,y,1,0,()=>{
        const running=a==="run"||a==="walk", stride=(a==="run"?1.35:.95),cycle=t*(a==="run"?12:7);
        const hop=a==="jump"?arc(u,max(.01,beat-.27),min(.99,beat+.27)):0;
        const throwPose=a==="throw", fall=a==="fall"?change:0;
        const crouch=a==="hide"?change*.75:a==="jump"?arc(u,beat-.39,beat-.22):0;
        const bob=(running?-7*abs(cos(cycle)):2*sway)-hop*(portrait?82:64)+31*crouch;
        const lean=running?15:a==="think"?5:a==="push"?20*change:a==="pull"?-18*change:throwPose?-15*(1-build)+14*change:0;
        const hip=[0,-75+bob],shoulder=[lean,-143+bob+14*crouch];
        const width=S==="B1"?5.6:8;
        const tilt=a==="think"?-.21+.17*change:a==="sleep"?.37*change:a==="shake"?.2*sin(14*t):.025*sway;
        const head=[lean*1.42+(a==="shake"?8*sin(t*15):0),shoulder[1]-51];
        const look=a==="shake"?sin(t*10):S==="B5"?.3:1;
        let left=[-38,-78+bob],right=[43,-85+bob];
        if(running){
          left=[-20+54*sin(cycle),-107+bob];right=[22-54*sin(cycle),-110+bob];
        }else if(a==="think"){left=[22,-93+bob];right=[29,-153+bob]}
        else if(a==="wave"){right=[69+18*sin(t*10),-218+bob+7*cos(t*10)]}
        else if(a==="cheer"||a==="jump"){right=[71,-197+bob-17*hit];left=[-71,-197+bob-17*hit]}
        else if(a==="sleep"){left=[5,-108+bob];right=[-5,-105+bob]}
        else if(a==="read"){left=[21,-105+bob];right=[78,-105+bob]}
        else if(a==="hide"){right=[43,-180+bob];left=[-39,-181+bob]}
        else if(a==="fall"){left=[-82,-165+bob];right=[82,-165+bob]}
        else if(a==="throw"){right=[mix(-67,87,change),mix(-183,-151,change)-42*sin(pi*change)]}
        else if(a==="catch"){right=[86-16*hit,-127+8*hit];left=[53,-100]}
        else if(a==="push"||a==="pull"){right=[a==="push"?68+33*change:87-40*change,-109+bob];left=[right[0]-10,-90+bob]}
        else if(a==="lift"||a==="open"||a==="pay"){right=[68+19*change,-69-(a==="lift"?105:44)*change+bob];left=[24,-92+bob]}
        else if(a==="tap"){right=[64+32*arc(u,beat-.19,beat+.19),-137+bob]}
        else if(a==="draw"){right=[70+24*sin(t*5),-135+13*cos(t*6)]}
        else if(a==="point"||a==="talk"||a==="grow"||a==="fly"){
          right=[76+14*change,-115-42*change+6*sway];left=[-45,-104+13*sway]
        }
        if(a==="sleep")for(let j=0;j<3;j++){
          const phase=(t*.55+j/3)%1;
          alpha(1-phase,()=>text("Z",49+phase*45,-232-phase*63,12+phase*14))
        }
        const feet=[];
        for(let d of [-1,1]){
          const step=sin(cycle)*stride*d;
          feet.push([d*(running?5:27)+(running?38*step:0),-4-(running?max(0,cos(cycle)*d)*22:0)-hop*(d===1?59:88)])
        }
        const cx=right[0],cy=right[1];
        save(0,0,1,-1.15*fall,()=>{
          feet.forEach((foot,j)=>{
            limb(hip,foot,43,-1,ink,width);
            line([[foot[0]-3,foot[1]],[foot[0]+12,foot[1]]],ink,width+2)
          });
          if(S==="B8")poly([[shoulder[0]-6,shoulder[1]],[-72-6*sway,-38],[-8,-54]],red,ink,2);
          line([hip,shoulder],ink,width+1);
          if(["B2","B5","B6","B13","B15"].includes(S))poly([[lean-13,shoulder[1]+4],[lean+13,shoulder[1]+4],[15,hip[1]+1],[-14,hip[1]+1]],other?red:teal,ink,4);
          limb(shoulder,left,46,1,ink,width);
          face(...head,tilt,look,other?"cap":actor,other);
          limb(shoulder,right,48,-1,ink,width);
          for(const p of [left,right])oval(...p,6,6,skin,ink,3);
          if(a==="point")line([[cx,cy],[cx+13,cy-6]],ink,4);
          if(a==="draw")line([[cx-4,cy+10],[cx+13,cy-24]],gold,6)
        });
        if(!other)drawObject(a,cx,cy)
      })
    }
    function drawObject(a,hx,hy){
      if(q.prop==="none")return;
      let x=157,y=-149+4*sway,rot=0,scale=1.28;
      if(a==="think"){x=117+7*sway;y=-246-8*sway;scale=.12+1.13*build+.16*hit}
      if(a==="throw"){
        // Wind up with the hand. The projectile is independent after release.
          const rel=clamp((u-beat-.05)/(1-beat-.05));
        x=hx+12;y=hy-21;scale=.83;
        if(rel>0){x=99+117*rel;y=-172+147*rel-259*rel*(1-rel);rot=rel*tau*1.3}
      }
      if(a==="catch"){const r=1-build;x=hx+19+153*r;y=hy-17-16*r-301*r*(1-r);rot=-tau*r;scale=.89}
      if(a==="tap"){x=126+9*hit;y=-138;scale=.94-.09*hit}
      if(a==="push"||a==="pull"){x=hx+44;y=hy+9;scale=1.35}
      if(a==="lift"||a==="open"||a==="pay"){
        x=hx+16+(a==="pay"?after*85:0);y=hy-27-(a==="pay"?22*sin(pi*after):0);scale=1
      }
      if(a==="read"){x=50;y=hy-7;scale=1.05;rot=-.14}
      if(a==="grow"){x=145;y=-50;scale=1.48}
      if(a==="fly"){x=hx+8+after*88;y=hy-37-after*(portrait?218:116);rot=q.prop==="paper"?-.56:after*.34}
      if(a==="jump"||a==="run"||a==="walk"){x=(portrait?197:266)-move*(portrait?139:185);y=a==="jump"?-23:-43;scale=a==="jump"?.7:1.13}
      if(a==="draw")scale*=.05+.95*move;
      if(a==="sleep"){x=138;y=-213}
      if(S==="B5"&&["talk","point","think"].includes(a)){x=portrait?166:216;y=portrait?-218:-155;scale=1.7}
      if(S==="B3"){
        const dx=hx+mix(0,x-hx,build),dy=hy+mix(0,y-hy,build);
        line([[hx,hy],[dx,hy],[dx,dy]],teal,2);
        oval(dx,dy,4,4,gold);
        for(const d of [-1,1])for(const j of [-1,1])line([[x+44*d,y+54*j],[x+54*d,y+54*j],[x+54*d,y+44*j]],teal,2)
      }
      if(q.action==="think"&&u<beat)text("?",57,-261,34,ink);
      if(["tap","catch","pay","cheer","jump"].includes(a)&&hit)alpha(hit,()=>ray(x,y,50*scale,8,gold,18*hit));
      save(x,y,scale,rot,()=>prop(q.prop));
      if(q.label)text(q.label,x,y+56*scale,19,ink,148)
    }

    // The B9 line queue is measured in design units and advances a single nib.
    // Each stroke keeps the previous ink. A separate selection phase follows.
    function board(){
      rect(0,0,W,H,bg);
      const strokes=[];
      function path(p,color=ink,w=4){
        let len=0;
        for(let j=1;j<p.length;j++)len+=Math.hypot(p[j][0]-p[j-1][0],p[j][1]-p[j-1][1]);
        strokes.push({p,color,w,len});
      }
      const ring=(x,y,r,color=ink,w=4)=>path(Array.from({length:61},(_,i)=>[x+r*sin(i*pi/30),y-r*cos(i*pi/30)]),color,w);
      const arrow=(x,y,dx,dy)=>{
        const a=Math.atan2(dy,dx);
        path([[x,y],[x+dx,y+dy]],red,5);
        path([[x+dx-21*cos(a-.55),y+dy-21*sin(a-.55)],[x+dx,y+dy],[x+dx-21*cos(a+.55),y+dy-21*sin(a+.55)]],red,5);
      };
      const k=portrait?1.12:1.36, travel=tween(.78,.93,u);
      save(center,portrait?H*.52:H*.48,k,0,()=>{
        const ax=portrait?-103:-177,ay=portrait?-47:1,bx=portrait?70:140,by=portrait?75:0;
        ring(ax,ay-59,35);path([[ax,ay-24],[ax,ay+45]]);
        path([[ax-31,ay+95],[ax,ay+45],[ax+26,ay+95]]);
        path([[ax-33,ay+25],[ax,ay-12],[ax+38,ay-(q.action==="think"?33:5)]]);
        ring(ax+2,ay-61,1.9);ring(ax+19,ay-61,1.9);
        path([[ax+3,ay-49],[ax+11,ay-46],[ax+18,ay-51]],ink,3);
        const end=bx-64;
        arrow(ax+55,ay-10,end-ax-55,by-ay+10);
        const a=q.action;
        if(["throw","fly","jump","catch"].includes(a)){
          const curve=Array.from({length:21},(_,i)=>[ax+38+(bx-ax-38)*i/20,ay-39-100*sin(pi*i/20)+(by-ay)*i/20]);
          path(curve,teal,2.5)
        }
        // A single moving pen traces a silhouette before a colour fill.
        const side=["book","phone","box","screen","door","battery","chart","letter"].includes(q.prop);
        if(side)path([[bx-46,by-46],[bx+46,by-46],[bx+46,by+46],[bx-46,by+46],[bx-46,by-46]],ink,3);
        else ring(bx,by,54,ink,3);
        const length=strokes.reduce((s,v)=>s+v.len,0);
        const progress=tween(0,.64,u),cursor=length*progress;
        let pos=0,tip=null;
        for(const {p,color,w,len} of strokes){
          const fraction=clamp((cursor-pos)/len);
          if(fraction>0){
            let left=len*fraction, pts=[p[0]];
            for(let j=1;j<p.length;j++){
              const [x,y]=p[j-1],[xx,yy]=p[j],d=Math.hypot(xx-x,yy-y);
              if(left>=d){pts.push(p[j]);left-=d}
              else {const w=left/max(.001,d);pts.push([mix(x,xx,w),mix(y,yy,w)]);break}
            }
            line(pts,color,w);tip=pts[pts.length-1]
          }
          pos+=len
        }
        if(progress>=1){
          const reveal=tween(.64,.76,u);
          const px=bx+travel*(portrait?22:51),py=by-travel*(portrait?50:40);
          if(travel)rect(bx-58,by-58,116,116,bg);
          save(px,py,1+travel*.25,0,()=>{
            if(q.prop==="custom"){
              const [nx,ny]=custom(reveal);
              if(u<.76)tip=[px+nx,py+ny]
            }else{
              c.save();c.beginPath();c.rect(-60,-60,120,122*reveal);c.clip();prop(q.prop);c.restore()
            }
            if(u>.755&&u<.95){
              rect(-51,-51,102,102,null,"#2490de",1.8);
              for(const i of [-1,0,1])for(const j of [-1,0,1])if(i||j)rect(i*51-4,j*51-4,8,8,bg,"#2490de",1.4)
            }
          });
          if(u<.76){if(q.prop!=="custom")tip=[px+28*cos(u*144),py-60+120*reveal]}
          else{
            tip=null;
            if(u<.95)save(px+39,py+27,1,0,()=>poly([[0,0],[5,29],[11,20],[18,32],[23,29],[16,16],[26,15]],ink,skin,1.7))
          }
        }
        if(tip)save(...tip,1,.62,()=>{
          poly([[0,0],[-7,-21],[7,-21]],ink);
          rect(-8,-123,16,105,skin,ink,2,4);rect(-8,-36,16,13,teal,ink,2,2);rect(-8,-125,16,15,ink);
          line([[5,-62],[36,-90,56,-49],[76,19],[36,35],[0,-13],[-18,-18,-7,-38],[18,-60]],ink,3,"#ffdaa6",true);
          line([[-4,-30],[17,-51,27,-37]],ink,2.5)
        });
        const title=q.label||"";
        if(title&&u>.72){
          text(title,0,portrait?-204:-135,27,ink,portrait?330:465);
          line([[-77,portrait?-185:-117],[-77+154*tween(.74,.97,u),portrait?-185:-117]],gold,5)
        }
      })
    }

    if(S==="B9")board();
    else{
      scenery();
      if(S==="B6"&&hit>0)alpha(hit,()=>{for(let i=0;i<37;i++){
        const a=tau*i/37;line([[center+W*.9*sin(a),H*.49+H*.9*cos(a)],[center+W*(.3+hash(i)*.24)*sin(a),H*.49+H*(.28+hash(70+i)*.24)*cos(a)]],ink,1+i%3)
      }});
      const a=q.action;
      const v=portrait?1.32:1.17;
      let zoom=({push:1+.105*move,pull:1.105-.105*move,close:1.19,impact:1+.13*hit})[q.camera]||1;
      if(S==="B6")zoom+=.07*hit;
      if(!portrait && ["jump","fly","think"].includes(a))zoom=min(zoom,1.029);
      if(S==="B5")zoom=min(zoom,1.045);
      let dx=q.camera==="track"?16-32*move:0;
      const x=q.prop==="none"?0:portrait?-72:-104;
      const drift=["run","walk","jump"].includes(a)?(move-.5)*(portrait?104:190):0;
      const stageX=x+drift,stageY=(S==="B5"?34:0);
      if(q.camera==="impact")dx+=sin(56*t)*hit*6;
      if(S==="B1")dx+=hash(Math.floor(f/4))*.9;
      const lens=v*zoom;
      save(center+dx,ground,lens,0,()=>{
        if(S==="B11"){
          save(portrait?110:200,0,-.92,0,()=>character(0,0,"talk",true),.92)
        }
        oval(stageX,0,56-(a==="jump"?14*hit:0),6,dark?"#00000055":"#15252320");
        save(stageX,stageY,S==="B5"?1.22:1,0,()=>character(0,0,a));
        if(S==="B5"){
          rect(-W/2,-10,W,120,"#d7ab6c",ink,4,6);
          line([[stageX-27,-14],[stageX-27,-94]],ink,5);rect(stageX-39,-124,24,48,teal,ink,3,12);
          for(let i=0;i<4;i++)rect(stageX-34,-115+i*7,14,2,ink)
        }
      })
    }
    finale();
    if(low){
      const out=canvas.getContext("2d");out.imageSmoothingEnabled=false;out.drawImage(plane,0,0,canvas.width,canvas.height)
    }
  }
  let canvas,setup;
  function frames(batch){
    if(batch.setup){
      setup=batch.setup;canvas=document.createElement("canvas");
      canvas.width=setup.w;canvas.height=setup.h;
    }
    const result=[];
    for(let f=batch.from;f<batch.from+batch.count;f++){
      draw(canvas,setup,f);result.push(canvas.toDataURL("image/jpeg",.94).split(",")[1])
    }
    return result
  }
  return {draw,frames}
})();
