"use strict";
// 알람 음성 파일 표(alarm-audio.js)와 실제 mp3 존재를 확인한다.
const fs = require("fs");
const path = require("path");
const assert = require("assert");

const SRC = path.join(__dirname, "..", "src");
const NAMES = [
  "필드 보스 산군대호",
  "필드 보스 해골장군",
  "낙화의 전장 보스 타임",
  "낙화의 주인",
  "차원 점령전",
];
const LEADS = [0, 1, 3, 5, 10];
const VOICES = ["ruri", "geonwoo"];

// alarm-audio.js 를 window 섀도로 로드.
const win = {};
const code = fs.readFileSync(path.join(SRC, "alarm-audio.js"), "utf8");
new Function("window", code)(win);
const m = win.KKAlarmAudio;

let pass = 0;
function ok(cond, msg) {
  assert.ok(cond, msg);
  pass++;
}

ok(m && m.clips, "KKAlarmAudio.clips 있음");
assert.deepStrictEqual(m.voices, VOICES, "voices = ruri, geonwoo");
assert.strictEqual(m.default, "ruri", "기본 목소리 루리");
pass += 2;

let files = 0;
NAMES.forEach((nm) => {
  ok(m.clips[nm], "이름 있음: " + nm);
  LEADS.forEach((ld) => {
    const entry = m.clips[nm][String(ld)];
    ok(entry, "시점 있음: " + nm + " l" + ld);
    VOICES.forEach((v) => {
      const rel = entry[v];
      ok(rel, "경로 있음: " + nm + " l" + ld + " " + v);
      const abs = path.join(SRC, rel.replace(/\//g, path.sep));
      const st = fs.statSync(abs);
      ok(st.size > 2000, "mp3 비어있지 않음: " + rel + " (" + st.size + "B)");
      files++;
    });
  });
});
assert.strictEqual(files, NAMES.length * LEADS.length * VOICES.length, "총 50개 경로");
assert.strictEqual(files, 50);
pass += 2;

console.log("alarm-audio OK —", pass, "checks,", files, "mp3 files exist");
