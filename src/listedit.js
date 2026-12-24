// 목록 편집 탭. 글자는 textContent 로만 넣는다(innerHTML 금지). 색은 styles.css 토큰을 쓴다.
// window.KKListEdit.mount(rootEl, api) -> { refresh }
//   api = { getState, setVisible(id,bool), saveItem(item)->saved, deleteItem(id), restoreDefaults }
//   state = get_state 페이로드(tasks 는 이미 custom 이 합쳐진 것, visible 맵 포함).
//
// 아이콘 꾸러미(window.KKIconPack)는 아이콘 전용이다: { name, icon, cat, alias?: string[] }.
// 「+ 추가」는 바로 입력 폼을 연다(아이콘→제목→설명→카테고리→주기). 아이콘은 폼 안에서
// 「아이콘 고르기」로 펼쳐 검색·분류로 고른다. 「뺀 항목」 탭에서 내 목록에서 뺀 기본 항목을 되돌린다.
"use strict";

(function () {
  const ICON_ORIGIN = "https://kkaebigg.com";
  const ICON_RE = /^\/assets\/[\w\-/]+\.(webp|png)$/;
  // 기간 탭은 메인 화면과 같은 이름·순서로 「오늘·이번주·이번달」 3개 고정이다.
  // 사용자가 탭을 더하거나 이름을 바꿀 수 없다(항목의 카테고리만 직접 입력 가능).
  const PERIODS = [
    ["daily", "오늘"],
    ["weekly", "이번주"],
    ["monthly", "이번달"],
  ];
  // 기본 항목의 2주(biweekly) 주기는 메인처럼 「이번주」 탭에 함께 보인다.
  const PLABEL = { daily: "오늘", weekly: "이번주", biweekly: "이번주", monthly: "이번달" };
  const ADD_LABEL = { daily: "오늘에 추가", weekly: "이번주에 추가", monthly: "이번달에 추가" };
  // 탭(curPeriod)이 그 항목의 period 를 포함하는지. 이번주 탭은 weekly + biweekly 를 함께 담는다.
  function inPeriod(itemPeriod, tab) {
    if (tab === "weekly") return itemPeriod === "weekly" || itemPeriod === "biweekly";
    return itemPeriod === tab;
  }
  // 아이콘 분류 칩 순서(꾸러미에 없는 분류는 자동으로 빠진다).
  const CAT_ORDER = ["컨텐츠", "재료·소모품", "상자", "화폐", "탈것·펫"];
  const TYPED = "__typed__";
  const MAX_NAME = 60;
  const MAX_DESC = 200;
  const MAX_GROUP_NAME = 40;
  const SVG_NS = "http://www.w3.org/2000/svg";

  function elt(tag, cls, text) {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }
  function svgIcon(paths, strokeW) {
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    for (const d of paths) {
      const p = document.createElementNS(SVG_NS, "path");
      p.setAttribute("d", d);
      if (strokeW) p.setAttribute("stroke-width", String(strokeW));
      svg.appendChild(p);
    }
    return svg;
  }
  const ICO = {
    minus: ["M5 12h14"],
    plus: ["M12 5v14M5 12h14"],
    close: ["M6 6l12 12M18 6L6 18"],
    pencil: ["M4 20h4L18.5 9.5a2 2 0 0 0-2.8-2.8L5 17.2z", "M14.5 7.5l2.8 2.8"],
    box: ["M4 7l8-4 8 4v10l-8 4-8-4z", "M4 7l8 4 8-4M12 11v10"],
  };
  function iconImg(icon) {
    const img = elt("img");
    img.alt = "";
    img.draggable = false;
    img.loading = "lazy";
    img.referrerPolicy = "no-referrer";
    img.src = ICON_ORIGIN + icon;
    return img;
  }
  function iconBox(cls, icon) {
    const box = elt("span", cls);
    if (typeof icon === "string" && ICON_RE.test(icon)) box.appendChild(iconImg(icon));
    else box.appendChild(svgIcon(ICO.box));
    return box;
  }
  function iconBtn(cls, paths, label) {
    const b = elt("button", cls);
    b.type = "button";
    b.setAttribute("aria-label", label);
    b.title = label;
    b.appendChild(svgIcon(paths));
    return b;
  }
  function newId() {
    return "u-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 7);
  }
  function newTypedGroupId() {
    return "ug-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 6);
  }
  function isCustom(id) {
    return typeof id === "string" && id.indexOf("u-") === 0;
  }
  function norm(s) {
    return (s || "").toString().toLowerCase();
  }
  // 아이콘 꾸러미 항목이 검색어에 걸리는지(이름 + 별칭).
  function packMatch(e, q) {
    if (!q) return true;
    const nq = norm(q);
    if (norm(e.name).indexOf(nq) >= 0) return true;
    return Array.isArray(e.alias) && e.alias.some((a) => norm(a).indexOf(nq) >= 0);
  }

  function mount(root, api) {
    const rawPack = Array.isArray(window.KKIconPack) ? window.KKIconPack : [];
    // 꾸러미는 경로 형식이 맞는 것만 쓴다.
    const pack = rawPack.filter((e) => e && typeof e.icon === "string" && ICON_RE.test(e.icon) && e.name);
    // 꾸러미에 실제로 있는 분류만, 정해진 순서로.
    const packCats = (() => {
      const present = new Set(pack.map((e) => e.cat).filter(Boolean));
      const out = CAT_ORDER.filter((c) => present.has(c));
      for (const c of present) if (out.indexOf(c) < 0) out.push(c);
      return out;
    })();

    let state = null;
    let curPeriod = "daily";
    let undoTimer = 0;

    root.textContent = "";
    root.classList.add("kklist");

    // ── 머리: 기간 탭 + 추가 ───────────────────────────
    const head = elt("div", "kklist-head");
    const tabs = elt("div", "kklist-tabs");
    tabs.setAttribute("role", "tablist");
    const tabBtns = {};
    PERIODS.forEach(([p, label]) => {
      const b = elt("button", "kktab", label);
      b.type = "button";
      b.setAttribute("role", "tab");
      b.addEventListener("click", () => {
        curPeriod = p;
        syncTabs();
        renderList();
      });
      tabBtns[p] = b;
      tabs.appendChild(b);
    });
    const addBtn = elt("button", "kkbtn kkbtn-primary", "+ 추가");
    addBtn.type = "button";
    addBtn.addEventListener("click", () => openForm(null));
    const restoreBtn = elt("button", "kkbtn", "기본 목록으로 되돌리기");
    restoreBtn.type = "button";
    restoreBtn.addEventListener("click", async () => {
      restoreBtn.disabled = true;
      try {
        await api.restoreDefaults();
        await refresh();
      } finally {
        restoreBtn.disabled = false;
      }
    });
    head.appendChild(tabs);
    head.appendChild(addBtn);
    root.appendChild(head);
    // 되돌리기 버튼은 탭 줄 아래에 폭을 꽉 채워 둔다.
    const restoreRow = elt("div", "kklist-head");
    restoreRow.style.borderBottom = "0";
    restoreRow.style.paddingBottom = "0";
    restoreRow.style.marginTop = "6px";
    restoreBtn.style.flex = "1 1 auto";
    restoreRow.appendChild(restoreBtn);
    root.appendChild(restoreRow);

    const body = elt("div", "kklist-body");
    root.appendChild(body);

    // ── 되돌리기 토스트 ───────────────────────────────
    const undo = elt("div", "kkundo");
    undo.hidden = true;
    const undoMsg = elt("span", "kkundo-msg");
    const undoBtn = elt("button", "kkundo-btn", "되돌리기");
    undoBtn.type = "button";
    undo.appendChild(undoMsg);
    undo.appendChild(undoBtn);
    root.appendChild(undo);
    function hideUndo() {
      undo.hidden = true;
      if (undoTimer) {
        clearTimeout(undoTimer);
        undoTimer = 0;
      }
      undoBtn.onclick = null;
    }
    function showUndo(msg, fn) {
      undoMsg.textContent = msg;
      undo.hidden = false;
      undoBtn.onclick = async () => {
        hideUndo();
        await fn();
      };
      if (undoTimer) clearTimeout(undoTimer);
      undoTimer = setTimeout(hideUndo, 6000);
    }

    // ── 추가·수정 패널 ───────────────────────────────
    const panel = elt("div", "kkpanel");
    panel.hidden = true;
    root.appendChild(panel);

    function syncTabs() {
      PERIODS.forEach(([p]) => {
        const on = p === curPeriod;
        tabBtns[p].classList.toggle("on", on);
        tabBtns[p].setAttribute("aria-selected", on ? "true" : "false");
      });
    }

    function groupName(gid) {
      const g = state.tasks.groups.find((x) => x.id === gid);
      return g ? g.name : gid;
    }
    function toCustom(it) {
      return {
        id: it.id,
        period: it.period,
        group: it.group,
        group_name: groupName(it.group),
        name: it.name,
        desc: it.desc || "",
        icon: it.icon || null,
      };
    }

    function renderList() {
      body.textContent = "";
      if (!state) return;
      const items = state.tasks.items.filter(
        (it) => inPeriod(it.period, curPeriod) && state.visible[it.id] !== false
      );
      let any = false;
      for (const g of state.tasks.groups) {
        const rows = items.filter((it) => it.group === g.id);
        if (!rows.length) continue;
        any = true;
        body.appendChild(elt("div", "kkgh", g.name));
        for (const it of rows) body.appendChild(buildRow(it));
      }
      if (!any) {
        body.appendChild(elt("div", "kkempty", "이 주기에는 항목이 없어요. + 추가로 넣어 보세요."));
      }
    }

    function buildRow(it) {
      const row = elt("div", "kkrow");
      row.appendChild(iconBox("kkic", it.icon));
      const tx = elt("div", "kktx");
      const nm = elt("span", "kknm");
      nm.appendChild(document.createTextNode(it.name));
      if (isCustom(it.id)) nm.appendChild(elt("span", "kkmine", "내 것"));
      tx.appendChild(nm);
      if (it.desc) tx.appendChild(elt("span", "kkds", it.desc));
      row.appendChild(tx);

      if (isCustom(it.id)) {
        const edit = iconBtn("kkrow-edit", ICO.pencil, it.name + " 수정");
        edit.addEventListener("click", () => openForm(toCustom(it)));
        row.appendChild(edit);
        const del = iconBtn("kkrow-del", ICO.minus, it.name + " 삭제");
        del.addEventListener("click", async () => {
          const snap = toCustom(it);
          await api.deleteItem(it.id);
          await refresh();
          showUndo("'" + snap.name + "' 삭제됨", async () => {
            await api.saveItem(snap);
            await refresh();
          });
        });
        row.appendChild(del);
      } else {
        const del = iconBtn("kkrow-del", ICO.minus, it.name + " 빼기");
        del.addEventListener("click", async () => {
          await api.setVisible(it.id, false);
          await refresh();
        });
        row.appendChild(del);
      }
      return row;
    }

    // ── 패널 공통 ────────────────────────────────────
    function closePanel() {
      panel.hidden = true;
      panel.classList.remove("choosing");
      panel.textContent = "";
      addBtn.focus();
    }
    function panelShell(title) {
      panel.textContent = "";
      const ph = elt("div", "kkpanel-head");
      ph.appendChild(elt("div", "kkpanel-title", title));
      const close = iconBtn("kkpanel-close", ICO.close, "닫기");
      close.addEventListener("click", closePanel);
      ph.appendChild(close);
      panel.appendChild(ph);
    }

    // ── 뺀 항목(되돌리기) ─────────────────────────────
    function renderRemoved(pbody) {
      pbody.textContent = "";
      const removed = state.tasks.items.filter((it) => !isCustom(it.id) && state.visible[it.id] === false);
      if (!removed.length) {
        pbody.appendChild(elt("div", "kkempty", "뺀 항목이 없어요."));
        return;
      }
      for (const it of removed) {
        const b = elt("button", "kkpick");
        b.type = "button";
        b.setAttribute("aria-label", it.name + " 되돌리기");
        b.appendChild(iconBox("kkic", it.icon));
        const tx = elt("div", "kktx");
        tx.appendChild(elt("span", "kknm", it.name));
        // 주기 표시는 오늘/이번주/이번달로 통일(2주 기본 항목은 이번주로 보인다).
        if (PLABEL[it.period]) tx.appendChild(elt("span", "kkds", PLABEL[it.period]));
        b.appendChild(tx);
        b.appendChild(elt("span", "kkpick-tag", "되돌리기"));
        b.addEventListener("click", async () => {
          await api.setVisible(it.id, true);
          await refresh();
          renderRemoved(pbody);
        });
        pbody.appendChild(b);
      }
    }

    // ── 추가·수정 폼 ─────────────────────────────────
    function openForm(initial) {
      hideUndo();
      const editing = !!(initial && initial.id);
      const data = initial || {
        id: "",
        period: curPeriod,
        group: (state.tasks.groups[0] && state.tasks.groups[0].id) || "",
        group_name: "",
        name: "",
        desc: "",
        icon: null,
      };
      let formIcon = data.icon && ICON_RE.test(data.icon) ? data.icon : null;

      // 새 항목은 지금 열려 있는 기간 탭에 들어간다. 제목에 들어갈 곳을 보여 준다.
      panelShell(editing ? "항목 수정" : (ADD_LABEL[curPeriod] || "항목 추가"));
      panel.hidden = false; // 폼 패널을 실제로 보이게 한다.

      // 추가일 때만 「입력 / 뺀 항목」 두 탭. 수정은 폼만.
      const pbody = elt("div", "kkpanel-body");
      let formWrap = pbody;
      if (!editing) {
        const rtabs = elt("div", "kkroute");
        rtabs.setAttribute("role", "tablist");
        const formTab = elt("button", "kktab on", "입력");
        formTab.type = "button";
        formTab.setAttribute("role", "tab");
        const rmTab = elt("button", "kktab", "뺀 항목");
        rmTab.type = "button";
        rmTab.setAttribute("role", "tab");
        rtabs.appendChild(formTab);
        rtabs.appendChild(rmTab);
        panel.appendChild(rtabs);
        formWrap = elt("div");
        const rmWrap = elt("div");
        rmWrap.hidden = true;
        pbody.appendChild(formWrap);
        pbody.appendChild(rmWrap);
        formTab.addEventListener("click", () => {
          formTab.classList.add("on");
          rmTab.classList.remove("on");
          formWrap.hidden = false;
          rmWrap.hidden = true;
        });
        rmTab.addEventListener("click", () => {
          rmTab.classList.add("on");
          formTab.classList.remove("on");
          formWrap.hidden = true;
          rmWrap.hidden = false;
          renderRemoved(rmWrap);
        });
      }
      panel.appendChild(pbody);

      const form = elt("form", "kkform");
      form.setAttribute("novalidate", "");
      formWrap.appendChild(form);

      // 아이콘(미리보기 + 고르기)
      const icoWrap = elt("div", "kkfield");
      icoWrap.appendChild(labelFor("아이콘"));
      const icoRow = elt("div", "kkrowflex");
      let prev = iconBox("kkicon-prev", formIcon);
      const pickIcoBtn = elt("button", "kkbtn", "아이콘 고르기");
      pickIcoBtn.type = "button";
      icoRow.appendChild(prev);
      icoRow.appendChild(pickIcoBtn);
      icoWrap.appendChild(icoRow);
      const chooser = buildChooser();
      icoWrap.appendChild(chooser.el);
      form.appendChild(icoWrap);

      function setIcon(ic) {
        formIcon = ic && ICON_RE.test(ic) ? ic : null;
        const fresh = iconBox("kkicon-prev", formIcon);
        prev.replaceWith(fresh);
        prev = fresh;
      }
      pickIcoBtn.addEventListener("click", () => {
        if (chooser.el.hidden) chooser.open(formIcon);
        else chooser.close();
      });

      // 제목 / 설명
      const nameIn = fieldInput(form, "제목", data.name, MAX_NAME);
      const descIn = fieldInput(form, "설명 (선택)", data.desc, MAX_DESC);

      // 카테고리
      const catWrap = elt("div", "kkfield");
      catWrap.appendChild(labelFor("카테고리"));
      const catSel = elt("select", "kkselect");
      state.tasks.groups.forEach((g) => {
        const o = elt("option", null, g.name);
        o.value = g.id;
        catSel.appendChild(o);
      });
      const typedOpt = elt("option", null, "직접 입력…");
      typedOpt.value = TYPED;
      catSel.appendChild(typedOpt);
      const typedIn = elt("input", "kkinput");
      typedIn.type = "text";
      typedIn.placeholder = "새 카테고리 이름";
      typedIn.maxLength = MAX_GROUP_NAME;
      typedIn.hidden = true;
      if (data.group && data.group.indexOf("ug-") === 0) {
        catSel.value = TYPED;
        typedIn.hidden = false;
        typedIn.value = data.group_name || "";
      } else if (state.tasks.groups.some((g) => g.id === data.group)) {
        catSel.value = data.group;
      }
      catSel.addEventListener("change", () => {
        typedIn.hidden = catSel.value !== TYPED;
        if (!typedIn.hidden) typedIn.focus();
      });
      catWrap.appendChild(catSel);
      catWrap.appendChild(typedIn);
      form.appendChild(catWrap);

      // 주기 선택칸은 없앴다. 새 항목은 열려 있는 탭(curPeriod)에, 수정은 기존 주기를 그대로 둔다.
      // (예전에 biweekly 로 만든 사용자 항목도 수정 때 주기가 바뀌지 않는다.)
      const itemPeriod = editing ? data.period : curPeriod;

      // 오류 줄 + 버튼
      const err = elt("div", "kkerr");
      err.setAttribute("role", "alert");
      form.appendChild(err);
      const foot = elt("div", "kkform-foot");
      const cancel = elt("button", "kkbtn", "취소");
      cancel.type = "button";
      cancel.addEventListener("click", closePanel);
      const save = elt("button", "kkbtn kkbtn-primary", editing ? "저장" : "추가");
      save.type = "submit";
      foot.appendChild(cancel);
      foot.appendChild(save);
      form.appendChild(foot);

      form.addEventListener("submit", async (ev) => {
        ev.preventDefault();
        err.textContent = "";
        const name = nameIn.value.trim();
        if (!name) {
          err.textContent = "제목을 적어 주세요.";
          nameIn.focus();
          return;
        }
        let group, group_name;
        if (catSel.value === TYPED) {
          group_name = typedIn.value.trim();
          if (!group_name) {
            err.textContent = "카테고리 이름을 적어 주세요.";
            typedIn.focus();
            return;
          }
          group = data.group && data.group.indexOf("ug-") === 0 ? data.group : newTypedGroupId();
        } else {
          group = catSel.value;
          group_name = groupName(group);
        }
        const item = {
          id: editing ? data.id : newId(),
          period: itemPeriod,
          group: group,
          group_name: group_name,
          name: name,
          desc: descIn.value.trim(),
          icon: formIcon,
        };
        save.disabled = true;
        try {
          await api.saveItem(item);
          await refresh();
          closePanel();
        } catch (e) {
          err.textContent = String((e && e.message) || e || "저장하지 못했어요.");
          save.disabled = false;
        }
      });

      // ── 아이콘 고르기(같은 패널 안에서 펼침) ──────────
      function buildChooser() {
        const wrap = elt("div", "kkchooser");
        wrap.hidden = true;
        // 도구 줄: 검색 + 아이콘 없음
        const tool = elt("div", "kkchooser-tool");
        const search = elt("input", "kksearch");
        search.type = "search";
        search.placeholder = "이름으로 찾기";
        search.setAttribute("aria-label", "아이콘 이름으로 찾기");
        const noneBtn = elt("button", "kkbtn", "아이콘 없음");
        noneBtn.type = "button";
        tool.appendChild(search);
        tool.appendChild(noneBtn);
        wrap.appendChild(tool);
        // 분류 칩
        const chips = elt("div", "kkchips");
        chips.setAttribute("role", "group");
        chips.setAttribute("aria-label", "분류");
        wrap.appendChild(chips);
        let curCat = "__all__";
        const chipBtns = [];
        function addChip(value, label) {
          const c = elt("button", "kkchip", label);
          c.type = "button";
          c.addEventListener("click", () => {
            curCat = value;
            chipBtns.forEach((x) => x.classList.toggle("on", x === c));
            draw();
          });
          chipBtns.push(c);
          chips.appendChild(c);
          return c;
        }
        addChip("__all__", "전체").classList.add("on");
        packCats.forEach((c) => addChip(c, c));
        // 격자
        const grid = elt("div", "kkicons-grid");
        wrap.appendChild(grid);
        const emptyMsg = elt("div", "kkempty", "맞는 아이콘이 없어요.");
        emptyMsg.hidden = true;
        wrap.appendChild(emptyMsg);

        function draw() {
          grid.textContent = "";
          const q = search.value.trim();
          const hits = pack.filter(
            (e) => (curCat === "__all__" || e.cat === curCat) && packMatch(e, q)
          );
          emptyMsg.hidden = hits.length > 0;
          for (const e of hits) {
            const cell = elt("button", "kkicon-opt" + (e.icon === formIcon ? " on" : ""));
            cell.type = "button";
            cell.title = e.name;
            cell.setAttribute("aria-label", e.name);
            if (e.icon === formIcon) cell.setAttribute("aria-current", "true");
            cell.appendChild(iconImg(e.icon));
            cell.addEventListener("click", () => {
              setIcon(e.icon);
              close();
            });
            grid.appendChild(cell);
          }
        }
        function open(selected) {
          wrap.hidden = false;
          // 고르기가 열리면 패널을 「choosing」 으로: 바깥 스크롤을 끄고 격자만 스크롤되게 한다.
          panel.classList.add("choosing");
          pickIcoBtn.setAttribute("aria-expanded", "true");
          // 현재 선택을 반영해 다시 그린다.
          draw();
          search.focus();
        }
        function close() {
          wrap.hidden = true;
          panel.classList.remove("choosing");
          pickIcoBtn.setAttribute("aria-expanded", "false");
          pickIcoBtn.focus();
        }
        noneBtn.addEventListener("click", () => {
          setIcon(null);
          close();
        });
        // 검색칸 Enter 가 폼을 제출하지 않게, Esc 는 고르기만 닫게.
        search.addEventListener("keydown", (e) => {
          if (e.key === "Enter") {
            e.preventDefault();
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            close();
          }
        });
        search.addEventListener("input", draw);
        return { el: wrap, open, close };
      }

      nameIn.focus();
    }

    function labelFor(text) {
      return elt("label", null, text);
    }
    function addField(form, label, control) {
      const f = elt("div", "kkfield");
      f.appendChild(labelFor(label));
      f.appendChild(control);
      form.appendChild(f);
      return control;
    }
    function fieldInput(form, label, value, maxLen) {
      const inp = elt("input", "kkinput");
      inp.type = "text";
      inp.value = value || "";
      if (maxLen) inp.maxLength = maxLen;
      addField(form, label, inp);
      return inp;
    }

    // Esc: 패널이 열려 있으면 패널만 닫고(설정 창은 닫지 않게) 막는다.
    // (아이콘 고르기가 열려 있으면 검색칸이 Esc 를 먼저 먹어 고르기만 닫는다.)
    root.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && !panel.hidden) {
        e.preventDefault();
        e.stopPropagation();
        closePanel();
      }
    });

    async function refresh() {
      state = await api.getState();
      if (!PERIODS.some((p) => p[0] === curPeriod)) curPeriod = "daily";
      syncTabs();
      renderList();
    }

    syncTabs();
    refresh();
    return { refresh };
  }

  window.KKListEdit = { mount };
})();
