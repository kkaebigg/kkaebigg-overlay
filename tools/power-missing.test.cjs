"use strict";
// 능력치 효율 탭(power.js) UI 시험. node tools/power-missing.test.cjs 로 돌린다(외부 의존 없음).
// v5: 개인 능력치 정밀 계산 UI를 제거했다. 합계·목록·지우기(기본값 M=1)와, 제거된 UI가
// 정말 없는지, 예전 저장값(load)이 있어도 오류 없이 무시되는지를 확인한다.
const path = require("path");
const assert = require("assert");

const SRC = path.join(__dirname, "..", "src");
const PD = require(path.join(SRC, "power-data.js"));
const PC = require(path.join(SRC, "power-core.js"));
globalThis.KKPowerData = PD;
globalThis.KKPowerCore = PC;

// ── DOM 스텁(버블링·classList 지원) ──────────────────
class CList {
  constructor() { this.s = new Set(); }
  add(...c) { c.forEach((x) => this.s.add(x)); }
  remove(...c) { c.forEach((x) => this.s.delete(x)); }
  toggle(c, on) { const v = on === undefined ? !this.s.has(c) : on; if (v) this.s.add(c); else this.s.delete(c); return v; }
  contains(c) { return this.s.has(c); }
}
class N {
  constructor(tag) {
    this.tagName = (tag || "").toUpperCase();
    this.children = [];
    this.parentNode = null;
    this._text = "";
    this.attrs = {};
    this.dataset = {};
    this.style = {};
    this.hidden = false;
    this.open = false;
    this._cls = "";
    this.value = "";
    this._l = {};
    this.classList = new CList();
  }
  set className(v) { this._cls = v || ""; this.classList = new CList(); this._cls.split(/\s+/).filter(Boolean).forEach((c) => this.classList.add(c)); }
  get className() { return [...this.classList.s].join(" "); }
  set textContent(v) { this._text = v == null ? "" : String(v); this.children = []; }
  get textContent() { return this._text || this.children.map((c) => c.textContent).join(""); }
  appendChild(c) { c.parentNode = this; this.children.push(c); return c; }
  insertBefore(c, ref) { c.parentNode = this; const i = this.children.indexOf(ref); if (i < 0) this.children.push(c); else this.children.splice(i, 0, c); return c; }
  removeChild(c) { const i = this.children.indexOf(c); if (i >= 0) this.children.splice(i, 1); }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  getAttribute(k) { return this.attrs[k] != null ? this.attrs[k] : null; }
  addEventListener(t, h) { (this._l[t] = this._l[t] || []).push(h); }
  matches() { return false; }
  select() {}
  focus() {}
  dispatchEvent(ev) {
    ev.target = ev.target || this;
    ev.preventDefault = ev.preventDefault || (() => {});
    ev.stopPropagation = ev.stopPropagation || (() => {});
    let node = this;
    while (node) {
      (node._l[ev.type] || []).forEach((fn) => fn(ev));
      node = node.parentNode;
    }
  }
  click() { this.dispatchEvent({ type: "click" }); }
}
globalThis.document = { createElement: (t) => new N(t) };

const KK = require(path.join(SRC, "power.js"));
const DATA = PD;

function all(node, pred, out) {
  out = out || [];
  for (const c of node.children) { if (pred(c)) out.push(c); all(c, pred, out); }
  return out;
}
function byClass(node, cls) { return all(node, (n) => n.classList.contains(cls)); }
function one(node, cls) { return byClass(node, cls)[0]; }
function rowOf(root, k) {
  const amt = all(root, (n) => n.dataset && n.dataset.stat === k && n.classList.contains("kkp-row-amt"))[0];
  return amt ? amt.parentNode : null;
}
function valOf(root, k) { const r = rowOf(root, k); return r ? byClass(r, "kkp-row-v")[0] : null; }
function setAmt(root, k, v) {
  const amt = all(root, (n) => n.dataset && n.dataset.stat === k && n.classList.contains("kkp-row-amt"))[0];
  amt.value = v;
  amt.dispatchEvent({ type: "input", target: amt });
}
function mountWith(saved) {
  const root = new N("div");
  // app 은 openSite 만 넘긴다. load/save 를 넘겨도 무시되어야 하므로 일부러 함께 넘겨 본다.
  KK.mount(root, { load: () => (saved === undefined ? null : saved), save() {}, openSite() {} });
  return root;
}
function wOf(k) { for (const s of DATA.stats) if (s.k === k) return s.w; return 0; }
function f1(n) { return n.toLocaleString("ko-KR", { maximumFractionDigits: 1 }); }

let passed = 0;
function test(name, fn) { fn(); passed++; console.log("ok - " + name); }

test("입력 없음 → 합계 +0, 빈 줄은 '1당 N' 힌트", () => {
  const root = mountWith(null);
  assert.strictEqual(one(root, "kkp-sum-v").textContent, "+0", "처음 합계 +0");
  const av = valOf(root, "Attack");
  assert.ok(av.classList.contains("is-hint"), "빈 줄은 힌트 표시");
  assert.strictEqual(av.textContent, "1당 " + f1(wOf("Attack")), "공격력 1당 = w(3)");
});

test("기본값: 공격력 +1=3, +100=300", () => {
  const root = mountWith(null);
  setAmt(root, "Attack", "1");
  assert.strictEqual(valOf(root, "Attack").textContent, "+" + f1(wOf("Attack")), "공격력 +1 = +3");
  setAmt(root, "Attack", "100");
  assert.strictEqual(valOf(root, "Attack").textContent, "+300", "공격력 +100 = +300");
  assert.strictEqual(one(root, "kkp-sum-v").textContent, "+300", "합계 +300");
});

test("합계: 공격력 100 + 치명타 적중 10 → +356.5, 지우기 → 0", () => {
  const root = mountWith(null);
  setAmt(root, "Attack", "100");
  setAmt(root, "CriticalUp", "10");
  const expect = "+" + f1(100 * wOf("Attack") + 10 * wOf("CriticalUp"));
  assert.strictEqual(expect, "+356.5", "예상 합계 문자열 = +356.5 (" + expect + ")");
  assert.strictEqual(one(root, "kkp-sum-v").textContent, "+356.5", "합계 +356.5");
  one(root, "kkp-sum-clear").click();
  assert.strictEqual(one(root, "kkp-sum-v").textContent, "+0", "지우기 → +0");
  assert.ok(valOf(root, "Attack").classList.contains("is-hint"), "지우기 뒤 힌트로 복귀");
});

test("제거된 UI 없음: 내 캐릭터 정밀 계산·기본값 태그·더 입력·안내/토글", () => {
  const root = mountWith(null);
  for (const cls of ["kkp-exact", "kkp-mode", "kkp-form", "kkp-more", "kkp-msg", "kkp-basis", "kkp-cp"]) {
    assert.strictEqual(byClass(root, cls).length, 0, cls + " 제거됨");
  }
  // 전투력/능력치 입력칸(개인) 없음: 입력은 목록의 kkp-row-amt 뿐.
  const inputs = all(root, (n) => n.tagName === "INPUT");
  assert.ok(inputs.length > 0 && inputs.every((i) => i.classList.contains("kkp-row-amt")), "입력은 줄 수치칸뿐");
});

test("안내만 남음: 스펙업 계산기 문구·버튼 + '더 올라요' 한 줄", () => {
  const root = mountWith(null);
  const pctT = one(root, "kkp-pct-t");
  assert.ok(pctT && pctT.textContent.indexOf("깨비지지 사이트에서 확인") >= 0, "사이트 안내 문구");
  assert.ok(one(root, "kkp-btn"), "계산기 버튼 있음");
  assert.ok(one(root, "kkp-hint-line").textContent.indexOf("더 올라요") >= 0, "'더 올라요' 한 줄 유지");
});

test("예전 저장값(load)이 있어도 오류 없이 무시", () => {
  // 예전 포맷(개인 입력 저장) 이 들어와도 던지지 않고, 기본값 그대로.
  const root = mountWith({ v: 1, cp: "153,822", stats: { Attack: "16689" } });
  assert.strictEqual(one(root, "kkp-sum-v").textContent, "+0", "저장값 무시, 합계 +0");
  // 저장값의 전투력/능력치가 어떤 입력칸에도 들어가지 않는다.
  const inputs = all(root, (n) => n.tagName === "INPUT");
  assert.ok(inputs.every((i) => i.value === ""), "저장값이 입력칸에 반영되지 않음");
});

test("목록은 주요 8개 먼저(고정 순서), 숫자를 입력해도 순서 유지", () => {
  const root = mountWith(null);
  const keysOf = (rt) => all(rt, (n) => n.classList.contains("kkp-row-amt") && n.dataset && n.dataset.stat).map((a) => a.dataset.stat);
  const keys = keysOf(root);
  const PRIMARY = ["Attack", "CriticalUp", "Hit", "Defence", "MaxHp", "CriticalDown", "SkillBlock", "Dodge"];
  assert.deepStrictEqual(keys.slice(0, 8), PRIMARY, "주요 8개가 지정 순서로 먼저");
  // 숫자 입력해도 순서 그대로.
  setAmt(root, keys[keys.length - 1], "50");
  assert.deepStrictEqual(keysOf(root), keys, "입력 후에도 순서 동일");
});

console.log(passed + " passed");
