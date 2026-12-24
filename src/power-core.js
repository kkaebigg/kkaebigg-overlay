/* 능력치 → 전투력 계산 엔진(브라우저·node 공용).

   하는 일: 인게임 전투력(CP)과 평탄/결과 능력치(공격력·치명타 적중·방어·체력 …)를 받아
     "능력치 1 올리면 전투력이 얼마 오르나"를 돌려준다.

   왜 덱·% 능력치를 안 받나:
     전투력 공식(site/static/combat-power/cp.js Core.compute)은
       raw = add × mul × (1 + pp×1e-8),  CP = 버림(raw)
     이고 평탄/결과 능력치만 add 에, % 곱연산 능력치와 장착 도술은 mul·pp 에 들어간다.
     곱연산부 전체를 M = mul × (1+pp×1e-8) 로 묶으면 raw = add × M 이므로,
       M = CP / add
     로 되돌릴 수 있다. 평탄/결과 능력치 하나를 Δ 만큼 올릴 때 add 만 바뀌므로
       전투력 증가 = Δadd × M
     가 되어 % 능력치·덱을 입력하지 않아도 정확하다. (CP 가 버림값이라 M 이 아주
     조금 작게 잡히는 것 말고는 오차가 없다 — tools/power.test.cjs 로 확인.)

   % 곱연산 능력치(피해 증가 등)는 이 식으로 혼자 떼서 계산할 수 없어
     깨비지지 「스펙업 효율 계산기」로 안내한다. */
"use strict";
(function (g) {
  // 평탄/결과 능력치(add 에 들어가는 것): t 가 'm'(곱연산)이 아니고, 전투력 0 항목(z)이 아님.
  function isAdditive(s) { return !!s && s.t !== "m" && !s.z; }
  // 화면 안내만 하는 % 곱연산 능력치(전투력 > 0).
  function isPercentMul(s) { return !!s && s.t === "m" && !s.z; }

  // cp.js Core.ratio 와 같다: 퍼센트 능력치는 (표시값×100 반올림)×보정, 그 밖은 표시값 그대로.
  function ratio(s, v) { return s.p ? Math.round(v * 100) * s.corr : v; }

  // 능력치 s 를 v 에서 v+n 으로 올릴 때 add 에 더해지는 양.
  function addDelta(s, v, n) { return (ratio(s, (v || 0) + n) - ratio(s, v || 0)) * s.w; }

  // 평탄/결과 능력치 가중합 A(= cp.js 의 add). statsObj = {능력치키: 숫자}.
  function sumAdd(data, statsObj) {
    var A = 0;
    for (var i = 0; i < data.stats.length; i++) {
      var s = data.stats[i], v = statsObj[s.k];
      if (!v || !isAdditive(s)) continue;
      A += ratio(s, v) * s.w;
    }
    return A;
  }

  /* 입력을 받아 상태를 돌려준다.
     input = { cp: 숫자, stats: {능력치키: 숫자} }
     돌려주는 것:
       reason: null | "needStats" | "needCp" | "implausible"  (null 이면 계산 가능)
       A, cp, M
       perPoint: [{k, n, p, gain}]  — 평탄/결과 능력치별 +1(퍼센트는 +1%) 당 전투력, 큰 순 */
  function analyze(data, input) {
    input = input || {};
    var stats = input.stats || {};
    var cp = Number(input.cp) || 0;
    var A = sumAdd(data, stats);
    var out = { A: A, cp: cp, M: null, perPoint: [], reason: null };
    if (!(A > 0)) { out.reason = "needStats"; return out; }
    if (!(cp > 0)) { out.reason = "needCp"; return out; }
    if (cp < A - 1) { out.reason = "implausible"; return out; }  // CP < 능력치 합 = 입력 오류(곱연산은 늘 ≥ 1)
    var M = cp / A;
    out.M = M;
    for (var i = 0; i < data.stats.length; i++) {
      var s = data.stats[i];
      if (!isAdditive(s)) continue;
      out.perPoint.push({ k: s.k, n: s.n, p: !!s.p, gain: addDelta(s, 0, 1) * M });
    }
    out.perPoint.sort(function (a, b) { return b.gain - a.gain; });
    return out;
  }

  // 능력치 statKey 를 amount 만큼 올릴 때 전투력 증가와 올린 뒤 전투력.
  // cur = 지금 입력한 그 능력치 값(퍼센트 반올림용, 없으면 0). 반환 gain/newCp 는 M 을 다시 쓰지 않는다.
  function gainFor(data, M, statKey, cur, amount) {
    var s = null;
    for (var i = 0; i < data.stats.length; i++) if (data.stats[i].k === statKey) { s = data.stats[i]; break; }
    if (!s || !isAdditive(s) || !(amount > 0) || !(M > 0)) return null;
    var gain = addDelta(s, cur || 0, amount) * M;
    return { gain: gain, stat: s };
  }

  var API = {
    isAdditive: isAdditive,
    isPercentMul: isPercentMul,
    ratio: ratio,
    addDelta: addDelta,
    sumAdd: sumAdd,
    analyze: analyze,
    gainFor: gainFor,
  };
  g.KKPowerCore = API;
  if (typeof module !== "undefined" && module.exports) module.exports = API;
})(typeof window !== "undefined" ? window : globalThis);
