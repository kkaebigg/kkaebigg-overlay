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

const PANES = ["update", "config", "alarm", "listedit"];

function selectTab(name) {
  if (PANES.indexOf(name) < 0) name = "update";
  document.querySelectorAll(".stab").forEach((b) => {
    const on = b.dataset.tab === name;
    b.classList.toggle("on", on);
    b.setAttribute("aria-selected", on ? "true" : "false");
  });
  PANES.forEach((p) => {
    const pane = el("pane-" + p);
    if (pane) pane.hidden = p !== name;
  });
  if (name === "alarm") loadAlarm();
  if (name === "listedit") mountListEdit();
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

// --- 알람 설정 ---
// 표의 칸: 이른 시점(왼쪽)부터. 10분 전이 가장 이른 시각.
const LEAD_COLS = [
  { v: 10, label: "10분 전" },
  { v: 5, label: "5분 전" },
  { v: 3, label: "3분 전" },
  { v: 1, label: "1분 전" },
  { v: 0, label: "시작" },
];
const VOICE_OPTS = [
  { v: "ruri", label: "루리" },
  { v: "geonwoo", label: "건우" },
];
const DAY_NAMES = ["월", "화", "수", "목", "금", "토", "일"];
let alarmCfg = null;
let alarmRules = []; // get_alarm_rules: [{id,title,voice,days,hour,min}]
let alarmLoaded = false;
let listeditMounted = false;

function curVoiceName() {
  const vn = document.querySelector("#alarm-voicename .chip.on");
  return vn && vn.dataset.voice === "geonwoo" ? "geonwoo" : "ruri";
}

// 설정 표에서 규칙별 켜진 몇 분 전 목록을 모은다. 줄은 전부(빈 줄은 빈 배열).
function collectAlarm() {
  const rules = {};
  alarmRules.forEach((r) => (rules[r.id] = []));
  document.querySelectorAll("#alarm-table .altab-cell").forEach((cb) => {
    const id = cb.dataset.id;
    if (!rules[id]) rules[id] = [];
    if (cb.checked) rules[id].push(Number(cb.dataset.lead));
  });
  return {
    master: el("alarm-master").checked,
    popup: el("alarm-popup").checked,
    voice: el("alarm-voice").checked,
    volume: Number(el("alarm-volume").value),
    voice_name: curVoiceName(),
    rules,
  };
}

function dayTimeLabel(r) {
  const d = (r.days || []).map((x) => DAY_NAMES[x] || "").join("");
  const t = String(r.hour).padStart(2, "0") + ":" + String(r.min).padStart(2, "0");
  return d + " " + t;
}

// 그 줄에서 켜진 가장 이른 시점(가장 큰 lead)의 멘트, 없으면 시작(0) 멘트를 현재 목소리·음량으로.
function playRow(r) {
  const m = window.KKAlarmAudio;
  if (!m || !m.clips) return;
  const on = [];
  document.querySelectorAll('.altab-cell[data-id="' + r.id + '"]').forEach((cb) => {
    if (cb.checked) on.push(Number(cb.dataset.lead));
  });
  const lead = on.length ? Math.max.apply(null, on) : 0;
  const byName = m.clips[r.voice];
  if (!byName) return;
  const byLead = byName[String(lead)];
  if (!byLead) return;
  const url = byLead[curVoiceName()] || byLead[m.default];
  if (!url) return;
  try {
    const a = new Audio(url);
    a.volume = Math.max(0, Math.min(1, Number(el("alarm-volume").value)));
    a.play();
  } catch (e) {}
}

async function saveAlarm() {
  try {
    alarmCfg = await invoke("set_alarm_config", { cfg: collectAlarm() });
  } catch (e) {}
}

// 줄 머리 체크(전체 켜기)의 상태를 그 줄 칸들로 갱신: 전부=체크, 일부=중간, 없음=해제.
function updateRowHead(id) {
  const head = document.querySelector('.altab-rowtoggle[data-id="' + id + '"]');
  if (!head) return;
  const cells = Array.prototype.slice.call(document.querySelectorAll('.altab-cell[data-id="' + id + '"]'));
  const on = cells.filter((c) => c.checked).length;
  head.checked = on === cells.length && cells.length > 0;
  head.indeterminate = on > 0 && on < cells.length;
  head.setAttribute("aria-checked", head.indeterminate ? "mixed" : head.checked ? "true" : "false");
}

// 5×5 멘트 표를 만든다. 줄=규칙, 칸=몇 분 전. 줄 머리 체크로 줄 전체, 칸 체크로 개별.
function buildAlarmTable() {
  const box = el("alarm-table");
  if (!box) return;
  box.textContent = "";
  const rulesMap = alarmCfg.rules || {};
  const table = document.createElement("table");
  table.className = "altab";

  const thead = document.createElement("thead");
  const htr = document.createElement("tr");
  const corner = document.createElement("th");
  corner.className = "altab-corner";
  corner.scope = "col";
  corner.textContent = "멘트";
  htr.appendChild(corner);
  LEAD_COLS.forEach((c) => {
    const th = document.createElement("th");
    th.scope = "col";
    th.className = "altab-colhead";
    th.textContent = c.label;
    htr.appendChild(th);
  });
  const pth = document.createElement("th");
  pth.scope = "col";
  pth.className = "altab-playhead";
  pth.setAttribute("aria-label", "들어보기");
  htr.appendChild(pth);
  thead.appendChild(htr);
  table.appendChild(thead);

  const tbody = document.createElement("tbody");
  alarmRules.forEach((r) => {
    const sel = rulesMap[r.id] || [];
    const tr = document.createElement("tr");

    const rh = document.createElement("th");
    rh.scope = "row";
    rh.className = "altab-rowhead";
    const toggle = document.createElement("input");
    toggle.type = "checkbox";
    toggle.className = "altab-rowtoggle";
    toggle.dataset.id = r.id;
    toggle.setAttribute("aria-label", r.title + " 전체 켜기");
    toggle.addEventListener("change", () => {
      document.querySelectorAll('.altab-cell[data-id="' + r.id + '"]').forEach((cb) => {
        cb.checked = toggle.checked;
      });
      updateRowHead(r.id);
      saveAlarm();
    });
    const txt = document.createElement("span");
    txt.className = "altab-rowtext";
    const name = document.createElement("span");
    name.className = "altab-rowname";
    name.textContent = r.title;
    const sub = document.createElement("span");
    sub.className = "altab-rowsub";
    sub.textContent = dayTimeLabel(r);
    txt.appendChild(name);
    txt.appendChild(sub);
    rh.appendChild(toggle);
    rh.appendChild(txt);
    tr.appendChild(rh);

    LEAD_COLS.forEach((c) => {
      const td = document.createElement("td");
      td.className = "altab-td";
      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.className = "altab-cell";
      cb.dataset.id = r.id;
      cb.dataset.lead = String(c.v);
      cb.checked = sel.indexOf(c.v) >= 0;
      cb.setAttribute("aria-label", r.title + " " + c.label);
      cb.addEventListener("change", () => {
        updateRowHead(r.id);
        saveAlarm();
      });
      td.appendChild(cb);
      tr.appendChild(td);
    });

    const ptd = document.createElement("td");
    ptd.className = "altab-td altab-playcell";
    const play = document.createElement("button");
    play.type = "button";
    play.className = "altab-play";
    play.textContent = "▶";
    play.setAttribute("aria-label", r.title + " 들어보기");
    play.addEventListener("click", () => playRow(r));
    ptd.appendChild(play);
    tr.appendChild(ptd);

    tbody.appendChild(tr);
  });
  table.appendChild(tbody);
  box.appendChild(table);

  alarmRules.forEach((r) => updateRowHead(r.id));
}

function renderAlarm() {
  if (!alarmCfg) return;
  el("alarm-master").checked = alarmCfg.master;
  el("alarm-popup").checked = alarmCfg.popup;
  el("alarm-voice").checked = alarmCfg.voice;
  el("alarm-volume").value = alarmCfg.volume;

  buildAlarmTable();

  const vbox = el("alarm-voicename");
  vbox.textContent = "";
  const curV = alarmCfg.voice_name === "geonwoo" ? "geonwoo" : "ruri";
  VOICE_OPTS.forEach((o) => {
    const chip = document.createElement("button");
    chip.type = "button";
    chip.className = "chip" + (o.v === curV ? " on" : "");
    chip.dataset.voice = o.v;
    chip.textContent = o.label;
    chip.setAttribute("aria-pressed", o.v === curV ? "true" : "false");
    chip.addEventListener("click", () => {
      vbox.querySelectorAll(".chip").forEach((c) => {
        const on = c === chip;
        c.classList.toggle("on", on);
        c.setAttribute("aria-pressed", on ? "true" : "false");
      });
      saveAlarm();
    });
    vbox.appendChild(chip);
  });
}

async function loadAlarm() {
  if (alarmLoaded) return;
  try {
    alarmRules = await invoke("get_alarm_rules");
    alarmCfg = await invoke("get_alarm_config");
    alarmLoaded = true;
    renderAlarm();
  } catch (e) {}
}

let listeditApi = null;
function mountListEdit() {
  const root = el("listedit-root");
  if (!root || listeditMounted) return;
  if (window.KKListEdit && typeof window.KKListEdit.mount === "function") {
    listeditMounted = true;
    try {
      listeditApi = window.KKListEdit.mount(root, {
        getState: () => invoke("get_state"),
        setVisible: (id, value) => invoke("set_visibility", { id, value }),
        saveItem: (item) => invoke("save_custom_item", { item }),
        deleteItem: (id) => invoke("delete_custom_item", { id }),
        restoreDefaults: () => invoke("restore_default_items"),
      });
    } catch (e) {
      listeditMounted = false;
    }
  }
}

function updateTilePreview(px) {
  const img = el("tile-size-prev-img");
  if (!img) return;
  const v = Math.max(40, Math.min(128, Number(px) || 64));
  img.style.width = v + "px";
  img.style.height = v + "px";
}
// 미리보기 그림이 투명도 막대에도 바로 반응.
function updateTilePrevOpacity(val) {
  const img = el("tile-size-prev-img");
  if (!img) return;
  const v = Number(val);
  img.style.opacity = String(Number.isNaN(v) ? 1 : Math.max(0.2, Math.min(1, v)));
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
  const topacity = Number(state.tile_opacity);
  el("tile-opacity").value = Number.isNaN(topacity) ? 1 : topacity;
  updateTilePrevOpacity(topacity);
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
  el("tile-opacity").addEventListener("input", (e) => {
    updateTilePrevOpacity(e.target.value);
    invoke("preview_tile_opacity", { value: Number(e.target.value) });
  });
  el("tile-opacity").addEventListener("change", async (e) => {
    const v = await invoke("set_tile_opacity", { value: Number(e.target.value) });
    if (state) state.tile_opacity = v;
    el("tile-opacity").value = v;
  });
  el("btn-reset-tile").addEventListener("click", () => invoke("reset_tile_pos"));
  el("alarm-master").addEventListener("change", saveAlarm);
  el("alarm-popup").addEventListener("change", saveAlarm);
  el("alarm-voice").addEventListener("change", saveAlarm);
  el("alarm-volume").addEventListener("change", saveAlarm);
  el("alarm-preview").addEventListener("click", () => invoke("preview_alarm"));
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
  // 본체에서 목록이 바뀌면(사용자 항목 추가/삭제·숨김 변경 등) 목록 편집 화면도 새로 그린다.
  await listen("tasks-updated", () => {
    if (listeditApi && typeof listeditApi.refresh === "function") listeditApi.refresh();
  });
}

window.addEventListener("DOMContentLoaded", init);
