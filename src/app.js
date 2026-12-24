// 글자는 textContent 로만 넣고, 내용이 바뀐 줄만 다시 그린다(누르는 중인 줄 보존).
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const SVG_NS = "http://www.w3.org/2000/svg";
const PLABEL = { daily: "오늘", weekly: "이번주", monthly: "이번달" };
const TABS = ["daily", "weekly", "monthly"];
const TAB_PERIODS = { daily: ["daily"], weekly: ["weekly", "biweekly"], monthly: ["monthly"] };
const WDAY = ["월", "화", "수", "목", "금", "토", "일"];
const KST = 9 * 3600000;
const DAY = 86400000;

const dot = (x, y, r) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`;
const ICONS = {
  scroll: [["M6 6h12v12H6z", "#e9d3a1"], ["M4 3.5h16v4H4zM4 16.5h16v4H4z", "#b5783c"], ["M9 10.5h6M9 13.5h4", "", "#8a5a2b", 1.5]],
  gift: [["M4 10h16v10H4z", "#b8402f"], ["M3 6.5h18V11H3z", "#db5a43"], ["M10.5 6.5h3V20h-3z", "#f3c65a"]],
  house: [["M6 11h12v9H6z", "#d9b26a"], ["M2.5 11.5L12 4l9.5 7.5z", "#c94a38"], ["M10.5 14.5h3V20h-3z", "#5a3b22"]],
  paw: [[dot(6, 11, 2.2) + dot(10, 7, 2.3) + dot(14.5, 7, 2.3) + dot(18.3, 11, 2.2), "#f3c65a"], ["M12.200 11c3 0 5.300 3 5.300 5.700 0 3.500-3 2.800-5.300 2.800s-5.300.7-5.300-2.800C6.900 14 9.200 11 12.200 11z", "#e0a33e"]],
  letter: [["M5 4h14v16H5z", "#f0e2c4"], ["M8 8h8M8 11.500h8M8 15h3", "", "#a98a5a", 1.500], [dot(15, 16, 2.600), "#d5483a"]],
  book: [["M5 4h12a2 2 0 0 1 2 2v14H7a2 2 0 0 1-2-2z", "#b23a3a"], ["M7 17.500h12V20H7a1.250 1.250 0 0 1 0-2.500z", "#f0e2c4"], ["M12 7l2.500 3.200-2.500 3.200-2.500-3.200z", "#f3c65a"]],
  mountain: [["M9 20l6.500-12L22 20z", "#4f7f5f"], ["M2 20L8.500 8 15 20z", "#7fb58a"], ["M8.500 8l2.200 4-2.200-.8-2.200.8z", "#eef6ef"]],
  cave: [["M3 20c0-9 4-15 9-15s9 6 9 15z", "#7a7f99"], ["M8 20c0-5 1.500-8 4-8s4 3 4 8z", "#15171c"], [dot(10.800, 16, 0.700) + dot(13.200, 16, 0.700), "#f3c65a"]],
  gate: [["M5 11h3v9H5zM16 11h3v9h-3z", "#b5553f"], ["M7 12h10v2.500H7z", "#d9b26a"], ["M2 10l10-6 10 6-1 2H3z", "#5b7db8"]],
  tree: [["M10.500 16h3v5h-3z", "#9a6a3f"], ["M12 8l7 9H5z", "#3f8a5c"], ["M12 3l5 7H7z", "#62b482"]],
  horn: [["M7.500 11.500C3.500 10.500 3 6.500 4 3c1 3 3 4.500 6 5.200zM16.500 11.500c4-1 4.500-5 3.500-8.500-1 3-3 4.500-6 5.200z", "#f0d9a8"], ["M6.500 10.500C7.500 8.500 9.800 8 12 8s4.500.5 5.500 2.500V15L12 21l-5.500-6z", "#d5483a"], ["M8.500 12.300l2.700 1.200-2.700.8zM15.500 12.300l-2.700 1.200 2.700.8z", "#ffe59a"]],
  chest: [["M3 11h18v9H3z", "#a9682f"], ["M3 11c0-4 2-6 5-6h8c3 0 5 2 5 6z", "#c98441"], ["M3 10.300h18v2H3z", "#f0c04f"], ["M10.500 9.800h3v4.700h-3z", "#fbe7a1"]],
  flower: [[dot(12, 7, 3.400) + dot(16.800, 10.500, 3.400) + dot(15, 16, 3.400) + dot(9, 16, 3.400) + dot(7.200, 10.500, 3.400), "#f29bb0"], [dot(12, 12, 2.600), "#ffd976"]],
  swords: [["M5 4l11.500 11.500M19 4L7.500 15.500", "", "#cfd9e8", 2.400], ["M14 18l4.500-4.500M10 18l-4.500-4.500", "", "#e0a84a", 2.200], ["M17 17l3 3M7 17l-3 3", "", "#a9744a", 2.400]],
  tower: [["M7 9h10v11H7z", "#8c93a8"], ["M4.500 10L12 3l7.500 7z", "#6c7fc0"], ["M10.500 15h3v5h-3z", "#343a4d"], ["M11 11.500h2v2h-2z", "#ffe59a"]],
  flag: [["M6 3v18", "", "#d9b26a", 2], ["M7 4h13l-3 4 3 4H7z", "#d5483a"]],
  leaf: [["M5 19C4 10 10 4 20 4c0 10-6 16-15 15z", "#4fa37c"], ["M5 19L15 9", "", "#c7ecd9", 1.500]],
  portal: [[dot(12, 12, 9), "#6e56c8"], [dot(12, 12, 6.200), "#a48cf0"], ["M12 7l1.400 3.600L17 12l-3.600 1.400L12 17l-1.400-3.600L7 12l3.600-1.400z", "#ffffff"]],
  flame: [["M12 2.500c1 4.500 6 6.500 6 11.500a6 6 0 0 1-12 0c0-3 2-4 2.500-6.500C10.500 8.500 11.500 6 12 2.500z", "#4e8fe0"], ["M12 12c.6 2 3 2.700 3 5a3 3 0 0 1-6 0c0-2 2.400-2.800 3-5z", "#c9e7ff"]],
  star: [["M12 3.500l2.600 5.300 5.900.9-4.200 4.100 1 5.800L12 16.800l-5.300 2.800 1-5.800L3.500 9.700l5.900-.9z", "#f3c65a"]],
  gem: [["M7 4h10l4 5-9 11L3 9z", "#37a883"], ["M8.500 9h7L12 20z", "#74dcb8"], ["M7 4h10l-1.500 5h-7z", "#a5f0d6"]],
  token: [[dot(12, 12, 9), "#5e4a7a"], [dot(12, 12, 7), "#8a6fb0"], ["M12 7l5 5-5 5-5-5z", "#f29bb0"]],
  orb: [[dot(12, 12, 8.500), "#e2702b"], [dot(12, 12, 5.800), "#f7a23c"], [dot(10, 10, 2), "#ffe3a0"]],
  berry: [["M12 8c-3-1-4-3-4-5 3 0 4 1 4 2.500C12 4 13 3 16 3c0 2-1 4-4 5z", "#5fa777"], [dot(8, 11, 3) + dot(16, 11, 3) + dot(12, 18, 3), "#b5325a"], [dot(12, 11, 3) + dot(10, 15, 3) + dot(14.500, 15, 3), "#dc5a82"]],
  blackcoin: [[dot(12, 12, 9), "#6a6f80"], [dot(12, 12, 7), "#33363f"], ["M9.500 9.500h5v5h-5z", "#f0c04f"]],
  coin: [[dot(12, 12, 9), "#c98a24"], [dot(12, 12, 7), "#f5c64e"], ["M9.500 9.500h5v5h-5z", "#a86e17"]],
  pouch: [["M9 8c-3.500 3-5 6-5 8.500C4 19.500 6.500 21 12 21s8-1.500 8-4.500c0-2.500-1.500-5.500-5-8.500z", "#b8402f"], ["M9 8L7 3.500 12 5l5-1.500L15 8z", "#db5a43"], ["M8.300 7.300h7.400v2H8.300z", "#f3c65a"]],
  pot: [["M9.500 6c0-1.500 1.500-1.500 1.500-3M13.500 6c0-1.500 1.500-1.500 1.500-3", "", "#e9ddfb", 1.500], ["M5 10h14l-1.500 8a2.500 2.500 0 0 1-2.500 2H9a2.500 2.500 0 0 1-2.500-2z", "#8a6fb0"], ["M4 8h16v3H4z", "#b79ae0"]],
  shield: [["M12 3l8 3v6c0 5-4 8-8 9z", "#4a6fa8"], ["M12 3v18c-4-1-8-4-8-9V6z", "#7ba0d8"], ["M12 8l1.300 2.700 2.900.4-2.100 2 .5 2.900-2.600-1.400L9.400 16l.5-2.900-2.100-2 2.900-.4z", "#ffe59a"]],
  charm: [["M7 3h10v18H7z", "#f3d878"], ["M12 6v12M9.500 9h5M9.500 13h5", "", "#c2342b", 1.600]],
  dolgate: [
    ["M4 21V10a8 8 0 0 1 16 0v11Z", "#8f94a1"],
    ["M7.5 21V11a4.5 4.5 0 0 1 9 0v10Z", "#14161b"],
    ["M4 14.5h3.5M16.5 14.5H20M4 18h3.5M16.5 18H20", "", "#656b7a", 1.1],
    ["M9.2 4.6l1 2M14.8 4.6l-1 2M12 3.4v2.2", "", "#656b7a", 1.1],
  ],
};
const ICON_BY_ID = {
  "d-mission": "scroll", "d-guildbox": "gift", "d-guild-agit": "house", "d-divine": "paw", "w-mission": "letter", "w-practice-log": "book",
  "d-timedungeon": "mountain", "d-secretden": "cave", "d-fieldboss": "horn", "d-raid": "chest", "d-interserver": "flower",
  "d-event-dokkaebi": "dolgate", "w-fairy-dungeon": "tree", "w-tower": "tower", "w-guildwar": "flag", "w-labyrinth": "leaf",
  "d-duel": "swords", "w-domination": "portal", "b-assembly": "flame",
};
const ICON_BY_SHOP = {
  fairy: "gem", interserver: "token", dan: "orb", bokbun: "berry", black: "blackcoin", gold: "coin", growth: "coin",
  guild: "pouch", yeondan: "pot", duel: "shield", skill: "charm",
};
const ICON_BY_GROUP = { mission: "scroll", dungeon: "mountain", guild: "flag", event: "star", shop: "pouch" };
const CHECK = ["M5 12.5l4.5 4.5L19 7.5"];

function svgFrom(paths) {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    svg.appendChild(p);
  }
  return svg;
}
function pictureFrom(parts) {
  const svg = svgFrom([]);
  for (const [d, fill, stroke, width] of parts) {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    p.setAttribute("fill", fill || "none");
    p.setAttribute("stroke", stroke || "none");
    if (width) p.setAttribute("stroke-width", width);
    svg.appendChild(p);
  }
  return svg;
}
function iconKey(it) {
  const shop = /^[dwbm]-shop-(.+)$/.exec(it.id);
  return ICON_BY_ID[it.id] || (shop && ICON_BY_SHOP[shop[1]]) || ICON_BY_GROUP[it.group] || "scroll";
}

const ICON_ORIGIN = "https://kkaebigg.com";
const remoteIcons = new Map();
function iconInto(box, r) {
  const ok = typeof r.icon === "string" && /^\/assets\/[\w\-/]+\.(webp|png)$/.test(r.icon);
  const url = ok ? ICON_ORIGIN + r.icon : "";
  let img = remoteIcons.get(r.id);
  if (img && img.src === url && img.naturalWidth) {
    box.appendChild(img);
    return;
  }
  box.appendChild(pictureFrom(ICONS[r.key] || ICONS.scroll));
  if (!ok) return;
  img = document.createElement("img");
  img.alt = "";
  img.draggable = false;
  img.referrerPolicy = "no-referrer";
  img.addEventListener("load", () => {
    remoteIcons.set(r.id, img);
    box.replaceChildren(img);
  });
  img.src = url;
}

const el = (id) => document.getElementById(id);

["North", "South", "East", "West", "NorthWest", "NorthEast", "SouthWest", "SouthEast"].forEach((dir) => {
  const h = document.createElement("div");
  h.className = "rz rz-" + dir;
  h.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    window.__TAURI__.window.getCurrentWindow().startResizeDragging(dir);
  });
  document.body.appendChild(h);
});
function setStatus(t) {
  el("status").textContent = t || "";
}

// 머리(접기·펴기·숨기기 버튼)는 항상 보이게: 본문(#pbody) 말고는 절대 스크롤되지 않도록 고정한다.
// 숨긴 체크박스 input 에 포커스가 가면 브라우저가 상위 문서/#shell 까지 scrollIntoView 로 끌어올려
// 머리와 윗줄이 잘려 사용자가 복구하지 못하던 버그를 이중으로 막는다(리사이즈해야 돌아오던 증상).
function pinChrome() {
  const clamp = (node) => {
    if (!node) return;
    if (node.scrollTop) node.scrollTop = 0;
    if (node.scrollLeft) node.scrollLeft = 0;
  };
  // scroll 이벤트는 버블하지 않지만 캡처 단계에서는 window 까지 도달한다.
  window.addEventListener(
    "scroll",
    (e) => {
      const t = e.target;
      if (t === document || t === document.documentElement || t === document.body) {
        clamp(document.documentElement);
        clamp(document.body);
      } else if (t && t.id === "shell") {
        clamp(t);
      }
      // #pbody(의도된 스크롤 영역)는 건드리지 않는다.
    },
    true
  );
}

let state = null;
let curPeriod = "daily";
let lastSig = "";
let openShopId = "";
// 서버 시간 − PC 시계(ms). 백엔드가 kkaebigg.com 응답으로 재서 넣어 준다.
// PC 시계가 틀려도 타이머·리셋이 인게임과 같게 보이도록 모든 시각 계산에 더한다.
let timeOffset = 0;
function now() {
  return Date.now() + timeOffset;
}

function kParts(ms) {
  const d = new Date(ms + KST);
  return {
    y: d.getUTCFullYear(),
    mo: d.getUTCMonth(),
    da: d.getUTCDate(),
    h: d.getUTCHours(),
    mi: d.getUTCMinutes(),
    wd: (d.getUTCDay() + 6) % 7,
  };
}
function kEpoch(y, mo, da, h, mi) {
  return Date.UTC(y, mo, da, h, mi) - KST;
}
function reset() {
  return state.tasks.reset;
}
function dailyStart(ms) {
  const p = kParts(ms);
  const s = kEpoch(p.y, p.mo, p.da, reset().hour, 0);
  return ms >= s ? s : s - DAY;
}
function weeklyStart(ms) {
  const p = kParts(ms);
  const today = kEpoch(p.y, p.mo, p.da, reset().hour, 0);
  const back = (p.wd - reset().wday + 7) % 7;
  const cand = today - back * DAY;
  return ms >= cand ? cand : cand - 7 * DAY;
}
function parseAnchor(s) {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(s || "");
  return m ? kEpoch(+m[1], +m[2] - 1, +m[3], +m[4], +m[5]) : null;
}
function biweeklyStart(ms) {
  const a = parseAnchor(reset().biweekly_anchor);
  if (a == null) return null;
  const per = 14 * DAY;
  const k = Math.floor((ms - a) / per);
  return a + k * per;
}
function monthlyStart(ms) {
  const p = kParts(ms);
  const cand = kEpoch(p.y, p.mo, 1, reset().hour, 0);
  return ms >= cand ? cand : kEpoch(p.y, p.mo - 1, 1, reset().hour, 0);
}
function nextReset(p, ms) {
  if (p === "daily") return dailyStart(ms) + DAY;
  if (p === "weekly") return weeklyStart(ms) + 7 * DAY;
  if (p === "biweekly") {
    const s = biweeklyStart(ms);
    return s == null ? null : s + 14 * DAY;
  }
  if (p === "monthly") {
    const q = kParts(monthlyStart(ms));
    return kEpoch(q.y, q.mo + 1, 1, reset().hour, 0);
  }
  return null;
}

function leftShort(ms) {
  if (ms == null) return "";
  const s = Math.max(0, Math.floor(ms / 1000));
  const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60);
  if (d) return d + "일 " + h + "시간";
  if (h) return h + "시간 " + m + "분";
  return m + "분";
}
function leftClock(ms) {
  const s = Math.max(0, Math.floor(ms / 1000)), d = Math.floor(s / 86400);
  const two = (n) => ("0" + n).slice(-2);
  const t = two(Math.floor((s % 86400) / 3600)) + ":" + two(Math.floor((s % 3600) / 60)) + ":" + two(s % 60);
  return d ? d + "일 " + t : t;
}

function todayWd() {
  return kParts(dailyStart(now())).wd;
}
function dayOpen(it) {
  if (it.period !== "daily") return true;
  return !it.days || it.days.indexOf(todayWd()) >= 0;
}
function visibleItems(tab) {
  const pers = TAB_PERIODS[tab] || [tab];
  return state.tasks.items.filter(
    (it) => pers.indexOf(it.period) >= 0 && state.visible[it.id] !== false && dayOpen(it)
  );
}
function periodsWithItems() {
  return TABS.filter((tab) => visibleItems(tab).length > 0);
}
function periodInfo(tab) {
  const items = visibleItems(tab);
  const done = items.filter((it) => state.checked[it.id]).length;
  const main = (TAB_PERIODS[tab] || [tab])[0];
  const t = now();
  const nr = nextReset(main, t);
  return { done, total: items.length, leftMs: nr == null ? null : nr - t };
}
function rows(tab) {
  const items = visibleItems(tab);
  const td = todayWd();
  return state.tasks.groups
    .map((g) => ({
      name: g.name,
      rows: items
        .filter((it) => it.group === g.id)
        .map((it) => ({
          id: it.id,
          name: it.name,
          desc: it.desc || "",
          done: !!state.checked[it.id],
          today: tab !== "daily" && !!(it.days && it.days.indexOf(td) >= 0),
          key: iconKey(it),
          icon: it.icon || "",
          countdown: !!it.countdown,
          time: it.time || "",
          days: it.days || null,
          shop: it.shop || "",
          period: it.period,
        })),
    }))
    .filter((g) => g.rows.length);
}
function nextOccurrence(hh, mm, days, now) {
  const p = kParts(now);
  const base = kEpoch(p.y, p.mo, p.da, hh, mm);
  for (let i = 0; i < 14; i++) {
    const cand = base + i * DAY;
    if (days && days.indexOf(kParts(cand).wd) < 0) continue;
    if (cand > now) return cand;
  }
  return null;
}
function occWord(at, now) {
  const diff = Math.round((dailyStart(at) - dailyStart(now)) / DAY);
  const t = ("0" + kParts(at).h).slice(-2) + ":" + ("0" + kParts(at).mi).slice(-2);
  if (diff === 0) return "오늘 " + t;
  if (diff === 1) return "내일 " + t;
  return WDAY[kParts(at).wd] + " " + t;
}
function nextContent() {
  const t = now();
  let best = null;
  for (const it of state.tasks.items) {
    if (!it.time || state.visible[it.id] === false) continue;
    const m = /^(\d{2}):(\d{2})$/.exec(it.time);
    if (!m) continue;
    const at = nextOccurrence(+m[1], +m[2], it.days, t);
    if (at != null && (best == null || at < best.at)) best = { at, name: it.name };
  }
  if (!best) return null;
  return { word: occWord(best.at, t), name: best.name, left: leftClock(best.at - t) };
}

function bottomEl(r) {
  // 항목 줄에는 설명만. 남은 시간은 상단 「다음 콘텐츠」 줄에서 알려준다.
  if (!r.desc) return null;
  const ds = document.createElement("span");
  ds.className = "pds";
  ds.textContent = r.desc;
  return ds;
}
function applyShopOpen() {
  document.querySelectorAll(".prow[data-shop]").forEach((row) => {
    row.classList.toggle("open", openShopId !== "" && row.dataset.shop === openShopId);
  });
}

function sig() {
  return JSON.stringify([
    curPeriod,
    !!nextContent(),
    periodsWithItems().map((p) => {
      const i = periodInfo(p);
      return [p, i.done, i.total];
    }),
    rows(curPeriod).map((g) => [g.name, g.rows.map((r) => [r.id, r.name, r.desc, r.done, r.today, r.key, r.icon, r.countdown])]),
  ]);
}

function render() {
  if (!state) return;
  document.documentElement.style.setProperty("--bg-alpha", String(state.opacity));

  const panel = el("panel");
  const prevBody = el("pbody");
  const sc = prevBody ? prevBody.scrollTop : 0;
  panel.textContent = "";

  const ph = document.createElement("div");
  ph.id = "ph";

  const tabs = document.createElement("div");
  tabs.id = "ptabs";
  const periods = periodsWithItems();
  if (periods.indexOf(curPeriod) < 0) curPeriod = periods[0] || "daily";
  periods.forEach((p) => {
    const info = periodInfo(p);
    const t = document.createElement("button");
    t.type = "button";
    t.className = "ptab" + (p === curPeriod ? " on" : "") + (info.total && info.done === info.total ? " all" : "");
    const l = document.createElement("span");
    l.className = "l";
    l.textContent = PLABEL[p];
    const tt = document.createElement("span");
    tt.className = "t";
    tt.setAttribute("data-left", p);
    tt.textContent = leftShort(info.leftMs);
    t.appendChild(l);
    t.appendChild(tt);
    t.addEventListener("click", () => {
      curPeriod = p;
      redraw();
    });
    tabs.appendChild(t);
  });
  ph.appendChild(tabs);

  const nc = nextContent();
  if (nc) {
    const pn = document.createElement("div");
    pn.id = "pnext";
    const dot = document.createElement("span");
    dot.className = "x";
    const m = document.createElement("span");
    m.className = "m";
    m.id = "pnm1";
    m.textContent = nc.word + " · " + nc.name;
    const c = document.createElement("b");
    c.className = "c";
    c.id = "pnc";
    c.textContent = nc.left;
    pn.appendChild(dot);
    pn.appendChild(m);
    pn.appendChild(c);
    ph.appendChild(pn);
  }

  panel.appendChild(ph);

  const pb = document.createElement("div");
  pb.id = "pbody";
  let any = false;
  rows(curPeriod).forEach((g) => {
    const list = g.rows;
    if (!list.length) return;
    const gh = document.createElement("div");
    gh.className = "pg";
    gh.textContent = g.name;
    pb.appendChild(gh);
    list.forEach((r) => {
      any = true;
      // 체크는 체크박스에서만 바뀌고, 상점 줄 본문을 누르면 물품 창(버튼 중첩 금지).
      const row = document.createElement("div");
      row.className = "prow" + (r.done ? " done" : "");
      if (r.shop) {
        row.classList.add("has-shop");
        row.dataset.shop = r.shop;
        if (r.shop === openShopId) row.classList.add("open");
      }

      const check = document.createElement("label");
      check.className = "pcheck";
      const input = document.createElement("input");
      input.type = "checkbox";
      input.className = "pcheck-in";
      input.checked = r.done;
      input.setAttribute("aria-label", r.name + " 완료");
      const box = document.createElement("span");
      box.className = "pbox";
      box.appendChild(svgFrom(CHECK));
      check.appendChild(input);
      check.appendChild(box);
      input.addEventListener("change", () => onToggle(r.id));

      const body = document.createElement(r.shop ? "button" : "div");
      body.className = "pbody";
      if (r.shop) {
        body.type = "button";
        body.setAttribute("aria-label", r.name + " 물품 목록 열기");
      }

      const ic = document.createElement("span");
      ic.className = "pic";
      iconInto(ic, r);

      const tx = document.createElement("span");
      tx.className = "ptx";
      const nm = document.createElement("span");
      nm.className = "pnm";
      nm.textContent = r.name;
      if (r.today) {
        const td = document.createElement("span");
        td.className = "ptoday";
        td.textContent = "오늘";
        nm.appendChild(td);
      }
      tx.appendChild(nm);
      const ds = bottomEl(r);
      if (ds) tx.appendChild(ds);
      body.appendChild(ic);
      body.appendChild(tx);
      if (r.shop) {
        body.addEventListener("click", () => invoke("open_shop", { shopId: r.shop, period: r.period }));
      }

      row.appendChild(check);
      row.appendChild(body);
      pb.appendChild(row);
    });
  });
  if (!any) {
    const e = document.createElement("div");
    e.className = "pempty";
    e.textContent = "항목이 없어요.";
    pb.appendChild(e);
  }
  panel.appendChild(pb);
  el("pbody").scrollTop = sc;

  const ver = el("ver");
  if (ver) ver.textContent = state.version_label || "";
  applyUpdateBadge();
}

function applyUpdateBadge() {
  document.body.classList.toggle("has-update", !!(state && state.update_available));
}

function redraw() {
  lastSig = sig();
  render();
}

function refreshTimes() {
  if (!state) return;
  periodsWithItems().forEach((p) => {
    const t = document.querySelector('.ptab .t[data-left="' + p + '"]');
    if (t) t.textContent = leftShort(periodInfo(p).leftMs);
  });
  const nc = nextContent();
  const c = el("pnc"),
    m = el("pnm1");
  if (c && nc) c.textContent = nc.left;
  if (m && nc) m.textContent = nc.word + " · " + nc.name;
  if (periodsWithItems().some((p) => (periodInfo(p).leftMs || 1) <= 0)) refreshState();
}

async function refreshState() {
  state = await invoke("get_state");
  if (sig() !== lastSig) redraw();
}
async function onToggle(id) {
  const done = await invoke("toggle_check", { id });
  if (state) {
    state.checked[id] = done;
    redraw();
  }
}

function wireBar() {
  el("btn-settings").addEventListener("click", () => invoke("toggle_settings"));
  el("btn-hide").addEventListener("click", () => invoke("hide_window"));
  el("btn-min").addEventListener("click", () => invoke("collapse"));
  el("tile-hide").addEventListener("click", () => invoke("hide_window"));
  // X 는 드래그 시작에서 제외: 아이콘 드래그 로직이 클릭을 삼키지 않게.
  el("tile-hide").addEventListener("mousedown", (e) => e.stopPropagation());
  el("tile-open").addEventListener("click", () => invoke("expand"));
  let from = null;
  el("tile-open").addEventListener("mousedown", (e) => {
    if (e.button === 0) from = [e.screenX, e.screenY];
  });
  window.addEventListener("mouseup", () => (from = null));
  window.addEventListener("mousemove", (e) => {
    if (!from || Math.hypot(e.screenX - from[0], e.screenY - from[1]) < 5) return;
    from = null;
    // 백엔드로 드래그를 시작해 사용자 드래그 플래그를 세운다(접힌 위치 저장 fail-closed).
    invoke("start_drag");
  });
  el("btn-refresh").addEventListener("click", async () => {
    setStatus("목록 확인 중…");
    await invoke("refresh_now");
    setTimeout(() => setStatus(""), 2000);
  });
}

let curTab = "todo";
let powerMounted = false;

function applyTileOpacity(v) {
  const n = Math.max(0.2, Math.min(1, Number(v)));
  if (!Number.isNaN(n)) document.documentElement.style.setProperty("--tile-alpha", String(n));
}

function mountPower() {
  const root = el("power-root");
  if (!root || powerMounted) return;
  if (window.KKPower && typeof window.KKPower.mount === "function") {
    powerMounted = true;
    // 개인 능력치 정밀 계산을 없앴으므로 load/save 는 넘기지 않는다(기본값 M=1 목록만).
    window.KKPower.mount(root, {
      openSite: () => invoke("open_site_power"),
    });
  }
}

function applyTab(name, persist) {
  curTab = name === "power" ? "power" : "todo";
  document.body.classList.toggle("tab-power", curTab === "power");
  document.body.classList.toggle("tab-todo", curTab === "todo");
  document.querySelectorAll(".bm").forEach((b) => {
    const on = b.dataset.tab === curTab;
    b.classList.toggle("on", on);
    b.setAttribute("aria-selected", on ? "true" : "false");
  });
  if (curTab === "power") mountPower();
  // 능력치 탭에서는 숫자 입력을 받아야 하므로 잠시 포커스를 받게 하고, 떠나면 원래 설정대로.
  invoke("set_power_focus", { active: curTab === "power" });
  if (persist) invoke("set_bookmark_tab", { value: curTab });
}

function wireBookmarks() {
  document.querySelectorAll(".bm").forEach((b) => {
    b.addEventListener("click", () => applyTab(b.dataset.tab, true));
  });
}

// 접힌 아이콘(=창 전체) 크기를 64 기준 비율로 환산해 CSS 에 전달한다.
// 창 폭(논리 px)이 곧 아이콘 크기라서, 설정에서 크기를 바꿔 창이 리사이즈되면 X 버튼도 함께 줄고 커진다.
function syncTileScale() {
  const w = window.innerWidth || 64;
  const scale = Math.max(0.1, w / 64);
  document.documentElement.style.setProperty("--tile-scale", String(scale));
}

async function init() {
  pinChrome();
  wireBar();
  wireBookmarks();
  syncTileScale();
  window.addEventListener("resize", syncTileScale);
  // 드물게 백엔드 상태 등록 직전에 호출되면 실패할 수 있어 잠깐 다시 시도한다.
  for (let i = 0; i < 40; i++) {
    try {
      await refreshState();
      break;
    } catch (e) {
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  if (state) {
    applyTileOpacity(state.tile_opacity);
    applyTab(state.bookmark_tab === "power" ? "power" : "todo", false);
  }
  try {
    const off = Number(await invoke("get_time_offset"));
    if (!Number.isNaN(off)) timeOffset = off;
  } catch (e) {}
  redraw();
  setStatus("");

  await listen("time-offset", (ev) => {
    const v = Number(ev.payload);
    if (!Number.isNaN(v)) {
      timeOffset = v;
      redraw();
    }
  });
  await listen("collapsed", (ev) => {
    const collapsed = !!ev.payload;
    document.body.classList.toggle("collapsed", collapsed);
    syncTileScale();
    // 접히면 포커스를 저장된 설정대로 되돌리고, 펼치면 능력치 탭일 때만 다시 포커스를 받게 한다.
    invoke("set_power_focus", { active: !collapsed && curTab === "power" });
  });
  await listen("tasks-updated", (ev) => {
    state = ev.payload;
    redraw();
    setStatus("목록 갱신됨");
    setTimeout(() => setStatus(""), 2500);
  });
  await listen("hotkey-failed", (ev) => {
    setStatus("단축키 등록 실패(" + ev.payload + "). 설정에서 바꿔 주세요.");
  });
  await listen("shop-view", (ev) => {
    openShopId = ev && ev.payload ? String(ev.payload) : "";
    applyShopOpen();
  });
  await listen("overlay-opacity", (ev) => {
    const v = Number(ev.payload);
    if (!Number.isNaN(v)) {
      if (state) state.opacity = v;
      document.documentElement.style.setProperty("--bg-alpha", String(v));
    }
  });
  await listen("tile-opacity", (ev) => {
    const v = Number(ev.payload);
    if (!Number.isNaN(v)) {
      if (state) state.tile_opacity = v;
      applyTileOpacity(v);
    }
  });
  await listen("update-available", (ev) => {
    if (state) state.update_available = !!ev.payload;
    applyUpdateBadge();
  });

  setInterval(() => {
    if (!state) return;
    if (sig() !== lastSig) redraw();
    else refreshTimes();
  }, 1000);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) refreshState();
  });
}

window.addEventListener("DOMContentLoaded", init);
