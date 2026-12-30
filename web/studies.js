"use strict";

function createStudyLibrary({studio, restore, removed, isBusy}) {
  const modal = document.querySelector("#st-studies");
  const filter = modal.querySelector("input");
  const catalog = modal.querySelector(".sk-records");
  const message = modal.querySelector("[role=status]");
  const esc = escapeHtml;
  let items = [];

  function render() {
    const query = filter.value.trim().toLowerCase();
    const visible = items.filter(item =>
      [item.name, item.summary, ...item.titles].join(" ").toLowerCase().includes(query));
    catalog.innerHTML = visible.map(item => `<article data-id="${esc(item.id)}">
      <div class="st-row"><strong>${esc(item.name)}</strong><small>${esc(shortDate(item.saved_at))} · ${item.titles.length} 条</small></div>
      <p>${esc(item.summary)}</p>
      <small>${esc(item.titles.slice(0, 3).join(" / "))}${item.titles.length > 3 ? " …" : ""}</small>
      <footer class="st-row"><button class="mini-button publish" data-study="open">打开复述</button>
        <button class="text-button" data-study="delete">删除记录</button></footer>
    </article>`).join("") || `<p class="st-blank">${items.length ? "没有符合条件的记录。" :
      "还没有保存过复述。AI 分析完成后，点「保存复述」就能留在这里。"}</p>`;
  }

  async function run(fn) {
    message.hidden = true;
    modal.inert = true;
    try {
      await fn();
    } catch (e) {
      message.hidden = false;
      message.textContent = e.message;
    } finally {
      modal.inert = false;
    }
  }

  function open() {
    if (isBusy()) return showToast("请等待当前操作完成。", true);
    filter.value = "";
    catalog.textContent = "正在加载复述记录…";
    modal.showModal();
    return run(async () => {
      items = await studio("studies");
      render();
    });
  }

  filter.oninput = render;
  modal.querySelector("[data-dismiss]").onclick = () => modal.close();
  document.querySelectorAll("[data-studies]").forEach(button => button.onclick = open);
  catalog.onclick = event => {
    const button = event.target.closest("[data-study]");
    if (!button) return;
    const id = button.closest("article").dataset.id;
    run(async () => {
      if (button.dataset.study === "delete") {
        if (!confirm("删除这条复述记录？原片、当前草稿、Skill 和成片都会保留。")) return;
        await studio("studies/" + id, {}, "DELETE");
        items = items.filter(item => item.id !== id);
        removed(id);
        render();
      } else {
        const row = await studio("studies/" + id);
        if (modal.open && await restore(row)) modal.close();
      }
    });
  };
  return {open};
}
