"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const SVG_NS = "http://www.w3.org/2000/svg";
const AUTO_CLOSE_MS = 12000;
const MAX_H = 520;
const WIDTH = 300;

const stack = () => document.getElementById("alarm-stack");

function svg(paths, w) {
  const s = document.createElementNS(SVG_NS, "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    if (w) p.setAttribute("stroke-width", w);
    s.appendChild(p);
  }
  return s;
}

// 접힌 아이콘 크기(CSS px, --tile-scale 와 무관). 알람 창 내용 높이에 맞춰 창을 줄이고 우측 하단에 둔다.
function fitWindow() {
  const h = stack().children.length ? Math.min(MAX_H, document.getElementById("alarm-wrap").scrollHeight) : 1;
  invoke("alarm_resize", { w: WIDTH, h: Math.max(1, h) });
}

// 팝업 아랫줄: 시작까지 남은 시간 + 발생 시각. 예) "5분 뒤 시작 · 21:00", "지금 시작 · 21:00".
function subLine(lead, at) {
  const head = lead > 0 ? lead + "분 뒤 시작" : "지금 시작";
  return at ? head + " · " + at : head;
}
// 음성 문구. 예) "필드 보스 산군대호, 5분 뒤 시작해요" / "…, 지금 시작했어요".
function voiceLine(name, lead) {
  const tail = lead > 0 ? ", " + lead + "분 뒤 시작해요" : ", 지금 시작했어요";
  return (name || "") + tail;
}

function closeIfEmpty() {
  if (!stack().children.length) invoke("close_alarm");
}

function addCard(title, sub) {
  const card = document.createElement("div");
  card.className = "alarm-card";

  const ic = document.createElement("span");
  ic.className = "alarm-ic";
  ic.appendChild(svg(["M12 2.5c1 4.5 6 6.5 6 11.5a6 6 0 0 1-12 0c0-3 2-4 2.5-6.5C10.5 8.5 11.5 6 12 2.5z"], 0));

  const tx = document.createElement("span");
  tx.className = "alarm-tx";
  const t = document.createElement("span");
  t.className = "alarm-title";
  t.textContent = title;
  const s = document.createElement("span");
  s.className = "alarm-sub";
  s.textContent = sub;
  tx.appendChild(t);
  tx.appendChild(s);

  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "alarm-close";
  btn.setAttribute("aria-label", "닫기");
  btn.appendChild(svg(["M6 6l12 12M18 6L6 18"], 2.4));

  let timer = 0;
  const remove = () => {
    if (timer) clearTimeout(timer);
    if (card.parentNode) card.remove();
    fitWindow();
    closeIfEmpty();
  };
  btn.addEventListener("click", remove);

  card.appendChild(ic);
  card.appendChild(tx);
  card.appendChild(btn);
  // 새 카드를 맨 위에 쌓는다(창은 우측 하단 기준으로 위로 커짐).
  stack().insertBefore(card, stack().firstChild);
  timer = setTimeout(remove, AUTO_CLOSE_MS);
}

// --- 음성/알림음 ---
let koVoice = null;
let voicesReady = false;
function pickKoVoice() {
  try {
    const list = window.speechSynthesis ? window.speechSynthesis.getVoices() : [];
    if (!list || !list.length) return;
    voicesReady = true;
    koVoice =
      list.find((v) => /heami/i.test(v.name)) ||
      list.find((v) => (v.lang || "").toLowerCase().startsWith("ko")) ||
      null;
  } catch (e) {}
}
function initVoices() {
  if (!window.speechSynthesis) return;
  pickKoVoice();
  window.speechSynthesis.onvoiceschanged = pickKoVoice;
}

let audioCtx = null;
function chime(volume, done) {
  try {
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) {
      if (done) done();
      return;
    }
    if (!audioCtx) audioCtx = new AC();
    if (audioCtx.state === "suspended") audioCtx.resume();
    const now = audioCtx.currentTime;
    const notes = [880, 1174];
    notes.forEach((f, i) => {
      const osc = audioCtx.createOscillator();
      const g = audioCtx.createGain();
      osc.type = "sine";
      osc.frequency.value = f;
      const t0 = now + i * 0.18;
      g.gain.setValueAtTime(0, t0);
      g.gain.linearRampToValueAtTime(Math.max(0, Math.min(1, volume)) * 0.5, t0 + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, t0 + 0.32);
      osc.connect(g).connect(audioCtx.destination);
      osc.start(t0);
      osc.stop(t0 + 0.34);
    });
    setTimeout(() => done && done(), 700);
  } catch (e) {
    if (done) done();
  }
}

// 검증용 로그(테스트가 CDP 로 읽는다). 과하게 쌓이지 않게 최근 50건만.
const alarmLog = [];
function logEvent(kind, extra) {
  alarmLog.push(Object.assign({ t: Date.now(), kind }, extra || {}));
  if (alarmLog.length > 50) alarmLog.shift();
}
window.__alarmLog = alarmLog;

// 음성·알림음을 한 번에 하나씩 차례로 낸다(cancel 로 끊지 않는다). 겹쳐 울려야 하는 알람도
// 앞 문장이 끝난 뒤 다음 문장이 나온다. 큐에 쌓인 항목은 제 차례가 오기 전엔 done 처리되지 않는다.
const sayQueue = [];
let saying = false;

// 알람 이름·시점·선택 목소리에 맞는 유료 음성 mp3 경로. 없으면 "".
function clipUrl(name, lead, sel) {
  const m = window.KKAlarmAudio;
  if (!m || !m.clips) return "";
  const byName = m.clips[name];
  if (!byName) return "";
  const byLead = byName[String(lead)];
  if (!byLead) return "";
  const v = sel === "geonwoo" ? "geonwoo" : "ruri";
  return byLead[v] || byLead[m.default] || "";
}

function pumpQueue() {
  if (saying) return;
  const job = sayQueue.shift();
  if (!job) return;
  saying = true;
  const next = () => {
    saying = false;
    if (job.after) job.after();
    pumpQueue();
  };
  if (job.clip) playClip(job.clip, job.text, job.volume, next);
  else speakOne(job.text, job.volume, next);
}

function enqueueSpeak(text, clip, volume, after) {
  sayQueue.push({ text, clip, volume, after });
  pumpQueue();
}

// 유료 음성 mp3 재생. 실패(파일 없음·재생 거부)면 기존 윈도우 음성(speakOne)으로 폴백,
// 그마저 안 되면 speakOne 이 알림음으로 폴백한다. 음량·끝난 뒤 처리는 음성 경로와 같다.
function playClip(url, text, volume, done) {
  try {
    const a = new Audio(url);
    a.volume = Math.max(0, Math.min(1, volume));
    let finished = false;
    let watchdog = 0;
    const fin = () => {
      if (finished) return;
      finished = true;
      if (watchdog) clearTimeout(watchdog);
      if (done) done();
    };
    const fallback = (why) => {
      if (finished) return;
      finished = true;
      if (watchdog) clearTimeout(watchdog);
      logEvent("clip-fallback", { text, why });
      speakOne(text, volume, done);
    };
    a.onplaying = () => {
      logEvent("clip-start", { text, url });
      if (watchdog) clearTimeout(watchdog);
      watchdog = setTimeout(fin, 15000);
    };
    a.onended = () => {
      logEvent("clip-end", { text });
      fin();
    };
    a.onerror = () => fallback("error");
    watchdog = setTimeout(fin, 15000);
    window.__lastAudio = a;
    const pr = a.play();
    if (pr && pr.catch) pr.catch(() => fallback("play-reject"));
  } catch (e) {
    logEvent("clip-ex", { text, ex: String(e) });
    speakOne(text, volume, done);
  }
}

function speakOne(text, volume, done) {
  if (!voicesReady) pickKoVoice();
  if (!window.speechSynthesis || !koVoice) {
    logEvent("chime", { text });
    chime(volume, done);
    return;
  }
  try {
    const u = new SpeechSynthesisUtterance(text);
    u.voice = koVoice;
    u.lang = koVoice.lang || "ko-KR";
    u.volume = Math.max(0, Math.min(1, volume));
    u.rate = 1.0;
    let finished = false;
    let watchdog = 0;
    const finish = () => {
      if (finished) return;
      finished = true;
      if (watchdog) clearTimeout(watchdog);
      if (done) done();
    };
    // 시작 전엔 done 하지 않는다. 시작하면 감시 타이머를 다시 건다(문장이 길어도 중간에 끊기지 않게).
    u.onstart = () => {
      logEvent("voice-start", { text });
      if (watchdog) clearTimeout(watchdog);
      watchdog = setTimeout(finish, 15000);
    };
    u.onend = () => {
      logEvent("voice-end", { text });
      finish();
    };
    u.onerror = (e) => {
      if (finished) return;
      finished = true;
      if (watchdog) clearTimeout(watchdog);
      logEvent("voice-error", { text, err: (e && e.error) || "" });
      chime(volume, done);
    };
    // onstart 가 아예 안 오는 환경 대비(넉넉히). 시작하면 onstart 에서 다시 잡는다.
    watchdog = setTimeout(finish, 15000);
    window.speechSynthesis.speak(u);
  } catch (e) {
    logEvent("chime", { text, ex: String(e) });
    chime(volume, done);
  }
}

async function init() {
  initVoices();
  fitWindow();
  await listen("alarm-fire", (ev) => {
    const p = ev.payload || {};
    const lead = Number(p.lead) || 0;
    logEvent("fire", { title: p.title, lead, at: p.at, popup: !!p.popupOn, voice: !!p.voiceOn });
    if (p.popupOn) {
      addCard(p.title || "", subLine(lead, p.at));
    }
    fitWindow();
    if (p.voiceOn) {
      const name = p.voice || p.title || "";
      const clip = clipUrl(name, lead, p.voiceName);
      enqueueSpeak(voiceLine(name, lead), clip, Number(p.volume), () => {
        if (!p.popupOn) closeIfEmpty();
      });
    } else if (!p.popupOn) {
      closeIfEmpty();
    }
  });
}

window.addEventListener("DOMContentLoaded", init);
