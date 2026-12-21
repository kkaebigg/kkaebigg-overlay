"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const el = (id) => document.getElementById(id);

let state = null;
let status = { kind: "idle" };

function vparse(s) {
  const m = String(s || "").replace(/^v/i, "").split(".").map((x) => parseInt(x, 10) || 0);
  return [m[0] || 0, m[1] || 0, m[2] || 0];
}
function vnewer(a, b) {
  const x = vparse(a), y = vparse(b);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}

function selectTab(name) {
  document.querySelectorAll(".stab").forEach((b) => {
    const on = b.dataset.tab === name;
    b.classList.toggle("on", on);
    b.setAttribute("aria-selected", on ? "true" : "false");
  });
  el("pane-update").hidden = name !== "update";
  el("pane-config").hidden = name !== "config";
}

function renderStatus() {
  const btn = el("upd-btn");
  const pct = el("upd-pct");
  const k = status.kind;
  document.body.classList.toggle("has-update", k === "available" || k === "downloading");
  pct.hidden = true;
  if (k === "idle" || k === "checking") {
    btn.textContent = "확인 중…";
    btn.disabled = true;
  } else if (k === "up_to_date") {
    btn.textContent = "최신 버전";
    btn.disabled = true;
  } else if (k === "available") {
    btn.textContent = "업데이트";
    btn.disabled = false;
  } else if (k === "downloading") {
    btn.textContent = "업데이트 중…";
    btn.disabled = true;
    const p = Number(status.percent) || 0;
    if (p < 100) {
      pct.hidden = false;
      pct.textContent = p + "%";
    }
  } else if (k === "error") {
    btn.textContent = "다시 시도";
    btn.disabled = false;
  }
}

function renderChangelog(cl) {
  const box = el("upd-log");
  box.textContent = "";
  const entries = (cl && cl.entries) || [];
  if (!entries.length) {
    const p = document.createElement("p");
    p.className = "note";
    p.textContent = "업데이트 내역이 없습니다.";
    box.appendChild(p);
    el("upd-last").textContent = "";
    return;
  }
  entries.forEach((e) => {
    const wrap = document.createElement("div");
    wrap.className = "cl-entry";
    const head = document.createElement("div");
    head.className = "cl-head";
    const v = document.createElement("span");
    v.className = "cl-ver";
    v.textContent = (/^v/i.test(e.version) ? e.version : "v" + e.version) + (e.date ? " · " + e.date : "");
    head.appendChild(v);
    if (state && vnewer(e.version, state.version)) {
      const nb = document.createElement("span");
      nb.className = "cl-new";
      nb.textContent = "NEW";
      head.appendChild(nb);
    }
    wrap.appendChild(head);
    if (e.items && e.items.length) {
      const ul = document.createElement("ul");
      ul.className = "cl-items";
      e.items.forEach((t) => {
        const li = document.createElement("li");
        li.textContent = t;
        ul.appendChild(li);
      });
      wrap.appendChild(ul);
    }
    box.appendChild(wrap);
  });
  const first = entries[0];
  el("upd-last").textContent = first && first.date ? "최근 업데이트 " + first.date : "";
}

async function loadChangelog() {
  try {
    renderChangelog(await invoke("get_changelog"));
  } catch (e) {
  }
}

function updateTilePreview(px) {
  const img = el("tile-size-prev-img");
  if (!img) return;
  const v = Math.max(40, Math.min(128, Number(px) || 64));
  img.style.width = v + "px";
  img.style.height = v + "px";
}

function syncConfig() {
  if (!state) return;
  el("upd-cur-ver").textContent = "깨비지지 " + (state.version_label || "");
  el("opacity").value = state.opacity;
  el("always-top").checked = state.always_on_top;
  el("no-activate").checked = state.no_activate;
  el("autostart").checked = state.autostart;
  el("hotkey").value = state.hotkey;
  const side = state.shop_side === "right" ? "right" : "left";
  document.querySelectorAll('input[name="shop-side"]').forEach((r) => {
    r.checked = r.value === side;
  });
  const size = Number(state.tile_size) || 64;
  el("tile-size").value = size;
  updateTilePreview(size);
  const mode = state.overlay_mode === "inside" ? "inside" : "outside";
  document.querySelectorAll('input[name="overlay-mode"]').forEach((r) => {
    r.checked = r.value === mode;
  });
}

async function refreshState() {
  state = await invoke("get_state");
  syncConfig();
}

function wire() {
  document.querySelectorAll(".stab").forEach((b) => {
    b.addEventListener("click", () => selectTab(b.dataset.tab));
  });
  el("sbtn-close").addEventListener("click", () => invoke("close_settings"));
  el("sbtn-quit").addEventListener("click", () => invoke("quit_app"));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      invoke("close_settings");
    }
  });

  el("upd-btn").addEventListener("click", () => {
    if (status.kind === "available") invoke("start_update");
    else if (status.kind === "error") invoke("check_update");
  });

  el("opacity").addEventListener("input", (e) => invoke("preview_opacity", { value: Number(e.target.value) }));
  el("opacity").addEventListener("change", async (e) => {
    const v = await invoke("set_opacity", { value: Number(e.target.value) });
    if (state) state.opacity = v;
  });
  document.querySelectorAll('input[name="shop-side"]').forEach((r) => {
    r.addEventListener("change", (e) => {
      if (!e.target.checked) return;
      if (state) state.shop_side = e.target.value;
      invoke("set_shop_side", { value: e.target.value });
    });
  });
  document.querySelectorAll('input[name="overlay-mode"]').forEach((r) => {
    r.addEventListener("change", async (e) => {
      if (!e.target.checked) return;
      const v = await invoke("set_overlay_mode", { value: e.target.value });
      if (state) state.overlay_mode = v;
    });
  });
  el("tile-size").addEventListener("input", (e) => updateTilePreview(e.target.value));
  el("tile-size").addEventListener("change", async (e) => {
    const v = await invoke("set_tile_size", { value: Number(e.target.value) });
    if (state) state.tile_size = v;
    el("tile-size").value = v;
    updateTilePreview(v);
  });
  el("btn-reset-tile").addEventListener("click", () => invoke("reset_tile_pos"));
  el("always-top").addEventListener("change", (e) => invoke("set_always_on_top", { value: e.target.checked }));
  el("no-activate").addEventListener("change", async (e) => {
    try {
      await invoke("set_no_activate", { value: e.target.checked });
    } catch (err) {
      e.target.checked = !e.target.checked;
    }
  });
  el("autostart").addEventListener("change", async (e) => {
    try {
      await invoke("set_autostart", { value: e.target.checked });
    } catch (err) {
      e.target.checked = !e.target.checked;
    }
  });
  el("btn-hotkey").addEventListener("click", async () => {
    const msg = el("hotkey-msg");
    try {
      await invoke("set_hotkey", { value: el("hotkey").value.trim() });
      msg.hidden = false;
      msg.textContent = "적용됨.";
    } catch (err) {
      msg.hidden = false;
      msg.textContent = "등록 실패: " + err;
    }
  });
}

async function init() {
  wire();
  selectTab("update");
  for (let i = 0; i < 40; i++) {
    try {
      await refreshState();
      break;
    } catch (e) {
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  try {
    status = await invoke("get_update_status");
  } catch (e) {
    status = { kind: "idle" };
  }
  renderStatus();
  await loadChangelog();

  await listen("update-status", (ev) => {
    status = ev.payload || { kind: "idle" };
    renderStatus();
  });
  await listen("update-available", (ev) => {
    if (state) state.update_available = !!ev.payload;
  });
  await listen("changelog-updated", () => loadChangelog());
}

window.addEventListener("DOMContentLoaded", init);
