"use strict";

function trendLink(url) {
  try {
    const u=new URL(url);
    return u.protocol==="https:" && !u.username && !u.password && !u.port &&
      /^(www\.douyin\.com|(www|search)\.bilibili\.com|s\.weibo\.com|www\.(zhihu|baidu|toutiao|ithome|yicai|pearvideo)\.com|www\.acfun\.cn|view\.inews\.qq\.com|wallstreetcn\.com)$/.test(u.hostname);
  } catch { return false; }
}

function trendCredit(origin,back=false) {
  if(!origin||!trendLink(origin.url))return "";
  return `<div class="trend-credit"><span>选题来源 · ${escapeHtml(origin.platform)}　<a href="${escapeHtml(origin.url)}" rel="noreferrer" target="_blank">${escapeHtml(origin.title)} ↗</a></span>
    ${back?'<a href="#trends">返回选题</a>':""}</div>`;
}

function createTrends({studio,skills,start,measure}) {
  const root=document.querySelector("#trends"), $=q=>root.querySelector(q), esc=escapeHtml;
  const key="frameflow.trends.v1";
  const defaults={topic:"",platforms:[],keyword:"",exclude:"",kind:"",hours:0,enteredHours:0,sort:"mix",auto:true};
  const prefs={...defaults}, boards=new Map(), pending=new Set(), saved=new Map(), edits=new Map(), channels=new Map();
  const parallels=new Map();
  const icons={
    bookmark:'<path d="M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4z"/>',
    reload:'<path d="M20 11a8 8 0 1 0-2 7M20 4v7h-7"/>',
    search:'<circle cx="10" cy="10" r="6.7"/><path d="m15 15 6 6"/>',
    play:'<path d="M6 3.7 21 12 6 20.3z"/>',
    close:'<path d="m6 6 12 12M6 18 18 6"/>',
  };
  const icon=k=>`<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">${icons[k]}</svg>`;
  const colors={"抖音":"#292f34","B站":"#297298","微博":"#b54c35","知乎":"#3163ac","百度":"#5554ac","今日头条":"#b94240","腾讯新闻":"#257987","IT之家":"#b03237","华尔街见闻":"#345079","第一财经":"#926635","AcFun":"#ad4058","梨视频":"#9a621b"};
  const stamp=t=>t?shortDate(t):"尚未获取";
  const date=t=>Date.parse(t)||0;
  const within=(time,hours)=>{
    const age=Date.now()-date(time);
    return age>=0&&age<=hours*3600000;
  };
  const inTime=it=>(!prefs.hours||within(it.published,prefs.hours))&&(!prefs.enteredHours||within(it.entered_at,prefs.enteredHours));
  const compact=n=>n>=100000000?(n/1e8).toFixed(1)+"亿":n>=10000?Number((n/10000).toFixed(1))+"万":n.toLocaleString("zh-CN");
  const duration=s=>[...(s>=3600?[Math.floor(s/3600)]:[]),Math.floor(s/60)%60,s%60].map((v,i)=>i?String(v).padStart(2,"0"):v).join(":");
  const words=s=>s.toLowerCase().split(/[,，、|]/).map(t=>t.trim()).filter(Boolean);
  const clip=(s,n)=>Array.from(s).slice(0,n).join("");
  const mobile=matchMedia("(max-width:1050px)");
  let catalog, available=[], visible=[], selected, favorites=false, display=30, timer, startup;
  let searching=false, expanded=false, userPicked=false, launching=false, panelTopic="";
  const active=()=>location.hash==="#trends";
  const sources=()=>catalog.feeds.filter(b=>!prefs.platforms.length||prefs.platforms.includes(b.platform));
  const allowed=o=>o&&trendLink(o.url)&&typeof o.title==="string"&&Array.isArray(o.topics)&&date(o.as_of);
  try {
    const state=JSON.parse(localStorage.getItem(key)||"{}");
    Object.assign(prefs,filters(state.prefs));
    if(typeof state.prefs?.auto==="boolean")prefs.auto=state.prefs.auto;
    for(const [name,filter] of state.channels||[]){
      if(typeof name==="string"&&name.trim()&&name.length<=32)channels.set(name,filters(filter));
    }
    for(const item of state.saved||[])if(allowed(item)&&saved.size<300)saved.set(item.url,item);
    for(const [url,data] of state.edits||[])if(trendLink(url)&&data)edits.set(url,data);
  } catch {}
  function filters(data){
    const {auto,...values}=defaults;
    for(const k of Object.keys(values)){
      if(typeof data?.[k]===typeof values[k])values[k]=data[k];
    }
    values.platforms=Array.isArray(values.platforms)?[...new Set(values.platforms)].sort():[];
    if(!["","topic","video"].includes(values.kind))values.kind="";
    if(!["mix","shared","new","rising","views","likes"].includes(values.sort))values.sort="mix";
    if(![0,24,72,168].includes(values.hours))values.hours=0;
    if(values.hours||![3,24].includes(values.enteredHours))values.enteredHours=0;
    return values;
  }
  function persist() {
    try {
      localStorage.setItem(key,JSON.stringify({prefs,channels:[...channels],saved:[...saved.values()],edits:[...edits]}));
    } catch { showToast("浏览器存储空间不足，当前选题操作仅在此页生效。",true); }
  }
  function remember(url,patch) {
    const old=edits.get(url)||{};
    edits.delete(url);
    edits.set(url,{...old,...patch});
    if(edits.size>100)edits.delete(edits.keys().next().value);
    persist();
  }
  function layout(){
    root.innerHTML=`<header class="tr-head">
      <div><div class="eyebrow">frameflow / discover</div><h1>热点选题</h1></div>
      <div class="tr-tools">
        <a href="#workspace">返回创作</a>
        <select id="tr-channels" aria-label="切换栏目" hidden></select>
        <button class="mini-button" data-tr="lookup">${icon("search")}搜抖音作品</button>
        <button id="tr-saved" class="mini-button" aria-pressed="false"></button>
        <button id="tr-refresh" class="mini-button publish">${icon("reload")}刷新榜单</button>
      </div></header>
      <div class="tr-filters">
        <div class="tr-strip"><strong>领域</strong><div id="tr-topics" class="tr-wrap"></div></div>
        <div class="tr-strip"><strong>平台</strong><div id="tr-platforms" class="tr-wrap"></div></div>
        <div class="tr-search">
          <label>${icon("search")}<input id="tr-keyword" type="search" maxlength="200" aria-label="搜索标题、作者或分区" placeholder="搜标题、作者或分区，多个词用逗号分隔"></label>
          <input id="tr-exclude" maxlength="200" aria-label="排除词" placeholder="排除词，如 广告,抽奖">
          <select id="tr-hours" aria-label="发布或入榜时间">
            <option value="0">全部在榜与快讯</option>
            <optgroup label="本机观察到的变化"><option value="new3">近 3 小时新入榜</option><option value="new24">近 24 小时新入榜</option></optgroup>
            <optgroup label="平台提供的发布时间"><option value="24">近 24 小时发布</option><option value="72">近 3 天发布</option><option value="168">近 7 天发布</option></optgroup>
          </select>
          <div class="tr-filter-actions"><button data-tr="reset" class="text-button">清空筛选</button><button data-tr="channel" class="text-button">保存栏目</button></div>
        </div>
      </div>
      <div class="tr-state"><details id="tr-status"><summary><span id="tr-current" role="status"></span></summary><div id="tr-health"></div>
        <p>榜单每 15 分钟更新，手动刷新间隔 1 分钟。B 站热门接口不可用时读取 BiliBili-Analyzer 归档，微博取 justjavac 当日热搜归档。归档可能滞后。各平台的热度、阅读和播放量分开显示。</p></details>
        <label><input id="tr-auto" type="checkbox">本页每 15 分钟更新</label>
      </div>
      <div class="tr-columns">
        <div class="tr-deck">
          <div class="tr-toolbar">
            <div id="tr-kinds"></div>
            <select id="tr-sort" aria-label="排序方式"><option value="mix">各榜轮选</option><option value="shared">多平台优先</option><option value="new">最新发布</option><option value="rising">上升优先</option><option value="views">播放量优先</option><option value="likes">点赞优先</option></select>
          </div>
          <div id="tr-tip"></div>
          <div id="tr-list"></div>
          <button id="tr-more" data-tr="more" class="mini-button" hidden></button>
        </div>
        <aside id="tr-brief" aria-label="选题详情"></aside>
      </div>
      <dialog id="tr-dy-dialog" class="studio st-modal" aria-labelledby="tr-dy-heading">
        <div class="tr-sheet-head"><h2 id="tr-dy-heading">搜抖音作品</h2>
          <button type="button" class="mini-button" data-tr="quit-search">关闭</button></div>
        <form id="tr-dy-form"><fieldset id="tr-dy-fields">
          <select id="tr-dy-source" aria-label="作品来源">
            <option value="public">公开检索 · Exa</option>
            ${catalog.douyin_search?'<option value="official">抖音开放平台</option>':""}
            <option value="links">批量核验链接</option>
          </select>
          <input id="tr-dy-query" type="search" aria-label="抖音作品搜索词" maxlength="100" placeholder="输入作品关键词，如 VibeMotion">
          <textarea id="tr-dy-links" aria-label="待核验链接" rows="3" maxlength="8192" hidden placeholder="粘贴 1–12 条抖音作品长链接"></textarea>
          <div class="tr-dy-options">
            <select id="tr-dy-days" aria-label="抖音发布时间"><option value="1">近 1 天</option><option value="7" selected>近 7 天</option><option value="30">近 30 天</option><option value="0">不限时间</option></select>
            <select id="tr-dy-sort" aria-label="作品排序"><option value="likes">最多点赞</option><option value="latest">最新发布</option></select>
            <button class="st-main" type="submit">查询作品</button>
          </div>
          <small id="tr-dy-note"></small>
        </fieldset></form>
        <div id="tr-dy-status" role="status"></div>
        <div id="tr-dy-results"></div>
      </dialog>
      <dialog id="tr-player" class="studio st-modal" aria-label="抖音预览">
        <div class="tr-sheet-head"><strong>抖音播放器</strong><button class="mini-button" data-tr="quit-player">关闭</button></div>
        <div id="tr-player-body"></div><small>由抖音提供播放，部分作品可能限制站外观看。</small>
      </dialog>
      <dialog id="tr-mobile" class="studio st-modal" aria-label="选题详情"></dialog>
      <dialog id="tr-channel" class="studio st-modal" aria-label="保存栏目">
        <form><h2>保存为栏目</h2>
          <p>记住领域、平台、关键词、时间和排序。下次切换栏目就能看到更新的内容。</p>
          <label>栏目名称<input maxlength="32" required placeholder="例如，科技早报"></label>
          <footer><button type="button" data-tr="remove-channel" class="text-button">移除栏目</button>
            <button type="button" data-tr="cancel-channel" class="mini-button">取消</button>
            <button class="st-main" type="submit">保存</button></footer>
        </form></dialog>`;
    syncFilters();
    $("#tr-dy-form").onsubmit=searchDouyin;
    $("#tr-dy-source").onchange=lookupMode;
    $("#tr-player").onclose=()=>$("#tr-player-body").replaceChildren();
    $("#tr-channels").onchange=e=>{
      const savedFilter=channels.get(e.target.value);
      if(!savedFilter)return;
      favorites=false;
      change(savedFilter);syncFilters();fetchMissing();
    };
    $("#tr-channel form").onsubmit=e=>{
      e.preventDefault();
      const input=$("#tr-channel input"), name=input.value.trim();
      if(!name){input.focus();return;}
      const previous=currentChannel();
      if(previous!==name&&channels.has(name)&&!confirm("用当前筛选更新栏目「"+name+"」？"))return;
      if(previous&&previous!==name)channels.delete(previous);
      channels.set(name,filters(prefs));
      persist();chips();$("#tr-channel").close();
    };
    $("#tr-auto").checked=prefs.auto;
    $("#tr-mobile").onclose=()=>{expanded=false;$("#tr-mobile").replaceChildren();};
    $("#tr-keyword").oninput=e=>change({keyword:e.target.value});
    $("#tr-exclude").oninput=e=>change({exclude:e.target.value});
    $("#tr-hours").onchange=e=>{
      const v=e.target.value;
      change(v.startsWith("new")?{enteredHours:Number(v.slice(3)),hours:0}:{enteredHours:0,hours:Number(v)});
    };
    $("#tr-sort").onchange=e=>change({sort:e.target.value});
    $("#tr-auto").onchange=e=>{prefs.auto=e.target.checked;persist();schedule();};
    $("#tr-refresh").onclick=()=>{favorites=false;update(true);};
    $("#tr-saved").onclick=()=>{favorites=!favorites;userPicked=false;display=30;render();schedule();};
    render();
  }
  function syncFilters(){
    for(const field of ["keyword","exclude","sort"])$("#tr-"+field).value=String(prefs[field]);
    $("#tr-hours").value=prefs.enteredHours?"new"+prefs.enteredHours:String(prefs.hours);
  }
  function currentChannel(){
    const current=JSON.stringify(filters(prefs));
    return [...channels].find(([,filter])=>JSON.stringify(filter)===current)?.[0];
  }
  function change(patch) {
    Object.assign(prefs,patch);
    display=30;userPicked=false;
    persist();render();
    if("hours" in patch||"enteredHours" in patch)schedule();
  }
  function chips() {
    const picker=$("#tr-channels"),current=currentChannel();
    picker.hidden=!channels.size;
    picker.innerHTML='<option disabled value="">切换栏目</option>'+[...channels.keys()].map(name=>
      `<option value="${esc(name)}">${esc(name)}</option>`).join("");
    picker.value=current||"";
    $('[data-tr="channel"]').textContent=current?"管理栏目":"保存栏目";
    const row=(act,v,title,pressed)=>`<button data-tr="${act}" data-value="${esc(v)}" aria-pressed="${pressed}">${esc(title)}</button>`;
    $("#tr-topics").innerHTML=["",...catalog.topics].map(n=>row("domain",n,n||"全部",n===prefs.topic)).join("");
    $("#tr-platforms").innerHTML=["",...available].map(n=>row("platform",n,n||"全部平台",n?prefs.platforms.includes(n):!prefs.platforms.length)).join("");
    $("#tr-saved").innerHTML=icon("bookmark")+"已收藏 "+saved.size;
    $("#tr-saved").setAttribute("aria-pressed",favorites);
    $("#tr-refresh").disabled=sources().every(b=>pending.has(b.id));
  }
  function status(){
    const feeds=sources(), loaded=feeds.map(f=>boards.get(f.id)).filter(Boolean);
    const busy=feeds.filter(f=>pending.has(f.id)).length;
    const good=loaded.filter(b=>(b.items.length||isDy(b))&&!b.error).length;
    const errors=loaded.filter(b=>b.error).length;
    const last=Math.max(0,...loaded.map(b=>date(b.fetched)));
    const counts=[`${good}/${feeds.length} 个来源可用`,busy?`${busy} 个更新中`:"",errors?`${errors} 个异常`:"",last?"最近获取 "+stamp(last):""].filter(Boolean);
    $("#tr-current").textContent=counts.join(" · ")+"　来源详情";
    $("#tr-current").classList.toggle("warn",!!errors);
    $("#tr-health").innerHTML=feeds.map(f=>{
      const b=boards.get(f.id);
      const text=[pending.has(f.id)?"获取中":"",b?.error,b?.items.length?`${b.items.length} 条 · ${b.stale?"旧缓存":b.archived?"归档":b.cached?"缓存":"获取"} ${stamp(b.as_of)}`:"",
        isDy(f)?"最近 24 小时内查询，仅从本机读取":b?.items.length?(b.compared_with?"对比 "+stamp(b.compared_with):"待下次更新对比"):""].filter(Boolean).join(" · ");
      return `<div><strong>${esc(f.platform)} · ${esc(f.name)}</strong><span>${esc(text||"尚未获取")}</span></div>`;
    }).join("");
  }
  const meta=it=>[
    it.heat!=null?"热度 "+compact(it.heat):it.label,it.views!=null?"播放 "+compact(it.views):"",
    it.reads!=null?"阅读 "+compact(it.reads):"",it.likes!=null?"赞 "+compact(it.likes):"",
    it.seconds?duration(it.seconds):""
  ].filter(Boolean);
  const score=it=>it.delta>0?it.delta:0;
  function groupTopics(rows){
    parallels.clear();
    const first=new Map(),groups=[];
    for(const row of rows){
      // Only compare identical headlines. Keep numbers, signs and punctuation
      // that change the meaning. Different works can have the same title.
      const key=row.title.normalize("NFKC").toLowerCase().replace(/[\s#“”‘’「」【】]/g,"");
      if(row.video||key.length<5||favorites){groups.push(row);continue;}
      const lead=first.get(key);
      if(!lead){
        first.set(key,row);groups.push(row);continue;
      }
      const peers=parallels.get(lead.url)||[];
      if(lead.platform===row.platform||peers.some(p=>p.platform===row.platform)){
        groups.push(row);continue;
      }
      peers.push(row);
      parallels.set(lead.url,peers);
    }
    return groups;
  }
  const shared=it=>parallels.get(it.url)?.length||0;
  function collect(){
    const visited=new Set(),items=[];
    const include=words(prefs.keyword), exclude=words(prefs.exclude);
    const keep=it=>{
      if(prefs.topic&&!it.topics.includes(prefs.topic))return false;
      if(!inTime(it))return false;
      const haystack=[it.title,it.author,it.category].join(" ").toLowerCase();
      return (!include.length||include.some(w=>haystack.includes(w)||(it.verified_at&&folded(w)&&folded(haystack).includes(folded(w)))))&&!exclude.some(w=>haystack.includes(w));
    };
    for(const feed of sources()){
      const b=boards.get(feed.id);
      if(!b)continue;
      const {id,name,platform,video,as_of,archived,stale}=b;
      let pos=0;
      for(const item of b.items){
        if(visited.has(item.url)||!keep(item))continue;
        visited.add(item.url);
        items.push({...item,id,name,platform,video,as_of:item.verified_at||as_of,archived,
          stale:item.verified_at?Date.now()-date(item.verified_at)>=catalog.ttl_seconds*1000:stale,pos:pos++});
      }
    }
    // Interleave the first matching item from each board, then the second.
    // Unlike raw engagement counts this does not reward one source's scale.
    items.sort((a,b)=>a.pos-b.pos);
    const matches=groupTopics(favorites?[...saved.values()].reverse().filter(it=>keep(it)&&(!prefs.platforms.length||prefs.platforms.includes(it.platform))):items);
    const videos=matches.filter(i=>i.video).length;
    $("#tr-kinds").innerHTML=[["","全部",matches.length],["topic","话题",matches.length-videos],["video","视频",videos]].map(([k,title,n])=>
      `<button data-tr="kind" data-value="${k}" aria-pressed="${prefs.kind===k}">${title}<span>${n}</span></button>`).join("");
    visible=matches.filter(it=>!prefs.kind||it.video===(prefs.kind==="video"));
    if(prefs.sort==="new")visible.sort((a,b)=>date(b.published)-date(a.published));
    if(prefs.sort==="likes")visible.sort((a,b)=>(b.likes??-1)-(a.likes??-1)||date(b.published)-date(a.published));
    if(prefs.sort==="views")visible.sort((a,b)=>(b.views??-1)-(a.views??-1));
    if(prefs.sort==="rising")visible.sort((a,b)=>score(b)-score(a));
    if(prefs.sort==="shared")visible.sort((a,b)=>shared(b)-shared(a));
  }
  function tag(it){
    const delta=it.delta?`<b class="${it.delta>0?"up":"down"}">${it.delta>0?"↑":"↓"}${Math.abs(it.delta)}</b>`:"";
    return `<span class="tr-platform" style="--tr-color:${colors[it.platform]||"#445b48"}">${esc(it.platform)}</span>
      <span>${esc(it.name)}${it.rank?" #"+Number(it.rank):""}</span>${delta}
      ${within(it.entered_at,24)?'<b class="tr-new" title="本机首次在相邻榜单中发现 · '+esc(stamp(it.entered_at))+'">新入榜</b>':""}
      ${shared(it)?`<b class="tr-shared">${1+shared(it)} 平台</b>`:""}
      ${it.stale?'<em>旧缓存</em>':it.archived&&it.id!=="weibo"?'<em>归档</em>':""}`;
  }
  const fav=it=>`<button class="tr-fav" data-tr="pin" aria-label="${saved.has(it.url)?"取消收藏":"收藏选题"}" aria-pressed="${saved.has(it.url)}" title="${saved.has(it.url)?"取消收藏":"收藏选题"}">${icon("bookmark")}</button>`;
  function resultRow(it,i){
    return `<article data-idx="${i}" class="tr-row ${selected?.url===it.url?"selected":""}">
      <button class="tr-select" data-tr="pick" aria-pressed="${selected?.url===it.url}">
        <span class="tr-info">${tag(it)}<span class="tr-type">${it.video?icon("play")+"视频":"话题"}</span></span>
        <strong>${esc(it.title)}</strong>
        <span class="tr-meta">${esc([it.author||it.category,...meta(it),it.published?stamp(it.published)+" 发布":stamp(it.as_of)+" 在榜"].filter(Boolean).join("　"))}</span>
      </button>${fav(it)}</article>`;
  }
  // A lookup can mix freshly verified works with local matches. Neither
  // another lookup nor a board read extends a work's verification window.
  const cacheLifetime=24*3600000;
  // Mirror the server's snapshot bounds. Archive time can be much older
  // than the time the local copy was fetched.
  const boardExpiry=b=>Math.min(date(b.fetched)+cacheLifetime,
    date(b.as_of)+(b.archived?36*3600000:cacheLifetime+90000));
  function ageBoards(now){
    for(const b of boards.values()){
      if(isDy(b)||!b.items.length)continue;
      if(now>boardExpiry(b)){
        b.items=[];
        b.error||="本机榜单已过期，请刷新榜单。";
      }else if(now-date(b.fetched)>=catalog.ttl_seconds*1000)b.stale=true;
    }
    pruneVideos(now);
  }
  function mergeVideos(results,items){
    const works=new Map();
    for(const it of [...results,...items]){
      const previous=works.get(it.url);
      if(!previous||date(it.verified_at)>date(previous.verified_at))works.set(it.url,it);
    }
    return [...works.values()];
  }
  function pruneVideos(now){
    const board=boards.get("douyin_video");
    if(!board)return;
    board.items=board.items.filter(it=>date(it.verified_at)+cacheLifetime>now).slice(0,120);
    const newest=Math.max(0,...board.items.map(it=>date(it.verified_at)));
    board.fetched=board.as_of=newest?new Date(newest).toISOString():null;
    board.stale=!!board.error||board.items.some(it=>now-date(it.verified_at)>=catalog.ttl_seconds*1000);
  }
  function render() {
    if(!catalog||!$("#tr-list"))return;
    ageBoards(Date.now());
    chips();status();collect();
    const held=selected&&visible.find(row=>row.url===selected.url);
    // Keep the open form (including its FileList) while refreshed boards
    // reorder, merge, or drop an item. An explicit filter change releases it.
    const next=userPicked&&!favorites&&selected?(held||selected):(userPicked||expanded)&&held?held:visible[0];
    const changed=next?.url!==selected?.url||panelTopic!==prefs.topic;
    selected=next;
    if(!held&&changed)userPicked=false;
    const tips=[favorites?"已收藏 · 保留收藏时的榜单数据，筛选仍生效":"",prefs.hours?"只显示有明确发布时间的内容":"",prefs.sort==="shared"&&!favorites?"按相同标题出现的平台数排序，视频按原作品保留":"",prefs.sort==="rising"?"按同榜前后两次名次变化排序":"",prefs.sort==="views"?"仅有播放量的作品优先":"",prefs.sort==="new"?"无发布时间的条目排在后面":""].filter(Boolean);
    if(prefs.enteredHours)tips.push("按本机发现时间筛选。首次获取只记下榜单，下次更新后对比。");
    $("#tr-tip").textContent=tips.join(" · ");
    const more=$("#tr-more");
    more.hidden=display>=visible.length;
    more.textContent="再看 "+Math.min(30,visible.length-display)+" 条";
    const wait=sources().some(f=>pending.has(f.id));
    $("#tr-list").innerHTML=visible.slice(0,display).map(resultRow).join("")||blank(wait);
    if(!selected&&expanded)$("#tr-mobile").close();
    if(mobile.matches&&!expanded)return;
    if(changed||!here().childElementCount)detail();
    else {syncPins();refreshMetadata();relatedView();}
  }
  function blank(wait){
    if(favorites&&!saved.size)return '<div class="tr-blank">点击条目右侧的书签，把选题留到以后。</div>';
    if(wait&&!favorites)return '<div class="tr-blank">正在读取各平台内容…</div>';
    if(!favorites&&prefs.enteredHours&&sources().some(f=>boards.get(f.id)?.items.length)){
      return '<div class="tr-blank">这段时间内还没有符合条件的新入榜内容。<br><button class="mini-button" data-tr="any-time">查看全部时段</button></div>';
    }
    if(!favorites&&prefs.platforms.includes("抖音")&&prefs.kind==="video"){
      return `<div class="tr-blank">本机最近查过的作品中没有匹配项。<br>
        <button data-tr="lookup" class="mini-button">搜抖音作品</button>
        <button data-tr="kind" data-value="topic" class="mini-button">看话题榜</button></div>`;
    }
    if(!favorites&&prefs.kind==="video"&&!sources().some(f=>f.video)){
      return `<div class="tr-blank">所选平台只提供话题榜。<br>
        <button data-tr="kind" data-value="topic" class="mini-button">看话题</button>
        <button data-tr="platform" data-value="" class="mini-button">看全部平台视频</button></div>`;
    }
    const reason=!favorites&&sources().every(f=>!boards.get(f.id)?.items.length)?"暂时没有可用榜单，请展开来源详情或稍后重试。":"当前筛选没有结果。试试其他领域、平台或时间。";
    return `<div class="tr-blank">${reason}<br><button class="text-button" data-tr="reset">清空筛选</button></div>`;
  }
  function syncPins() {
    const b=here().querySelector(".tr-fav");
    if(b&&selected)b.outerHTML=fav(selected);
  }
  function toggle(it) {
    if(saved.has(it.url))saved.delete(it.url);
    else {
      if(saved.size>=300)return showToast("最多收藏 300 条，先移除不需要的选题。",true);
      saved.set(it.url,it);
    }
    persist();render();
  }
  function schedule(){
    clearTimeout(timer);
    if(!active()||document.hidden)return;
    const now=Date.now(),ttl=catalog.ttl_seconds*1000;
    let next=Infinity;
    const due=at=>{next=Math.min(next,at);};
    const boundary=at=>{if(at>=now)due(at);};
    const windowEnd=it=>{
      if(prefs.hours)boundary(date(it.published)+prefs.hours*3600000);
      if(it.entered_at)boundary(date(it.entered_at)+(prefs.enteredHours||24)*3600000);
    };
    for(const feed of sources()){
      const b=boards.get(feed.id);
      if(prefs.auto&&!pending.has(feed.id))due(date(b?.checked)+ttl);
      if(!b?.items.length)continue;
      if(isDy(feed)){
        for(const it of b.items){
          due(date(it.verified_at)+cacheLifetime);
          boundary(date(it.verified_at)+ttl);
        }
      }else{
        due(boardExpiry(b));
        if(!b.stale)due(date(b.fetched)+ttl);
      }
      for(const it of b.items)windowEnd(it);
    }
    if(favorites)for(const it of saved.values())windowEnd(it);
    if(Number.isFinite(next))timer=setTimeout(refreshVisible,Math.max(1000,next-now+250));
  }
  function refreshVisible(){
    if(!active()||document.hidden)return;
    if(prefs.auto)fetchMissing();
    else {render();schedule();}
  }
  function fetchMissing(){
    for(const f of sources()){
      if(!boards.has(f.id)||Date.now()-date(boards.get(f.id)?.checked)>=catalog.ttl_seconds*1000)request(f);
    }
    render();schedule();
  }
  async function request(feed,refresh=false){
    if(pending.has(feed.id))return;
    pending.add(feed.id);
    const before=boards.get(feed.id);
    try{
      const [board]=await studio("trends",{feeds:[feed.id],refresh});
      if(!board||!Array.isArray(board.items))throw Error("榜单响应格式异常");
      board.items=board.items.filter(it=>trendLink(it.url));
      // A lookup can finish while a local board read is in flight. Replay
      // only those new rows, so a refresh can still remove older records.
      const current=boards.get(feed.id);
      if(isDy(feed)&&current&&current!==before){
        const added=current.items.filter(it=>!before?.items.includes(it));
        board.items=mergeVideos(added,board.items);
      }
      boards.set(feed.id,board);
    } catch(error){
      const old=boards.get(feed.id);
      boards.set(feed.id,{...feed,...old,checked:new Date().toISOString(),error:error.message,items:old?.items||[],stale:true});
    } finally {pending.delete(feed.id);if(active()){render();schedule();}}
  }
  function update(refresh=false){
    const requests=sources().map(feed=>request(feed,refresh));
    render();
    Promise.all(requests).then(()=>{
      if(!active())return;
      if(refresh)showToast(sources().every(f=>boards.get(f.id)?.cached)?"使用了最近一次结果，手动刷新间隔 1 分钟。":"已检查所选榜单，详情可查看每个来源。");
    });
  }
  async function open(){
    if(!catalog){
      root.innerHTML='<p>正在读取热点来源…</p>';
      try{
        startup??=studio("trends");
        catalog=await startup;
        available=[...new Set(catalog.feeds.map(f=>f.platform))];
        for(const view of [prefs,...channels.values()]){
          view.platforms=view.platforms.filter(n=>available.includes(n));
          if(!catalog.topics.includes(view.topic))view.topic="";
        }
        layout();
      } catch(e){
        startup=null;catalog=null;
        root.innerHTML=`<p>${esc(e.message)}</p><button class="mini-button" data-tr="retry">重试</button> <a href="#workspace">返回创作</a>`;
        return;
      }
    }
    if(active()){update();schedule();}
  }
  function route(){
    const show=active();
    root.hidden=!show;
    document.querySelector("#workspace").classList.toggle("discovering",show);
    document.querySelector(".sidebar a[href='#trends']").classList.toggle("active",show);
    document.querySelector(".sidebar a[href='#workspace']").classList.toggle("active",!show);
    document.querySelector(".breadcrumbs strong").textContent=show?"热点选题":"视频工作台";
    if(show){
      window.scrollTo({top:0,behavior:"instant"});open();
    }else{
      clearTimeout(timer);
      $("#tr-mobile")?.close();
      $("#tr-channel")?.close();
      $("#tr-player")?.close();
      $("#tr-dy-dialog")?.close();
      if(location.hash==="#media"||location.hash==="#tasks")document.querySelector(location.hash)?.scrollIntoView();
    }
  }
  const here=()=>mobile.matches?$("#tr-mobile"):$("#tr-brief");
  function angle(item) {
    const topics=item.topics;
    const category=prefs.topic&&topics.includes(prefs.topic)?prefs.topic:topics[0];
    if(category==="财经")return "先交代消息的日期和出处，再拆解可能受影响的人群、传导过程和不确定性。区分事实和推测，数据待核实，不给买卖建议。";
    if(category==="科技")return "从用户能感受到的一个变化切入，讲清原理和适用条件。设计一组能复测的对比，标出待核实的参数，不编造实测结果。";
    if(category==="科普")return "从一个容易误解的问题开始，用可以观察的现象解释原理，最后指出成立条件和需要复核的证据。";
    return "用一个具体问题开场，讲清发生了什么、为什么值得关注、对观众有什么影响。用自己的例子和画面，未核实的信息标为待核实。";
  }
  function tokens(s){
    const t=new Set(s.toLowerCase().match(/[a-z0-9]{2,}/g)||[]);
    for(const match of s.matchAll(/(?=([\u3400-\u9fff]{2}))/g))t.add(match[1]);
    for(const term of ["中国","一个","这些","这个","我们","2026","2027","什么","可以","怎么","世界","现场","视频","今天","最后","手机","财经","科技"])t.delete(term);
    return t;
  }
  function related(it) {
    const target=tokens(it.title);
    const exclude=words(prefs.exclude);
    const candidates=[],seen=new Set([it.url]);
    for(const f of sources()){
      const b=boards.get(f.id);
      if(!b?.video)continue;
      for(const row of b.items){
        if(seen.has(row.url)||exclude.some(w=>[row.title,row.author,row.category].join(" ").toLowerCase().includes(w)))continue;
        if(!inTime(row))continue;
        seen.add(row.url);
        const common=[...tokens(row.title)].filter(w=>target.has(w));
        const match=common.reduce((n,w)=>n+(w.length>2?2:1),0);
        if(match>=2)candidates.push({...row,platform:b.platform,match});
      }
    }
    return candidates.sort((a,b)=>b.match-a.match).slice(0,4);
  }
  function external(url,text){
    return `<a href="${esc(url)}" target="_blank" rel="noreferrer">${esc(text)} ↗</a>`;
  }
  function relatedView(){
    const box=here().querySelector("#tr-related");
    if(!box||!selected)return;
    const items=related(selected);
    box.innerHTML=items.length?`<strong>榜内相关视频</strong>${items.map(v=>external(v.url,v.platform+" · "+v.title)).join("")}`:"";
  }
  function refreshMetadata(){
    const panel=here(), it=selected;
    if(!it||!panel.querySelector(".tr-sheet"))return;
    panel.querySelector(".tr-sheet-head .tr-info").innerHTML=tag(it);
    panel.querySelector(".tr-detached").hidden=favorites||visible.some(row=>row.url===it.url);
    panel.querySelector("h2").textContent=it.title;
    panel.querySelector(".tr-meta").textContent=[it.category,it.author,...meta(it),it.published?stamp(it.published)+" 发布":""].filter(Boolean).join(" · ");
    panel.querySelector(".tr-source span").textContent=(it.stale?"旧缓存":it.archived?"归档":isDy(it)?"作品核验":"榜单")+" · "+stamp(it.as_of)+(within(it.entered_at,24)?" · "+stamp(it.entered_at)+" 发现入榜":"");
    panel.querySelector(".tr-peers").innerHTML=(parallels.get(it.url)||[]).map(p=>
      external(p.url,p.platform+(p.rank?" #"+p.rank:"")+(p.stale?" · 旧缓存":p.archived?" · 归档":""))).join("");
  }
  function detail(){
    const it=selected, panel=here();
    if(!panel)return;
    panelTopic=prefs.topic;
    panel.replaceChildren();
    if(!it){
      if(!mobile.matches)panel.innerHTML='<div class="tr-blank">选中条目后，可在这里核对来源、写创作角度和选择剪法。</div>';
      return;
    }
    const edit=edits.get(it.url)||{};
    const query=encodeURIComponent(clip(it.title,100));
    const primary=prefs.topic||it.topics[0]||"综合";
    panel.innerHTML=`<div class="tr-sheet">
      <div class="tr-detached" role="status" hidden>榜单已更新，这条选题已离开当前列表。你仍可继续编辑或收藏。</div>
      <div class="tr-sheet-head"><span class="tr-info"></span>${fav(it)}<button data-tr="close" class="tr-close" aria-label="关闭选题详情">${icon("close")}</button></div>
      <h2></h2>
      <div class="tr-meta"></div>
      <div class="tr-source">${external(it.url,it.video?"查看原视频":"查看来源")}<span></span></div>
      ${videoId(it.url)?`<button class="mini-button" data-tr="preview" data-value="${esc(it.url)}">${icon("play")} 在此预览</button>`:""}
      <div class="tr-peers"></div>
      <div class="tr-keytags">${it.topics.map(t=>`<button data-tr="domain" data-value="${esc(t)}"># ${esc(t)}</button>`).join("")}</div>
      <div class="tr-compose">
        <div class="tr-sheet-head"><h3>用这条做视频</h3><small>${esc(primary)} · 可编辑</small></div>
        <label>本期主题<textarea id="tr-title" maxlength="120" rows="2">${esc(edit.topic??clip(it.title,120))}</textarea></label>
        <label>创作角度<textarea id="tr-angle" maxlength="1200" rows="3">${esc(edit.notes??angle(it))}</textarea></label>
        <label>套用剪法<select id="tr-skill" disabled><option>正在读取 Skill…</option></select></label>
        <button data-tr="create" class="st-main" disabled>带入分镜创作　→</button>
        <div class="tr-secondary"><button class="mini-button" data-tr="episode">沿用上期剪法</button><button class="mini-button" data-tr="find">从参考片复刻</button></div>
        <small>带入创作后可本机排片或生成原创分镜。确认素材授权和发布账号后再分发。</small>
      </div>
      <details class="tr-find" ${edit.links||it.video?"open":""}>
        <summary>找同题视频 · 导入参考片</summary>
        <div id="tr-related"></div>
        <div class="tr-look"><button class="mini-button" data-tr="same-topic">搜抖音同题作品</button>
          ${external("https://search.bilibili.com/all?keyword="+query,"B 站搜同题")}</div>
        <label>已获授权的抖音作品<textarea id="tr-links" rows="2" maxlength="98304" placeholder="粘贴作品链接或完整分享文案，可多条">${esc(edit.links??(it.video&&it.platform==="抖音"?it.url:""))}</textarea></label>
        <label>或选择本机原片<input id="tr-files" type="file" accept=".mp4,.mov,.webm,.mkv,.m4v,.avi" multiple></label>
        <small>其他平台请用已授权的原片。共限 24 条，复刻只借鉴节奏和结构。</small>
        <label class="tr-rights"><input type="checkbox" id="tr-rights">我有权导入并分析这些参考片</label>
        <button class="st-main" data-tr="measure">导入并在本机拆镜 →</button>
        <button class="text-button" data-tr="reference">先带入参考片学习页</button>
      </details>
      <div role="status" class="tr-message"></div>
    </div>`;
    userPicked=userPicked||expanded;
    const field=q=>panel.querySelector(q);
    refreshMetadata();
    panel.querySelector(".tr-sheet").onfocusin=()=>{userPicked=true;};
    field("#tr-files").onchange=()=>{userPicked=true;field("#tr-rights").checked=false;};
    for(const [selector,name] of [["#tr-title","topic"],["#tr-angle","notes"],["#tr-links","links"]]){
      field(selector).oninput=e=>{
        userPicked=true;
        if(name==="links")field("#tr-rights").checked=false;
        remember(it.url,{[name]:e.target.value});
      };
    }
    const choice=field("#tr-skill");
    skills().then(list=>{
      if(!choice.isConnected)return;
      if(!list.length){choice.innerHTML="<option>暂无可用剪法</option>";return;}
      choice.innerHTML=list.map(s=>`<option value="${esc(s.id)}">${esc(s.rules.name)} · ${s.timing.length?s.timing.length+" 镜":"自定义"}</option>`).join("");
      choice.value=list.find(s=>s.id===edit.skill)?.id||list.find(s=>s.rules.name==="悬念科普")?.id||list[0].id;
      choice.onchange=()=>{userPicked=true;remember(it.url,{skill:choice.value});};
      choice.disabled=field('[data-tr="create"]').disabled=false;
    }).catch(e=>{if(choice.isConnected)message(e.message);});
    relatedView();
  }
  function message(text){
    const box=here().querySelector(".tr-message");
    if(box){box.textContent=text;box.scrollIntoView({block:"nearest"});}
    else showToast(text,true);
  }
  const videoId=url=>/^https:\/\/www\.douyin\.com\/video\/(\d{10,22})$/.exec(url)?.[1];
  const folded=s=>s.toLowerCase().replace(/[^\p{L}\p{N}]/gu,"");
  const isDy=it=>it.id==="douyin_video";
  let addTo, results=[];
  function lookupMode(){
    const source=$("#tr-dy-source").value;
    $("#tr-dy-links").hidden=source!=="links";
    $("#tr-dy-query").hidden=source==="links";
    $("#tr-dy-note").textContent=source==="public"
      ?"搜索词会发给 Exa 公开索引，再到抖音核验作品。索引有延迟和额度限制，结果仅在样本内排序。"
      :source==="links"?"只向抖音核验这些公开作品的日期和点赞，不下载视频。"
      :"提交搜索词至抖音开放平台，使用应用配额。";
    const days=$("#tr-dy-days");
    for(const opt of days.options)opt.disabled=source==="official"&&!["1","7"].includes(opt.value);
    if(days.selectedOptions[0]?.disabled)days.value="7";
  }
  function openLookup(fromSheet){
    const box=$("#tr-dy-dialog");
    if(searching){box.showModal();return;}
    addTo=fromSheet?here().querySelector("#tr-links"):null;
    if(addTo)userPicked=true;
    $("#tr-dy-query").value=clip(fromSheet?selected.title:prefs.keyword,100);
    $("#tr-dy-days").value=prefs.hours===24?"1":"7";
    $("#tr-dy-source").value=catalog.douyin_search?"official":"public";
    $("#tr-dy-links").value="";
    $("#tr-dy-results").replaceChildren();
    $("#tr-dy-status").textContent="";
    lookupMode();box.showModal();$("#tr-dy-query").focus();
  }
  function preview(url){
    const id=videoId(url);
    if(!id)return;
    const frame=document.createElement("iframe");
    frame.referrerPolicy="no-referrer";
    frame.title="抖音作品预览";
    frame.allowFullscreen=true;
    frame.src="https://open.douyin.com/player/video?vid="+id+"&autoplay=0";
    $("#tr-player-body").replaceChildren(frame);
    $("#tr-player").showModal();
  }
  async function searchDouyin(event){
    event.preventDefault();
    if(searching)return;
    const source=$("#tr-dy-source").value;
    const status=$("#tr-dy-status"), result=$("#tr-dy-results");
    const req={source,days:Number($("#tr-dy-days").value),sort:$("#tr-dy-sort").value};
    if(source==="links"){
      try{req.urls=referenceLinks($("#tr-dy-links").value);}
      catch(e){status.textContent=e.message;return;}
      if(!req.urls.length||req.urls.length>12){status.textContent="请提供 1–12 条作品长链接。";return;}
    }else{
      req.keyword=$("#tr-dy-query").value.trim();
      if(!req.keyword){status.textContent="请填写作品搜索词。";return;}
    }
    searching=true;
    $("#tr-dy-fields").disabled=true;
    result.replaceChildren();
    status.textContent="正在查询并核验抖音作品…";
    const target=addTo;
    try{
      const info=await studio("trends/douyin/videos",req);
      results=info.items.filter(it=>videoId(it.url)&&Array.isArray(it.topics)).map(it=>({
        ...it,as_of:it.verified_at||info.as_of,platform:"抖音",id:"douyin_video",video:true,name:"本机查过的作品"
      }));
      const previous=boards.get("douyin_video");
      const feed=catalog.feeds.find(f=>f.id==="douyin_video");
      if(feed&&results.length){
        boards.set(feed.id,{...feed,checked:previous?.checked||info.as_of,
          items:mergeVideos(results,previous?.items||[])});
        render();schedule();
      }
      if(!$("#tr-dy-dialog").open||target!==addTo)return;
      status.textContent=[`核验 ${info.checked} 条 · 符合 ${info.matched} 条`,info.cached_count?`含 ${info.cached_count} 条本机记录`:"",info.failed?`${info.failed} 条无法核验`:"",info.warning,
        !results.length?"当前样本没有符合条件的作品。可放宽时间或换关键词。":""].filter(Boolean).join("　");
      result.innerHTML=results.map((v,i)=>`<article>
        <strong>${esc(v.title)}</strong>
        <div class="tr-meta">${esc([v.author,...meta(v),stamp(v.published)+" 发布",v.verified_at!==info.as_of?stamp(v.verified_at)+" 核验（缓存）":""].filter(Boolean).join("　"))}</div>
        <div class="tr-look"><button type="button" class="mini-button" data-tr="preview" data-value="${esc(v.url)}">预览</button>
        <button type="button" class="mini-button" data-tr="use-work" data-value="${i}">${target?"加入参考片":"选这条"}</button>
        ${external(v.url,"原作品")}</div></article>`).join("");
    }catch(e){status.textContent=e.message;}
    finally{searching=false;$("#tr-dy-fields").disabled=false;}
  }
  function useWork(index,button){
    const work=results[index];
    if(!work)return;
    if(addTo){
      if(!addTo.isConnected||addTo!==here().querySelector("#tr-links")){
        $("#tr-dy-status").textContent="选题已切换，请在新选题里重新选择。";return;
      }
      addTo.value=[...new Set([...addTo.value.split("\n").filter(Boolean),work.url])].join("\n");
      addTo.dispatchEvent(new Event("input"));
      button.textContent="已加入";button.disabled=true;return;
    }
    $("#tr-dy-dialog").close();
    favorites=false;
    Object.assign(prefs,defaults,{auto:prefs.auto,platforms:["抖音"],kind:"video",sort:$("#tr-dy-sort").value==="latest"?"new":"likes"});
    selected=work;userPicked=true;display=120;
    syncFilters();persist();
    if(mobile.matches){expanded=true;$("#tr-mobile").showModal();$("#tr-mobile").scrollTop=0;}
    detail();fetchMissing();
    $("#tr-list .selected")?.scrollIntoView({block:"nearest"});
  }
  async function launch(action){
    if(launching||!selected)return;
    const sheet=here(), it=selected;
    const title=sheet.querySelector("#tr-title").value.trim();
    const notes=sheet.querySelector("#tr-angle").value.trim();
    const skillId=sheet.querySelector("#tr-skill").value;
    if(!title)return message("请填写本期主题。");
    let links="", files=[];
    launching=userPicked=true;
    sheet.inert=true;
    try{
      if(action==="episode"){
        if(mobile.matches)$("#tr-mobile").close();
        await window.episodeFromTrend(title);return;
      }
      if(action==="reference"||action==="measure"){
        files=[...sheet.querySelector("#tr-files").files];
        const entries=referenceLinks(sheet.querySelector("#tr-links").value);
        const canonical=entries.map(raw=>{
          const u=new URL(raw);
          const id=douyinWorkId(u);
          if(u.port||u.username||u.password||(!id&&!(u.hostname==="v.douyin.com"&&/^\/[a-zA-Z0-9_-]{3,64}\/?$/.test(u.pathname))))
            throw Error("请粘贴抖音单条作品的公开分享链接，热搜页和其他平台可改用本机原片。");
          return id?"https://www.douyin.com/video/"+id:"https://v.douyin.com"+u.pathname;
        });
        if(canonical.length+files.length>24)throw Error("每次最多带入 24 条参考片。");
        if(action==="reference"&&files.length)throw Error("已选本机原片，请点「导入并在本机拆镜」，或先清空文件。");
        if(action==="measure"){
          if(!canonical.length&&!files.length)throw Error("请先选择本机原片或粘贴抖音作品链接。");
          if(!sheet.querySelector("#tr-rights").checked)throw Error("请先确认有权处理这些参考片。");
        }
        links=canonical.join("\n");
      }
      const skill=action==="create"?(await skills()).find(s=>s.id===skillId):null;
      if(action==="create"&&!skill)throw Error("选中的 Skill 已变更，重新选择一条后再试。");
      const origin={url:it.url,title:it.title,platform:it.platform,as_of:it.as_of};
      if(!await start({origin,topic:title,notes,skill,links}))return;
      $("#tr-mobile").close();
      location.hash="#workspace";
      if(action==="measure")return measure(files);
      requestAnimationFrame(()=>{
        document.querySelector("#studio").scrollIntoView({block:"start"});
        document.querySelector(skill?"#st-body [data-bind=topic]":"#st-body [data-bind=links]")?.focus({preventScroll:true});
      });
      showToast(skill?"已带入主题、创作角度和剪法。":links?"已带入待导入链接，请核对参考片授权。":"主题已保留，请导入已授权的本机参考片或粘贴抖音作品。");
    }catch(e){message(e.message);}
    finally{sheet.inert=false;launching=false;}
  }
  root.addEventListener("click",event=>{
    const button=event.target.closest("[data-tr]");
    if(!button||launching)return;
    const {tr:action,value}=button.dataset;
    const article=button.closest("[data-idx]");
    const it=article?visible[Number(article.dataset.idx)]:selected;
    switch(action){
      case "retry":return open();
      case "channel":{
        const name=currentChannel(), input=$("#tr-channel input");
        input.value=name||clip([prefs.topic,prefs.keyword||prefs.platforms.join("、"),prefs.kind==="video"?"视频":""].filter(Boolean).join(" · ")||"我的热点",32);
        $('[data-tr="remove-channel"]').hidden=!name;
        $("#tr-channel").showModal();input.select();return;
      }
      case "remove-channel":{
        const name=currentChannel();
        if(name&&confirm("移除栏目「"+name+"」？已收藏的选题会保留。")){
          channels.delete(name);persist();chips();$("#tr-channel").close();
        }
        return;
      }
      case "cancel-channel":return $("#tr-channel").close();
      case "kind":return change({kind:value});
      case "any-time":change({hours:0,enteredHours:0});return syncFilters();
      case "domain":
        if(mobile.matches)$("#tr-mobile").close();
        return change({topic:value});
      case "platform":{
        const next=new Set(prefs.platforms);
        if(next.has(value))next.delete(value);else next.add(value);
        change({platforms:!value||next.size===available.length?[]:[...next]});
        return fetchMissing();
      }
      case "reset":
        change({...defaults,auto:prefs.auto});
        syncFilters();return fetchMissing();
      case "pin":return toggle(it);
      case "more":display+=30;return render();
      case "pick":
        if(!mobile.matches&&selected?.url===it.url){userPicked=true;return;}
        selected=it;userPicked=true;
        if(mobile.matches){expanded=true;$("#tr-mobile").showModal();$("#tr-mobile").scrollTop=0;}
        detail();render();
        if(!mobile.matches)$("#tr-brief").scrollTop=0;
        return;
      case "close":return $("#tr-mobile").close();
      case "find":{
        userPicked=true;
        const box=here().querySelector(".tr-find");
        box.open=true;box.querySelector("summary").focus({preventScroll:true});
        box.scrollIntoView({block:"nearest"});return;
      }
      case "create":case "episode":case "reference":case "measure":return launch(action);
      case "lookup":return openLookup(false);
      case "same-topic":return openLookup(true);
      case "quit-search":return $("#tr-dy-dialog").close();
      case "preview":return preview(value);
      case "quit-player":return $("#tr-player").close();
      case "use-work":return useWork(Number(value),button);
    }
  });
  mobile.addEventListener("change",()=>{
    if(!catalog)return;
    $("#tr-mobile").close();
    $("#tr-brief").replaceChildren();$("#tr-mobile").replaceChildren();
    if(!mobile.matches)detail();
  });
  window.addEventListener("hashchange",route);
  document.addEventListener("visibilitychange",()=>{
    if(document.hidden)clearTimeout(timer);
    else if(catalog)refreshVisible();
  });
  route();
}
