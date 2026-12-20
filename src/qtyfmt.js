"use strict";
(function (g) {
  function qtyBadge(n) {
    n = Number(n) || 0;
    if (n < 1000) return String(n);
    const k = Math.round((n / 1000) * 10) / 10;
    return String(k) + "k";
  }
  g.qtyBadge = qtyBadge;
  if (typeof module !== "undefined" && module.exports) module.exports = { qtyBadge };
})(typeof window !== "undefined" ? window : globalThis);
