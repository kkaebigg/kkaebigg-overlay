"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const ORIGIN = "https://kkaebigg.com";
const ICON_RE = /^\/assets\/[\w\-/]+\.(webp|png|jpg|svg)$/;
const PER_FOR = { daily: "일일", weekly: "주간", monthly: "월간" };

const el = (id) => document.getElementById(id);

let data = null;
let boxOpen = false;

function fmt(n) {
  try {
    return (n || 0).toLocaleString("ko-KR");
  } catch (e) {
    return String(n || 0);
  }
}

function fillIcon(box, path, letter) {
  box.textContent = "";
  box.classList.remove("isletter");
  const ok = typeof path === "string" && ICON_RE.test(path);
  if (!ok) {
    box.textContent = letter || "";
    box.classList.add("isletter");
    return;
  }
  const img = document.createElement("img");
  img.alt = "";
  img.draggable = false;
  img.referrerPolicy = "no-referrer";
  img.addEventListener("error", () => {
    box.textContent = letter || "";
    box.classList.add("isletter");
  });
  img.src = ORIGIN + path;
  box.appendChild(img);
}

function firstLetter(name) {
  return (name || "?").replace(/^[[(]+/, "").slice(0, 1);
}

function priceEl(price) {
  const wrap = document.createElement("span");
  wrap.className = "sprice";
  const ic = document.createElement("span");
  ic.className = "scur";
  fillIcon(ic, price.icon, firstLetter(price.name));
  ic.setAttribute("aria-label", price.name || "");
  const n = document.createElement("b");
  n.textContent = fmt(price.amount);
  wrap.appendChild(ic);
  wrap.appendChild(n);
  return wrap;
}

function metaEl(it) {
  const sub = document.createElement("span");
  sub.className = "ssub";
  sub.appendChild(priceEl(it.price));
  if (it.limit > 0) {
    const lim = document.createElement("span");
    lim.className = "slim";
    lim.textContent = (it.per ? it.per + " " : "") + "최대 " + fmt(it.limit);
    sub.appendChild(lim);
  } else if (it.per) {
    const p = document.createElement("span");
    p.className = "slim";
    p.textContent = it.per;
    sub.appendChild(p);
  }
  return sub;
}

function itemRow(it) {
  const row = document.createElement("div");
  row.className = "srow g-" + (it.grade || "Normal");
  if (it.box) row.classList.add("has-box");

  const ic = document.createElement("span");
  ic.className = "sic";
  fillIcon(ic, it.icon, firstLetter(it.name));
  const qty = it.bundle > 1 ? it.bundle : 0;
  if (qty) {
    const badge = document.createElement("span");
    badge.className = "sqty";
    badge.textContent = window.qtyBadge ? window.qtyBadge(qty) : String(qty);
    badge.setAttribute("aria-label", "1회 구매 " + fmt(qty) + "개");
    ic.appendChild(badge);
  }

  const main = document.createElement("span");
  main.className = "smain";
  const nm = document.createElement("span");
  nm.className = "sname2";
  nm.textContent = it.name;
  main.appendChild(nm);
  main.appendChild(metaEl(it));

  row.appendChild(ic);
  row.appendChild(main);

  if (it.box) {
    const bid = it.box;
    const name = it.name;
    row.setAttribute("aria-haspopup", "true");
    row.addEventListener("mouseenter", () => {
      invoke("show_box", { boxId: bid, name, pin: false });
    });
    row.addEventListener("mouseleave", () => invoke("request_close_box"));
    row.addEventListener("click", () => {
      invoke("show_box", { boxId: bid, name, pin: true });
    });
    row.setAttribute("aria-label", it.name + (qty ? " · 1회 구매 " + fmt(qty) + "개" : "") + " · 상자 내용물 보기(클릭하면 고정)");
  } else {
    row.setAttribute("aria-label", it.name + (qty ? " · 1회 구매 " + fmt(qty) + "개" : ""));
  }
  return row;
}

const LIMIT_ORDER = ["일일", "주간", "월간", "한정"];
const PER_LABEL = { "일일": "일일", "주간": "주간", "월간": "월간", "한정": "한정", "": "제한 없음" };

function sectionOrder(items, want) {
  const present = [];
  const seen = {};
  items.forEach((it) => {
    const k = it.per || "";
    if (!seen[k]) {
      seen[k] = true;
      present.push(k);
    }
  });
  const order = [];
  const push = (k) => {
    if (present.indexOf(k) >= 0 && order.indexOf(k) < 0) order.push(k);
  };
  if (want) push(want);
  LIMIT_ORDER.forEach(push);
  present.forEach((k) => {
    if (k) push(k);
  });
  if (present.indexOf("") >= 0) order.push("");
  return order;
}

function render() {
  if (data && typeof data.opacity === "number") {
    document.documentElement.style.setProperty("--bg-alpha", String(data.opacity));
  }
  el("sname").textContent = data ? data.shop.name : "";
  const list = el("slist");
  list.textContent = "";
  if (!data) return;

  document.body.classList.toggle("side-right", data.side === "right");

  const want = PER_FOR[data.period] || "";
  const items = data.shop.items;
  const order = sectionOrder(items, want);
  const multi = order.length > 1;

  order.forEach((key) => {
    const group = items.filter((it) => (it.per || "") === key);
    if (!group.length) return;
    if (multi) {
      const head = document.createElement("div");
      head.className = "ssec-head";
      head.textContent = (PER_LABEL[key] || key) + " (" + group.length + ")";
      list.appendChild(head);
    }
    const sec = document.createElement("div");
    sec.className = "ssec";
    group.forEach((it) => sec.appendChild(itemRow(it)));
    list.appendChild(sec);
  });
  el("sbody").scrollTop = 0;
}

async function refresh() {
  let p = null;
  for (let i = 0; i < 20; i++) {
    try {
      p = await invoke("get_shop_payload");
      break;
    } catch (e) {
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  if (!p) {
    data = null;
    render();
    return;
  }
  data = p;
  render();
}

function init() {
  el("sclose").addEventListener("click", () => invoke("close_shop"));
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (boxOpen) invoke("close_box");
    else invoke("close_shop");
  });
  el("sbody").addEventListener("mouseleave", () => invoke("request_close_box"));

  listen("shop-data", () => refresh());
  listen("shop-opacity", (ev) => {
    const v = Number(ev.payload);
    if (data) data.opacity = v;
    if (!Number.isNaN(v)) document.documentElement.style.setProperty("--bg-alpha", String(v));
  });
  listen("box-open", (ev) => {
    boxOpen = !!ev.payload;
  });

  refresh();
}

window.addEventListener("DOMContentLoaded", init);
