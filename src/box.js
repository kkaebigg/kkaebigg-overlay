"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const ORIGIN = "https://kkaebigg.com";
const ICON_RE = /^\/assets\/[\w\-/]+\.(webp|png|jpg|svg)$/;
const KIND_NOTE = {
  select: "이 중 1개를 골라서 받습니다.",
  random: "이 중 하나가 무작위로 나옵니다.",
  whole: "아래 내용물을 모두 받습니다.",
};

const el = (id) => document.getElementById(id);
let data = null;

function firstLetter(name) {
  return (name || "?").replace(/^[[(]+/, "").slice(0, 1);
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

function fmtPct(p) {
  if (p >= 10) return Math.round(p) + "%";
  if (p >= 1) return Math.round(p * 10) / 10 + "%";
  return Math.round(p * 100) / 100 + "%";
}

function boxItemCell(e) {
  const li = document.createElement("div");
  li.className = "bx-it g-" + (e.g || "Normal");
  const ic = document.createElement("span");
  ic.className = "bx-ic";
  fillIcon(ic, e.icon, e.letter || firstLetter(e.n));
  const main = document.createElement("span");
  main.className = "bx-main";
  const line = document.createElement("span");
  line.className = "bx-line";
  const nm = document.createElement("span");
  nm.className = "bx-n";
  nm.textContent = e.n;
  line.appendChild(nm);
  if (e.amt && e.amt !== "1") {
    const q = document.createElement("span");
    q.className = "bx-q";
    q.textContent = "×" + e.amt;
    line.appendChild(q);
  }
  main.appendChild(line);
  if (typeof e.p === "number") {
    const p = document.createElement("span");
    p.className = "bx-p";
    p.textContent = fmtPct(e.p);
    main.appendChild(p);
  }
  li.appendChild(ic);
  li.appendChild(main);
  return li;
}

function render() {
  if (data && typeof data.opacity === "number") {
    document.documentElement.style.setProperty("--bg-alpha", String(data.opacity));
  }
  el("bname").textContent = data ? data.name || "" : "";
  const b = data ? data.def : null;
  el("bnote").textContent = b ? (KIND_NOTE[b.kind] || "") + " (" + b.items.length + "종)" : "";
  const grid = el("bgrid");
  grid.textContent = "";
  if (!b) return;
  b.items.forEach((e) => grid.appendChild(boxItemCell(e)));
  el("bbody").scrollTop = 0;
  document.body.classList.toggle("pinned", !!data.pinned);
  // #bshell 은 100vh 라 clientHeight 로 잘리므로 헤더+그리드의 자연 높이로 잰다.
  requestAnimationFrame(() => {
    const h = el("bhead").offsetHeight + el("bgrid").scrollHeight + 2;
    invoke("set_box_height", { value: Math.ceil(h) });
  });
}

async function refresh() {
  let p = null;
  for (let i = 0; i < 20; i++) {
    try {
      p = await invoke("get_box_payload");
      break;
    } catch (e) {
      await new Promise((r) => setTimeout(r, 80));
    }
  }
  data = p || null;
  render();
}

function init() {
  document.addEventListener("mouseenter", () => invoke("cancel_close_box"), true);
  document.body.addEventListener("mouseleave", () => invoke("request_close_box"));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") invoke("close_box");
  });

  listen("box-data", () => refresh());
  listen("box-opacity", (ev) => {
    const v = Number(ev.payload);
    if (data) data.opacity = v;
    if (!Number.isNaN(v)) document.documentElement.style.setProperty("--bg-alpha", String(v));
  });

  refresh();
}

window.addEventListener("DOMContentLoaded", init);
