"use strict";
// default_alarms.json 의 규칙 id 가 음성 파일표(alarm-audio.js)와 맞는지 확인한다.
const fs = require("fs");
const path = require("path");
const assert = require("assert");

const ROOT = path.join(__dirname, "..");
const alarms = JSON.parse(fs.readFileSync(path.join(ROOT, "src-tauri", "default_alarms.json"), "utf8"));

const win = {};
new Function("window", fs.readFileSync(path.join(ROOT, "src", "alarm-audio.js"), "utf8"))(win);
const clips = win.KKAlarmAudio.clips;

const EXPECT = ["fieldboss_sangun", "fieldboss_haegol", "nakhwa_boss", "nakhwa_lord", "dimension"];

let pass = 0;
assert.strictEqual(alarms.rules.length, 5);
const ids = alarms.rules.map((r) => r.id);
assert.deepStrictEqual(ids.slice().sort(), EXPECT.slice().sort(), "규칙 id 5개 일치");
pass += 2;

alarms.rules.forEach((r) => {
  assert.ok(r.id, "id 있음");
  assert.ok(r.content, "content 있음");
  // 그 규칙의 음성 이름이 파일표에 있고, 파일 경로 접두사가 규칙 id 와 같다.
  const byName = clips[r.voice];
  assert.ok(byName, "음성 파일표에 voice 있음: " + r.voice);
  const url = byName["0"].ruri;
  assert.ok(url.indexOf("/" + r.id + "__") >= 0, "파일 접두사 = 규칙 id: " + r.id + " vs " + url);
  pass += 3;
});

console.log("alarm-rules OK —", pass, "checks");
