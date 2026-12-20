"use strict";
const assert = require("assert");
const { qtyBadge } = require("../src/qtyfmt.js");

const cases = [
  [100, "100"],
  [50, "50"],
  [1, "1"],
  [999, "999"],
  [1000, "1k"],
  [1500, "1.5k"],
  [10000, "10k"],
  [50000, "50k"],
  [100000, "100k"],
  [1234, "1.2k"],
  [0, "0"],
];
for (const [n, want] of cases) {
  const got = qtyBadge(n);
  assert.strictEqual(got, want, `qtyBadge(${n}) = ${got}, want ${want}`);
}
console.log("qtyfmt.test.cjs 통과 (" + cases.length + " cases)");
