// Runs only in the new, account-specific creator tab. No storage, network
// requests, login automation or private platform APIs are used by this adapter.
(action, data) => {
  const reply = state => ({ state });
  const expected = new URL(data.url);
  if (location.href === "about:blank" || !document.body) return reply("loading");
  if (location.origin !== expected.origin) return reply("foreign");
  const roots = [document];
  for (const root of roots) {
    for (const el of root.querySelectorAll("*")) {
      if (el.shadowRoot) roots.push(el.shadowRoot);
      if (el.tagName === "IFRAME" && el.contentDocument?.body) roots.push(el.contentDocument);
    }
  }
  const all = selector => roots.flatMap(root => Array.from(root.querySelectorAll(selector)));
  const shown = el => !!el?.getClientRects().length && getComputedStyle(el).visibility !== "hidden";
  const compact = s => (s || "").replace(/\s+/g, "");
  const text = el => compact(el.innerText || el.textContent);
  const buttons = () => all("button,[role=button],.submit-btn,.submit-add,.weui-desktop-btn").filter(shown);
  const unique = list => list.length === 1 ? list[0] : null;
  const pick = (...selectors) => {
    for (const selector of selectors) {
      const candidates = all(selector).filter(el => shown(el) && !el.disabled && !el.readOnly);
      if (candidates.length) return unique(candidates);
    }
    return null;
  };
  const exact = (items, choices) => unique(items.filter(el => choices.includes(text(el))));
  // User copy can itself contain text like "上传完成" or "扫码登录".
  // Only inspect visible platform text outside the fields we can edit.
  const pageText = roots.flatMap(root => {
    const walker=document.createTreeWalker(root.body||root,NodeFilter.SHOW_TEXT);
    const lines=[];
    while(walker.nextNode()){
      const el=walker.currentNode.parentElement;
      if(!el || el.closest('script,style,textarea,select,[contenteditable=true]') || !shown(el))continue;
      lines.push(walker.currentNode.nodeValue);
    }
    return lines;
  }).join("\n");
  const site = data.platform;
  const pageJob = Symbol.for("frameflow.delivery");
  const job = document[pageJob];
  const notices = all('[role="alert"],[role="status"],[class*="toast" i],[class*="message-content"],[class*="success-tip"],[class*="result-title"],h1,h2,h3').filter(el=>shown(el)&&!el.closest('[contenteditable=true]'));
  const has = re => notices.some(el => re.test(text(el)));
  const accepted = /^(?:视频|作品|笔记|稿件)?(?:发布成功|发表成功|投稿成功|已发布)[!！。]?$/;
  const saved = /^(?:已保存至草稿箱|已存入草稿箱|存草稿成功|草稿保存成功|保存草稿成功|已保存草稿)[!！。]?$/;
  const pending = /^(?:视频|作品|笔记|稿件)?(?:发布审核中|提交成功|已提交审核|已提交，审核中|投稿已提交)[!！。]?$/;
  const results = notices.filter(el => [accepted,pending,saved].some(re=>re.test(text(el))));
  if (action === "receipt") {
    if (!data.job || job?.id !== data.job || !job.filled || job.replaced) return reply("unknown");
    // An upload finishing, navigation to a list or the mere absence of a form
    // is never evidence of a publication.
    const notice = unique(results.filter(el=>!job.previous.has(text(el))));
    if (notice) {
      const state = accepted.test(text(notice)) ? "published" : saved.test(text(notice)) ? "draft" : "submitted";
      const link = unique(Array.from(notice.parentElement?.querySelectorAll("a[href]") || []).filter(el => shown(el) && /^(查看作品|查看视频|查看稿件)$/.test(text(el))))?.href;
      return {state,link};
    }
    return reply("unknown");
  }
  if (/\/(?:login|signin|passport)(?:\/|$)/i.test(location.pathname) ||
      /扫码登录|登录后(?:即可|可|才能)发布|请先登录|手机号登录/.test(pageText)) return reply("login");
  if (/完成安全验证|请完成验证|请进行身份验证|请拖动滑块|请输入验证码/.test(pageText)) return reply("verification");
  // Stay on the editing area even if a user changes the page during upload.
  const prefix = expected.pathname.replace(/\/$/, "");
  if (location.pathname !== prefix && !location.pathname.startsWith(prefix + "/") &&
      !(site === "douyin" && location.pathname.startsWith("/creator-micro/content/publish"))) return reply("foreign");

  const isVideo = el => {
    const accept = el.accept.toLowerCase();
    return /video|\.mp4|\.mov|\.m4v|\.webm|\.avi|\.mkv/.test(accept) ||
      (!accept && (el.closest(".bcc-upload,.video-main-container,.byte-upload,.video-form,#joyride-wrapper,.upload-container,[class*='video-upload']") ||
        site==="xiaohongshu" && el.matches(".upload-input")));
  };
  const videoInput = () => {
    const choices = all('input[type="file"]:enabled').filter(el => {
      return isVideo(el);
    });
    return unique(choices);
  };
  if (action === "video") {
    const input = videoInput();
    if (!input || !data.job || input.files.length || job) return null;
    const state={id:data.job, previous:new Set(results.map(text)), covers:new Map()};
    document[pageJob]=state;
    // A second selection, including a user replacing the clip while the
    // account is uploading, invalidates authorization for the final click.
    for(const root of roots)root.addEventListener("change", event=>{
      const el=event.target;
      if(!el.matches?.('input[type="file"]') || !isVideo(el))return;
      if(el!==input || state.selected)state.replaced=true;
      else state.selected=el.files[0];
    },true);
    return input;
  }
  if (action === "probe" || action === "prepare") {
    if (videoInput()) return reply("file");
    if (site === "tomato_video" && action === "prepare") {
      const activate = exact(buttons(), ["上传视频", "选择视频", "添加视频"]);
      if (activate) { activate.click(); return reply("activated"); }
    }
    return reply("loading");
  }
  if (!data.job || job?.id !== data.job || job.replaced) return reply("different");
  const coverInput = ratio => {
    const candidates = all('input[type="file"]:enabled').filter(el => !isVideo(el) && /image|\.png|\.jpe?g/i.test(el.accept));
    const marker = ratio === "3x4" ? /竖封面|竖版|3[:：x]4|portrait|vertical/i : /横封面|横版|4[:：x]3|landscape|horizontal/i;
    return unique(candidates.filter(el => {
      const parent = el.closest('label,[class*="cover" i]') || el.parentElement;
      const info = [el.name, el.getAttribute("aria-label"), parent?.className, parent?.innerText].join(" ");
      return marker.test(info) || (data.covers.length===1 && candidates.length===1 &&
        /封面|cover/i.test(info) && !/横|竖|portrait|landscape|horizontal|vertical|[34][:：x][34]/i.test(info));
    }));
  };
  if (action === "3x4" || action === "4x3") {
    const input=coverInput(action);
    if(!input || input.files.length || [...job.covers.values()].some(c=>c.input===input))return null;
    const cover={input};
    job.covers.set(action,cover);
    input.addEventListener("change",()=>{cover.file=input.files[0];},{once:true,capture:true});
    return input;
  }

  const titleSelectors = {
    douyin: ['input[placeholder*="作品标题"]', '.semi-input[placeholder*="标题"]'],
    wechat_channels: ['input[placeholder*="短标题"]'],
    bilibili: ['.input-instance input[placeholder*="稿件标题"]'],
    baijiahao: ['[contenteditable=true][class*="contentEditable"]'],
    toutiao: ['input[placeholder*="0～30"]','input[placeholder*="0-30"]'],
    kuaishou: ['input[placeholder*="作品标题"]'],
    xiaohongshu: ['.titleInput input','input.d-text[placeholder*="标题"]'],
    tomato_video: ['input[placeholder*="视频名称"]']
  };
  const title = pick(...titleSelectors[site], 'input[placeholder*="标题"]','input[name=title]', 'textarea[placeholder*="标题"]','[contenteditable=true][data-placeholder*="标题"]');
  const desc = pick('#work-description-edit', '.zone-container [contenteditable=true]',
    '.input-editor[contenteditable=true]', '.ProseMirror[contenteditable=true]', '.ql-editor[contenteditable=true]',
    'textarea[placeholder*="简介"]','textarea[placeholder*="描述"]','textarea[name=description]',
    '[contenteditable=true][data-placeholder*="描述"]','[contenteditable=true][data-placeholder*="正文"]',
    '[contenteditable=true][role=textbox]','[contenteditable=true]');
  const description = desc !== title ? desc : null;
  const uploading = /上传中|正在上传|转码中|视频处理中|正在处理视频|正在转码/.test(pageText) ||
    all('progress,[role=progressbar]').some(el => shown(el) && Number(el.getAttribute("aria-valuenow") || el.value || 0) < Number(el.getAttribute("aria-valuemax") || el.max || 100));
  if (has(/上传失败|文件格式不支持|转码失败|视频格式错误/)) return reply("rejected");
  if (action === "progress") {
    if (uploading) return reply("uploading");
    return reply(title || description ? "editor" : "loading");
  }
  const write = (el, value) => {
    if (!el) return;
    el.focus();
    if (el.isContentEditable) {
      const selection = el.ownerDocument.getSelection();
      selection.selectAllChildren(el);
      if (!el.ownerDocument.execCommand("insertText",false,value)) el.innerText = value;
    } else {
      const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto,"value").set.call(el, value);
    }
    el.dispatchEvent(new InputEvent("input",{bubbles:true,composed:true,inputType:"insertText",data:value}));
    el.dispatchEvent(new Event("change",{bubbles:true}));
    el.blur();
  };
  const valueOf = el => el?.isContentEditable ? el.innerText : el?.value;
  const blurb = [(!title || site === "wechat_channels") ? data.title : "",data.description,
    data.tags.map(t => "#" + t).join(" ")].filter(Boolean).join("\n");
  const headline = site === "wechat_channels" ? Array.from(data.title).slice(0,16).join("") : data.title;
  if (action === "fill") {
    job.previous = new Set([...job.previous,...results.map(text)]);
    job.filled=true;
    if (title) write(title,headline);
    if (description && blurb) write(description,blurb);
    return reply("filled");
  }

  const ai = /^(?:本作品|作品|内容|该内容|视频|笔记)?(?:由|为|含有|含|包含|部分由|使用)?(?:AI|人工智能)(?:工具)?(?:生成|制作|合成|辅助创作|生成或合成|生成合成)(?:内容|技术|素材)?$/i;
  const none = /^(?:无需添加自主声明|无需声明|无标注|无声明|不添加声明|不涉及以上声明)$/;
  const desired=data.statement==="none"?none:ai;
  const declarations = () => all('label,[role=option],[role=radio],[role=checkbox],.semi-select-option,.d-option,.bcc-select-option,.cheetah-select-item-option,[class*="declaration" i] [class*="option" i]').filter(el => shown(el) && (ai.test(text(el))||none.test(text(el))));
  const declareSelect = () => pick('select[name*="statement" i]','select[aria-label*="声明"]');
  const declarationInput=()=>unique(all('input[placeholder*="声明"]').filter(shown));
  const declared = () => {
    const select=declareSelect();
    if(select)return !!select.selectedOptions[0] && desired.test(text(select.selectedOptions[0]));
    const selected=declarations().filter(el => el.matches('[aria-checked=true],[aria-selected=true],.selected,.checked') || el.querySelector("input:checked")).map(text);
    const visible=all('input[placeholder*="声明"],[class*=statement i] [class*=value i],[class*=declaration i] [class*=value i],.semi-select-selection-text,.d-select-selection-item,.d-select-placeholder')
      .filter(shown).map(el=>compact(el.value || text(el)));
    const values=selected.concat(visible);
    if(data.statement!=="none")return values.some(s=>ai.test(s));
    if(values.some(s=>ai.test(s)))return false;
    if(values.some(s=>none.test(s)))return true;
    // If there is a declaration control, require proof of the requested
    // choice. Do not silently keep an unrelated or default selection.
    return !declarationInput() && !declarations().some(el=>none.test(text(el))) &&
      !/请选择自主声明|添加自主声明|请选择创作声明/.test(pageText);
  };
  if (action === "declare") {
    const dialog = all('[role=dialog],.semi-modal,.cheetah-modal').find(el => shown(el) && /声明/.test(text(el)));
    if (declared()) {
      const ok = dialog && exact(Array.from(dialog.querySelectorAll("button")).filter(shown),["确认","确定"]);
      if (ok) {ok.click();return reply("changed");}
      return reply("done");
    }
    const select = declareSelect();
    const option = select && unique(Array.from(select.options).filter(el => !el.disabled && desired.test(text(el))));
    if (option) {
      select.value=option.value;
      select.dispatchEvent(new Event("change",{bubbles:true}));
      return reply("changed");
    }
    const choice=unique(declarations().filter(el=>desired.test(text(el))));
    const trigger=exact(all('button,[role=combobox],.semi-select,.d-select-placeholder,.bcc-select,.cheetah-select-selector,span').filter(shown),
      ["添加自主声明","请选择自主声明","自主声明","添加内容类型声明","请选择创作声明","创作声明","作品声明","作者声明"]);
    const target=choice || (!dialog && (trigger || declarationInput()?.parentElement));
    if (target) {target.click();return reply("changed");}
    return reply("missing");
  }
  if (action !== "confirm") return reply("unknown");
  const readable = (el,expected) => !!el && (valueOf(el) || "").replace(/\r\n/g,"\n").trim() === expected.trim();
  if ((!title && !description) || title && !readable(title,headline) ||
      (blurb || description) && !readable(description,blurb)) return reply("fields");
  if (!declared()) return reply("statement");
  if (data.covers.some(ratio => {
    const saved=job.covers.get(ratio);
    return !saved?.file || saved.input!==coverInput(ratio) || saved.input.files[0]!==saved.file;
  })) return reply("cover");
  if (data.mode === "assist") return reply("assist");
  if (uploading) return reply("busy");
  if (all('[role=dialog],.semi-modal,.cheetah-modal').some(shown)) return reply("button");
  const publishLabels = {
    douyin:["发布","立即发布"], wechat_channels:["发表","发布"], bilibili:["立即投稿","投稿"],
    baijiahao:["发布"],toutiao:["发布","立即发布"],kuaishou:["发布","立即发布"],
    xiaohongshu:["发布","立即发布"],tomato_video:["发布","提交发布"]
  };
  const labels = data.mode==="draft" ? ["存草稿","保存草稿","存为草稿","保存至草稿箱"] :
    data.mode==="publish" ? publishLabels[site] : [];
  const commit = exact(buttons(),labels);
  if (!commit || commit.disabled || commit.getAttribute("aria-disabled")==="true" || /disabled/.test(commit.className)) return reply("button");
  const ready = /上传成功|上传完成|转码完成|视频已上传|重新上传|更换视频|重新选择视频/.test(pageText) ||
    all("video").some(el => el.readyState>=1 && el.duration>0);
  if (!ready) return reply("busy");
  const current=videoInput()?.files?.[0];
  if (!job.selected || current && current!==job.selected) return reply("different");
  if (job.clicked || results.length) return reply("button");
  job.clicked=true;
  commit.click();
  return reply("clicked");
}
