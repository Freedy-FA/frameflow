"use strict";

function createDistribution({studio, sync}) {
  const hub = document.querySelector("#pub-hub"), send = document.querySelector("#st-send");
  const verify = document.querySelector("#pub-resolve"), content = hub.querySelector("[data-content]");
  const message = hub.querySelector("[data-hub-message]");
  const esc = escapeHtml;
  const name = code => platforms.find(([k])=>k===code)?.[1] || code;
  const modes = {assist:"填好后人工确认", draft:"存入平台草稿", publish:"自动发布"};
  const states = {waiting:"排队中",sending:"分发中",review:"待人工处理",unknown:"结果未明",
    success:"已发布",submitted:"已提交",draft:"已存草稿",failed:"未完成",not_sent:"确认未提交",cancelled:"已取消"};
  const pending = row => row.account_id && ["review","unknown","submitted"].includes(row.status);
  const action = (id,label,style="") => `<button type="button" data-pub="${id}" class="mini-button ${style}">${esc(label)}</button>`;
  const dismiss = label => `<button type="button" class="icon-button" data-close aria-label="${label}">×</button>`;
  let roster = null, tab = "accounts", entries = [], focusedTask = "", refreshTimer;
  let editing = null, sendingTask = null, selection = "all", search = "";

  function note(value="",error=false) {
    message.textContent=value;
    message.hidden=!value;
    message.className=error?"st-warning":"st-note";
  }

  function accountEditor() {
    const current=roster.accounts.find(a=>a.id===editing);
    return `<p>每个账号都有独立的浏览器窗口。添加后点「登录平台」，在官网完成登录并核对账号。备注仅用于本机识别。</p>
      ${!roster.browser_available?'<p class="st-warning">未找到发布浏览器。请安装 Chrome 或 Edge，或在本机配置 FRAMEFLOW_PUBLISH_BROWSER。</p>':""}
      <form class="pub-add">
        <label>平台<select name="platform" ${current?"disabled":""}>${roster.platforms.map(p=>`<option value="${esc(p.code)}" ${current?.platform===p.code?"selected":""}>${esc(p.name)}</option>`).join("")}</select></label>
        <label>账号备注<input name="label" maxlength="40" required placeholder="例如，工作室主号" value="${esc(current?.label)}"></label>
        <button class="st-main" type="submit">${current?"保存备注":"＋ 添加账号"}</button>
        ${current?action("cancel","取消"):""}
      </form>
      <div class="st-row pub-caption"><b>本机账号 · ${roster.accounts.length}</b><small>${roster.accounts.filter(a=>a.enabled).length} 个已启用</small></div>
      <div class="pub-list">${roster.accounts.map(a=>`<article data-account="${esc(a.id)}">
        <div class="pub-info"><strong>${esc(a.label)}</strong><small>${esc(name(a.platform))} · ${a.enabled?"已启用":"已停用"}</small></div>
        <div class="pub-actions">${a.enabled?action("login","登录平台","publish")+action("check","检查发布页")+action("manage","作品管理"):""}
          ${action("edit","改名")}${action("toggle",a.enabled?"停用":"启用")}${action("remove","移除")}</div>
      </article>`).join("") || '<p class="st-blank">添加第一个平台账号后，就能在成片中选择分发对象。</p>'}</div>
      <small>登录信息由浏览器保存在本机。请勿分享数据目录。移除前请在平台退出登录。</small>`;
  }

  function receipt(row) {
    const url = row.work_url?.startsWith("https://") ? `<a href="${esc(row.work_url)}" target="_blank" rel="noreferrer">查看作品 ↗</a>` : "";
    return `<div class="st-receipt"><span class="pub-state" data-state="${esc(row.status)}">${esc(states[row.status]||row.status)}</span>
      <b>${esc(name(row.platform))} · ${esc(row.label||row.phone)}</b>${esc(row.message)} ${url}</div>`;
  }

  function receipts(task) {
    return (task.deliveries||[]).map(receipt).join("");
  }

  function card(task) {
    return `<div class="task-actions">
      <button type="button" class="mini-button publish" data-action="dispatch">选择平台分发</button>
      ${task.deliveries?.length?'<button type="button" data-action="receipts" class="mini-button">查看分发记录</button>':""}
    </div>${receipts(task)}`;
  }

  function historyList() {
    const rows=entries.filter(({task,row})=>
      (!focusedTask || task.id===focusedTask) &&
      (selection==="all" || selection==="pending" && pending(row) || row.status===selection) &&
      [row.title||task.title,row.label,name(row.platform)].some(s=>s?.toLowerCase().includes(search.toLowerCase())));
    const list=content.querySelector("[data-entries]");
    if(!list)return;
    const expanded=new Set(Array.from(list.querySelectorAll("details[open]"),el=>el.dataset.job));
    list.innerHTML=rows.map(({task,row,index})=>`<article data-entry="${index}">
      <div class="st-row"><strong>${esc(row.title||task.title)}</strong><small>${esc(shortDate(row.updated_at||task.updated_at))}</small></div>
      ${receipt(row)}
      ${row.tags?`<details class="pub-snapshot" data-job="${esc(row.job_id)}" ${expanded.has(row.job_id)?"open":""}><summary>本次文案 · ${row.creative_statement==="ai_generated"?"AI 生成":"无标注"}</summary>
        <p>${esc(row.description||"无简介")}</p><small>${esc(row.tags.map(tag=>"#"+tag).join(" ")||"无话题")}</small></details>`:""}
      <div class="st-row"><small>${row.account_id?esc(modes[row.mode]):"历史记录"} · ${esc(row.job_id?.slice(0,8)||"—")}</small>
        <div class="pub-actions">
        ${row.status==="waiting"&&row.account_id?action("stop","取消排队"):""}
        ${roster.accounts.some(a=>a.id===row.account_id&&a.enabled)?action("manage","作品管理"):""}
        ${!busyStage(task.stage)&&pending(row)?action("refresh","读取页面结果")+action("verify","人工核对","publish"):""}</div>
      </div></article>`).join("") || '<p class="st-blank">没有符合条件的分发记录。</p>';
  }

  async function fetchHistory() {
    const tasks=await studio("deliveries");
    entries=tasks.flatMap(task=>(task.deliveries||[]).map(row=>({task,row})))
      .sort((a,b)=>Date.parse(b.row.updated_at||b.task.updated_at)-Date.parse(a.row.updated_at||a.task.updated_at));
    entries.forEach((item,index)=>item.index=index);
  }

  function scheduleRefresh() {
    clearTimeout(refreshTimer);
    if (!hub.open || tab!=="history" || !entries.some(({task})=>busyStage(task.stage))) return;
    refreshTimer=setTimeout(async()=>{
      if(hub.inert||verify.open)return scheduleRefresh();
      try{await fetchHistory();historyList();scheduleRefresh();}catch(e){note(e.message,true);}
    },2500);
  }

  async function renderHub() {
    clearTimeout(refreshTimer);
    hub.querySelectorAll("[data-tab]").forEach(b=>b.setAttribute("aria-pressed",String(tab===b.dataset.tab)));
    roster=await studio("accounts");
    if(tab==="accounts"){
      content.innerHTML=accountEditor();
      return;
    }
    await fetchHistory();
    content.innerHTML=`<div class="pub-filter">
      <input type="search" placeholder="按标题、平台或备注搜索" aria-label="搜索分发记录" value="${esc(search)}">
      <select aria-label="筛选分发状态"><option value="all">全部状态</option><option value="pending">待核对</option>
        ${Object.entries(states).map(([code,label])=>`<option value="${code}">${label}</option>`).join("")}</select>
      ${focusedTask?action("clear","显示所有成片"):""}</div>
      <div class="pub-history" data-entries></div>`;
    content.querySelector("select").value=selection;
    historyList();
    scheduleRefresh();
  }

  async function run(fn) {
    if(hub.inert)return;
    hub.inert=true; note();
    try{await fn();}catch(e){note(e.message,true);}
    finally{hub.inert=false;}
  }

  function showHub(section="accounts",taskId="") {
    tab=section;focusedTask=taskId;editing=null;search="";selection="all";
    content.replaceChildren();
    if(!hub.open)hub.showModal();
    return run(renderHub);
  }
  document.querySelectorAll("[data-publisher]").forEach(b=>b.onclick=()=>showHub());
  function linkedView(){
    if(location.hash==="#distribution")showHub();
    if(location.hash==="#deliveries")showHub("history");
  }
  window.addEventListener("hashchange",linkedView);
  linkedView();
  hub.onclose=()=>{
    clearTimeout(refreshTimer);
    if(["#distribution","#deliveries"].includes(location.hash))history.replaceState(history.state,"",location.pathname+location.search);
    updateAccounts(send,sendingTask);
    updateAccounts(document.querySelector("#st-body"));
  };
  hub.oninput=e=>{
    if(e.target.type==="search"){search=e.target.value.trim();historyList();}
  };
  hub.onchange=e=>{
    if(tab==="history"&&e.target.tagName==="SELECT"){selection=e.target.value;historyList();}
  };
  hub.onsubmit=e=>{
    e.preventDefault();
    const form=e.target;
    const label=form.elements.label.value.trim(), platform=form.elements.platform.value;
    return run(async()=>{
      const current=roster.accounts.find(a=>a.id===editing);
      if(current)await studio("accounts/"+current.id,{label,enabled:current.enabled},"PUT");
      else await studio("accounts",{platform,label});
      editing=null;
      await renderHub();
      note(current?"备注已更新。":"已添加账号。请点「登录平台」，在独立窗口中登录。");
    });
  };
  hub.onclick=e=>{
    const b=e.target.closest("button");if(!b || b.form && b.type==="submit")return;
    if(b.hasAttribute("data-close"))return hub.close();
    return run(async()=>{
      if(b.dataset.tab){tab=b.dataset.tab;editing=null;focusedTask="";return renderHub();}
      if(b.hasAttribute("data-reload"))return renderHub();
      const item=entries[b.closest("[data-entry]")?.dataset.entry];
      const id=b.closest("[data-account]")?.dataset.account||item?.row.account_id;
      const a=roster.accounts.find(v=>v.id===id);
      switch(b.dataset.pub){
        case "clear":focusedTask="";return renderHub();
        case "cancel":editing=null;return renderHub();
        case "edit":editing=id;content.innerHTML=accountEditor();return;
        case "toggle":await studio("accounts/"+id,{label:a.label,enabled:!a.enabled},"PUT");break;
        case "stop":{
          const {row,task}=item;
          if(!confirm(`取消「${row.title||task.title}」到${name(row.platform)}「${row.label}」的排队？其他账号和合成不受影响。`))return;
          const result=await studio(`${task.id}/deliveries/${row.job_id}/cancel`,{});
          await sync(result);
          note("已取消该账号的排队，没有上传作品。");
          break;
        }
        case "check":
          note("正在检查视频上传入口，未发送任何作品…");
          await studio("accounts/"+id+"/check",{});
          return note("已找到视频上传入口。请在独立窗口核对账号，本次没有上传作品。");
        case "remove":
          if(!confirm(`移除「${a.label}」？分发历史和浏览器目录会保留。请先退出登录并关闭独立窗口。`))return;
          await studio("accounts/"+id,{},"DELETE");break;
        case "manage":
        case "login":
          note("正在打开独立浏览器窗口…");
          await studio(`accounts/${id}/${b.dataset.pub}`,{});
          return note(`已打开「${a.label}」的${name(a.platform)}窗口，请核对登录账号。`);
        case "refresh":{
          const result=await studio(item.task.id+"/receipts",{});
          await sync(result);
          note(result.updated_at===item.task.updated_at?"未读到新的明确回执。请在作品管理中核对后手动记录。":"已从发布页更新回执。");break;
        }
        case "verify":return verifyResult(item);
        default:return;
      }
      editing=null;
      await renderHub();
    });
  };

  function verifyResult({task,row}) {
    verify.innerHTML=`<header class="editor-heading"><h2 id="pub-verify-title">人工核对</h2>${dismiss("关闭核对")}</header>
      <h3>${esc(row.title||task.title)}</h3>${receipt(row)}
      <form>
        <label>官网显示的结果<select name="result" required><option value="">请选择…</option>
        <option value="success">已发布</option><option value="draft">已存入草稿</option><option value="not_sent">确认未提交，允许下次重新分发</option></select></label>
        <label hidden>作品链接（可选）<input name="link" type="url" placeholder="https://" disabled></label>
        <label class="st-check"><input type="checkbox" name="verified" required>我已在平台核对该作品。如确认未提交，我也已关闭原发布页。</label>
        <div role="status" class="st-warning" hidden></div>
        <footer class="st-row"><small>仅更新本机记录，不会操作平台。</small><button class="st-main" type="submit">保存核对结果</button></footer>
      </form>`;
    const form=verify.querySelector("form"), fields=form.elements;
    verify.querySelector("[data-close]").onclick=()=>verify.close();
    fields.result.onchange=()=>{
      fields.link.disabled=fields.link.parentElement.hidden=fields.result.value!=="success";
      fields.verified.checked=false;
    };
    form.onsubmit=async e=>{
      e.preventDefault();form.inert=true;
      try{
        const result=await studio(`${task.id}/receipts/${row.job_id}`,{result:fields.result.value,verified:fields.verified.checked,
          work_url:fields.link.disabled?null:fields.link.value.trim(),expected_updated_at:task.updated_at});
        verify.close();await sync(result);await run(renderHub);
      }catch(error){
        const warning=form.querySelector("[role=status]");warning.hidden=false;warning.textContent=error.message;
      }finally{form.inert=false;}
    };
    verify.showModal();
  }

  function controls(task=null) {
    const ai=!task || task.production && !task.production.local_only || task.edit?.assets.some(a=>a.ai_generated);
    return `<div class="st-distribution">
      <label>成片去向<select data-mode>${task?"":'<option value="local">保存到本机，先预览</option>'}
        ${Object.entries(modes).map(([k,v])=>`<option value="${k}">${v}</option>`).join("")}</select></label>
      <div data-dest ${task?"":"hidden"}>
        <div class="st-row pub-caption"><b>分发账号</b><button type="button" data-st="manage-accounts" class="mini-button">管理账号</button></div>
        <div data-accounts>正在读取本机账号…</div>
        <div data-copies></div>
        <label>创作声明<select data-statement><option value="ai_generated">AI 生成</option>${ai?"":'<option value="none">无标注</option>'}</select></label>
        <p data-explain></p>
        <label class="st-check"><input type="checkbox" data-approve><span data-permission></span></label>
      </div></div>`;
  }

  function original(scope) {
    if(scope===send)return sendingTask;
    const read=key=>scope.querySelector(`[data-bind="${key}"]`)?.value||"";
    return {title:read("title"), description:read("description"), tags:splitTags(read("tags"))};
  }
  const splitTags=value=>Array.from(new Set(value.split(/[,，#＃\n]/).map(t=>t.trim()).filter(Boolean)));
  function updateCopy(scope,input) {
    const account=roster.accounts.find(a=>a.id===input.value);
    const box=scope.querySelector(`[data-copy="${input.value}"]`);
    if(!account||!box)return;
    box.hidden=!input.checked;
    if(box.hidden)return;
    const enabled=box.querySelector("[data-custom]").checked;
    const fields=box.querySelector("[data-fields]");
    if(!enabled || fields.hidden){
      const base=original(scope);
      box.querySelector("[data-headline]").value=base.title;
      box.querySelector("[data-description]").value=base.description;
      box.querySelector("[data-tags]").value=base.tags.join(", ");
    }
    fields.hidden=!enabled;
    const title=box.querySelector("[data-headline]").value.trim();
    const count=Array.from(title).length;
    const limit=account.platform==="douyin"?30:120;
    const hint=box.querySelector("[data-count]");
    hint.classList.toggle("pub-limit",!count||count>limit);
    hint.textContent=`${count} / ${limit} 字` + (!count?" · 需填写标题":count>limit?" · 请精简标题":"");
    const short=box.querySelector("[data-short]");
    short.hidden=account.platform!=="wechat_channels" || count<=16;
    if(!short.hidden)short.textContent="短标题使用前 16 字「"+Array.from(title).slice(0,16).join("")+"」，完整标题写入正文。";
  }

  function updateCopies(scope) {
    for(const input of scope.querySelectorAll("[data-target]:enabled"))updateCopy(scope,input);
  }

  function updateAccounts(scope,task=null) {
    const dest=scope.querySelector("[data-accounts]");
    if(!dest || !roster)return;
    const enabled=roster.accounts.filter(a=>a.enabled);
    dest.innerHTML=enabled.map(a=>{
      const prior=task?.deliveries?.find(row=>row.account_id===a.id&&!["failed","not_sent","cancelled"].includes(row.status));
      return `<label class="st-check"><input type="checkbox" value="${esc(a.id)}" data-target ${prior?"disabled":""}>
        <span>${esc(a.label)}<small>${esc(name(a.platform))}${prior?" · "+esc(states[prior.status]):""}</small></span></label>`;
    }).join("") || '<p>还没有可用账号，请先点「管理账号」添加并登录。</p>';
    scope.querySelector("[data-copies]").innerHTML=enabled.map(a=>`
      <div class="pub-copy" data-copy="${esc(a.id)}" hidden>
        <div class="st-row">
          <label class="st-check"><input type="checkbox" data-custom><span>单独修改文案 · ${esc(name(a.platform))} / ${esc(a.label)}</span></label>
          <small data-count></small>
        </div>
        <small data-short hidden></small>
        <div data-fields hidden>
          <label>本次标题<input data-headline></label>
          <label>本次简介<textarea rows="2" data-description></textarea></label>
          <label>本次话题（逗号或 # 分隔）<input data-tags></label>
          <small>仅用于本次分发，取消勾选后恢复通用文案。</small>
        </div>
      </div>`).join("");
    scope.querySelector(".st-distribution").oninput=e=>{
      if(e.target.matches("[data-approve]"))return;
      scope.querySelector("[data-approve]").checked=false;
      if(e.target.closest("[data-copies]")||e.target.matches("[data-target]"))updateCopies(scope);
    };
    if(!roster.browser_available)dest.insertAdjacentHTML("beforeend",'<p class="st-warning">未检测到 Chrome 或 Edge，请检查本机发布浏览器设置。</p>');
    wording(scope);
  }
  function wording(scope) {
    const mode=scope.querySelector("[data-mode]").value;
    const approve=scope.querySelector("[data-approve]");
    approve.checked=false;
    if(mode==="local")return;
    scope.querySelector("[data-explain]").textContent=({
      assist:"会上传视频、尝试填好文案和封面。最后一步由你在平台完成。",
      draft:"会上传视频并尝试保存到平台草稿。没有明确的草稿入口时，停在发布页面。",
      publish:"会上传视频并尝试直接发布。声明、文案或页面状态无法核实时，停下等你处理。"
    })[mode];
    scope.querySelector("[data-permission]").textContent="我已核对账号和作品授权，允许"+({
      assist:"上传到所选账号，由我最后提交。",draft:"将作品存入所选账号的草稿。",publish:"将作品直接发布到所选账号。"
    })[mode];
    if(scope===send)send.querySelector("[data-confirm]").textContent=({assist:"上传并填写",draft:"确认存草稿",publish:"确认自动发布"})[mode];
  }
  async function changed(scope,el) {
    if(!scope.querySelector("[data-mode]")||el.matches("[data-approve], #st-final-rights"))return;
    if(el.matches("[data-mode]")) {
      const local=el.value==="local";
      scope.querySelector("[data-dest]").hidden=local;
      wording(scope);
      if(!local&&!scope.querySelector("[data-target]"))try{
        roster=await studio("accounts");
        updateAccounts(scope,scope===send?sendingTask:null);
      }catch(e){scope.querySelector("[data-accounts]").textContent=e.message;}
    } else {
      wording(scope);
      if(roster)updateCopies(scope);
    }
  }
  function targets(scope) {
    const mode=scope.querySelector("[data-mode]").value;
    if(mode==="local")return {targets:[],confirm_publish:false};
    if(!roster?.browser_available)throw Error("请先检查本机发布浏览器设置。");
    const targets=Array.from(scope.querySelectorAll("[data-target]:checked:enabled"),input=>{
      const a=roster.accounts.find(a=>a.id===input.value&&a.enabled);
      if(!a)throw Error("账号已变化，请重新选择。");
      const target={account_id:a.id,platform:a.platform,label:a.label};
      const box=scope.querySelector(`[data-copy="${a.id}"]`);
      if(box.querySelector("[data-custom]").checked){
        target.title=box.querySelector("[data-headline]").value.trim();
        target.description=box.querySelector("[data-description]").value.trim();
        target.tags=splitTags(box.querySelector("[data-tags]").value);
      }
      const limit=a.platform==="douyin"?30:120;
      const title=(target.title??original(scope).title).trim();
      if(!title || Array.from(title).length>limit)throw Error(`${name(a.platform)}「${a.label}」的标题需为 1–${limit} 字，可勾选「单独修改文案」。`);
      const tags=target.tags??original(scope).tags;
      if(Array.from(target.description??original(scope).description).length>3000 || tags.length>30 ||
         tags.some(t=>Array.from(t).length>60))throw Error(`「${a.label}」的简介最多 3000 字，话题最多 30 个，每个最多 60 字。`);
      return target;
    });
    if(!targets.length || targets.length>16)throw Error("请选择 1–16 个分发账号。");
    if(!scope.querySelector("[data-approve]").checked)throw Error("请勾选本次分发授权。");
    return {targets,confirm_publish:true,mode,creative_statement:scope.querySelector("[data-statement]").value};
  }

  async function open(task,kind) {
    if(kind==="receipts")return showHub("history",task.id);
    sendingTask=task;
    send.innerHTML=`<header class="editor-heading"><h2 id="st-send-title">分发成片</h2>${dismiss("关闭分发")}</header>
      <div class="pub-summary"><h3>${esc(task.title)}</h3><p>${esc(task.description)}</p>
        <small>${esc(task.tags.map(t=>"#"+t).join(" "))} · ${task.rendered_path?"渲染成片":"当前视频"} · ${task.covers.length} 张封面</small></div>
      ${controls(task)}
      <div role="status" class="st-warning" hidden></div>
      <footer class="st-row"><small>默认使用任务文案和已保存的封面</small><button type="button" class="st-main" data-confirm>上传并填写</button></footer>`;
    const msg=send.querySelector("[role=status]");
    send.showModal();
    wording(send);
    send.onchange=e=>changed(send,e.target);
    send.onclick=async e=>{
      const b=e.target.closest("button");if(!b)return;
      if(b.hasAttribute("data-close"))return send.close();
      if(b.dataset.st==="manage-accounts")return showHub();
      if(!b.hasAttribute("data-confirm"))return;
      msg.hidden=true;
      try{
        const dest=targets(send);
        send.inert=true;
        const result=await studio(task.id+"/dispatch",{...dest,rights_confirmed:true,expected_updated_at:task.updated_at});
        send.close();await sync(result);showToast("已加入分发队列，请在分发中心查看回执。");
      }catch(e){msg.textContent=e.message;msg.hidden=false;}
      finally{send.inert=false;}
    };
    try{roster=await studio("accounts");updateAccounts(send,task);}
    catch(e){msg.textContent=e.message;msg.hidden=false;}
  }
  return {open,card,receipts,controls,targets,changed,accounts:()=>showHub()};
}
