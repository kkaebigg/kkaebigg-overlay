/* 능력치 효율 탭 — "능력치 1 올리면 전투력이 얼마 오르나" (기본값, M=1).

   화면(v5): 입력(개인 능력치 정밀 계산)은 없앴다. 사용자 요청으로 아래 접힌
   「내 캐릭터로 정확히 계산」·전투력/능력치 입력·「더 입력」·「내 캐릭터 기준/기본값」
   표시·전환을 전부 제거했다. % 능력치는 깨비지지 스펙업 효율 계산기로 안내만 한다.
     - 맨 위(고정): 「전투력 +N」 큰 글씨 + 「지우기」. (「기본값」 표시 없음)
     - 바로 아래: 「% 능력치는 깨비지지 사이트에서 확인하세요」 + 계산기 버튼.
     - 「% 능력치가 높으면 이보다 더 올라요」 한 줄.
     - 목록 한 줄 = [능력치 이름] [올릴 수치 칸(빈칸)] [+전투력 / 비면 "1당 N"].

   값은 power-data.js 의 가중치 w(= +1 당 전투력, M=1)로 계산한다(모든 사람 동일).

   mount(rootEl, opts):
     opts.openSite : () => void   (% 능력치는 깨비지지 스펙업 효율 계산기로)
     opts.load / opts.save 는 있어도 쓰지 않는다(예전 저장값이 있어도 오류 없이 무시).

   계산은 power-core.js(KKPowerCore), 능력치 자료는 power-data.js(KKPowerData).
   화면 글자는 textContent 로만(innerHTML 없음). CSP(script-src 'self') 안에서 돈다. */
"use strict";
(function (g) {
  var DATA = g.KKPowerData;
  var CORE = g.KKPowerCore;

  // 목록에 먼저 보일 주요 능력치(사용자 지정 순서). 나머지는 그 아래에 이어 붙는다.
  var LIST_PRIMARY = ["Attack", "CriticalUp", "Hit", "Defence", "MaxHp", "CriticalDown", "SkillBlock", "Dodge"];

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function statByKey(k) {
    for (var i = 0; i < DATA.stats.length; i++) if (DATA.stats[i].k === k) return DATA.stats[i];
    return null;
  }
  // 입력 문자열 → 숫자(쉼표·공백·% 제거). 빈칸 0, 음수·이상값 NaN.
  function parseNum(txt) {
    var t = String(txt == null ? "" : txt).replace(/[,\s%]/g, "");
    if (t === "") return 0;
    var n = Number(t);
    return isFinite(n) && n >= 0 ? n : NaN;
  }
  // 전투력 표기: 천 단위 쉼표, 소수 1자리(정수면 생략).
  function fmt1(n) {
    return n.toLocaleString("ko-KR", { maximumFractionDigits: 1 });
  }
  function mkInput(cls, ph, aria) {
    var inp = document.createElement("input");
    inp.type = "text";
    inp.inputMode = "decimal";
    inp.autocomplete = "off";
    inp.spellcheck = false;
    if (cls) inp.className = cls;
    if (ph != null) inp.placeholder = ph;
    if (aria) inp.setAttribute("aria-label", aria);
    return inp;
  }

  function mount(root, opts) {
    opts = opts || {};
    var openSite = typeof opts.openSite === "function" ? opts.openSite : null;

    // 목록에 보일 능력치(가산·비% ), 주요 먼저.
    var listPrimary = LIST_PRIMARY.map(statByKey).filter(function (s) { return s && CORE.isAdditive(s) && !s.p; });
    var listRest = DATA.stats.filter(function (s) { return CORE.isAdditive(s) && !s.p && LIST_PRIMARY.indexOf(s.k) === -1; });
    var listStats = listPrimary.concat(listRest);

    var amtInputs = {};   // 능력치키 → 줄의 올릴 수치 입력
    var valCells = {};     // 능력치키 → 오른쪽 결과 칸

    root.textContent = "";
    var wrap = el("div", "kkpower");
    root.appendChild(wrap);

    // ── 맨 위 합계(고정) ──
    var sumbar = el("div", "kkp-sumbar");
    var sumHead = el("div", "kkp-sum-head");
    sumHead.appendChild(el("span", "kkp-sum-lb", "전투력"));
    var sumVal = el("b", "kkp-sum-v", "+0");
    sumHead.appendChild(sumVal);
    var clearBtn = el("button", "kkp-sum-clear", "지우기");
    clearBtn.type = "button";
    sumHead.appendChild(clearBtn);
    sumbar.appendChild(sumHead);
    wrap.appendChild(sumbar);

    // ── 합계 바로 아래: % 능력치 안내(스펙업 계산기) ──
    var pct = el("section", "kkp-pct");
    pct.appendChild(el("p", "kkp-pct-t", "% 능력치는 깨비지지 사이트에서 확인하세요"));
    if (openSite) {
      var pctBtn = el("button", "kkp-btn", "스펙업 효율 계산기 열기");
      pctBtn.type = "button";
      pctBtn.addEventListener("click", function () { openSite(); });
      pct.appendChild(pctBtn);
    }
    wrap.appendChild(pct);

    // ── 한 줄 안내 ──
    wrap.appendChild(el("p", "kkp-hint-line", "% 능력치가 높으면 이보다 더 올라요."));

    // ── 능력치 목록 ──
    var list = el("div", "kkp-list");
    listStats.forEach(function (s) {
      var row = el("div", "kkp-row");
      row.appendChild(el("span", "kkp-row-n", s.n));
      var amt = mkInput("kkp-row-amt", "", s.n + " 올릴 양");
      amt.dataset.stat = s.k;
      row.appendChild(amt);
      var v = el("b", "kkp-row-v", "");
      row.appendChild(v);
      list.appendChild(row);
      amtInputs[s.k] = amt;
      valCells[s.k] = v;
    });
    wrap.appendChild(list);

    // ── 계산(기본값 M=1) ──
    function per1(k) { var r = CORE.gainFor(DATA, 1, k, 0, 1); return r ? r.gain : 0; }
    function rowGain(k, n) { var r = CORE.gainFor(DATA, 1, k, 0, n); return r ? r.gain : 0; }

    function renderRow(s) {
      var v = valCells[s.k];
      var n = parseNum(amtInputs[s.k].value);
      if (n > 0 && !isNaN(n)) {
        v.classList.remove("is-hint");
        v.textContent = "+" + fmt1(rowGain(s.k, n));
      } else {
        v.classList.add("is-hint");
        v.textContent = "1당 " + fmt1(per1(s.k));
      }
    }
    function renderSum() {
      var sum = 0;
      listStats.forEach(function (s) {
        var n = parseNum(amtInputs[s.k].value);
        if (n > 0 && !isNaN(n)) sum += rowGain(s.k, n);
      });
      sumVal.textContent = "+" + fmt1(sum);
    }
    function renderAll() {
      listStats.forEach(renderRow);
      renderSum();
    }

    // ── 이벤트 ──
    list.addEventListener("input", function (e) {
      var k = e.target && e.target.dataset ? e.target.dataset.stat : null;
      if (!k || !amtInputs[k]) return;
      renderRow(statByKey(k));
      renderSum();
    });
    list.addEventListener("focusin", function (e) { if (e.target && e.target.select) e.target.select(); });
    clearBtn.addEventListener("click", function () {
      listStats.forEach(function (s) { amtInputs[s.k].value = ""; });
      renderAll();
    });

    renderAll();

    return {
      destroy: function () { root.textContent = ""; },
    };
  }

  g.KKPower = { mount: mount };
  if (typeof module !== "undefined" && module.exports) module.exports = { mount: mount };
})(typeof window !== "undefined" ? window : globalThis);
