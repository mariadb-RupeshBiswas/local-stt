// Main window: History, Model, Settings. Talks to the app only through the commands and events in the UI contract.
(function () {
  "use strict";

  var SVG_NS = "http://www.w3.org/2000/svg";
  var MODIFIER_ORDER = ["Fn", "Ctrl", "Alt", "Shift", "Meta"]; // local fallback only, the app display string wins
  var MAC_KEYS = { Fn: "fn", Ctrl: "Control", Alt: "Option", Shift: "Shift", Meta: "Command" };
  var WINDOWS_KEYS = { Fn: "Fn", Ctrl: "Ctrl", Alt: "Alt", Shift: "Shift", Meta: "Win" };
  var KEY_ALIASES = { fn: "Fn", ctrl: "Ctrl", control: "Ctrl", alt: "Alt", option: "Alt", shift: "Shift", cmd: "Meta", command: "Meta", win: "Meta", meta: "Meta" };
  var ARCH_LABELS = { macos: { aarch64: "Apple silicon", arm64: "Apple silicon" }, windows: { x86_64: "64-bit", x64: "64-bit", amd64: "64-bit" } };
  var DEFAULT_COMBO = {
    macos: { modifiers: ["Fn", "Shift"], key: null },
    windows: { modifiers: ["Ctrl", "Alt"], key: null }
  };
  var DEFAULT_TOGGLE = {
    macos: { modifiers: ["Fn", "Shift"], key: "Space" },
    windows: { modifiers: ["Ctrl", "Alt"], key: "Space" }
  };
  // config field and spoken name per shortcut slot
  var SLOTS = {
    hold: { field: "hotkey", name: "Push to talk" },
    toggle: { field: "toggle_hotkey", name: "Hands-free" },
    edit: { field: "edit_hotkey", name: "Edit selection" }
  };
  var HISTORY_SHOWN = 500; // how many dictations the newest list holds; Search reaches the rest
  var WORDS_MAX = 200; // entries in each Words list, as the app keeps them
  var WORD_CHARS = 100; // characters in each entry
  var TABS = [
    { value: "history", label: "History" },
    { value: "notes", label: "Notes" },
    { value: "insights", label: "Insights" },
    { value: "model", label: "Model" },
    { value: "settings", label: "Settings" }
  ];
  var LANGUAGES = ("en:English|zh:Chinese|de:German|es:Spanish|ru:Russian|ko:Korean|fr:French|ja:Japanese|pt:Portuguese|tr:Turkish|" +
    "pl:Polish|ca:Catalan|nl:Dutch|ar:Arabic|sv:Swedish|it:Italian|id:Indonesian|hi:Hindi|fi:Finnish|vi:Vietnamese|he:Hebrew|" +
    "uk:Ukrainian|el:Greek|ms:Malay|cs:Czech|ro:Romanian|da:Danish|hu:Hungarian|ta:Tamil|no:Norwegian|th:Thai|ur:Urdu|hr:Croatian|" +
    "bg:Bulgarian|lt:Lithuanian|la:Latin|mi:Maori|ml:Malayalam|cy:Welsh|sk:Slovak|te:Telugu|fa:Persian|lv:Latvian|bn:Bengali|" +
    "sr:Serbian|az:Azerbaijani|sl:Slovenian|kn:Kannada|et:Estonian|mk:Macedonian|br:Breton|eu:Basque|is:Icelandic|hy:Armenian|" +
    "ne:Nepali|mn:Mongolian|bs:Bosnian|kk:Kazakh|sq:Albanian|sw:Swahili|gl:Galician|mr:Marathi|pa:Punjabi|si:Sinhala|km:Khmer|" +
    "sn:Shona|yo:Yoruba|so:Somali|af:Afrikaans|oc:Occitan|ka:Georgian|be:Belarusian|tg:Tajik|sd:Sindhi|gu:Gujarati|am:Amharic|" +
    "yi:Yiddish|lo:Lao|uz:Uzbek|fo:Faroese|ht:Haitian Creole|ps:Pashto|tk:Turkmen|nn:Nynorsk|mt:Maltese|sa:Sanskrit|" +
    "lb:Luxembourgish|my:Myanmar|bo:Tibetan|tl:Tagalog|mg:Malagasy|as:Assamese|tt:Tatar|haw:Hawaiian|ln:Lingala|ha:Hausa|" +
    "ba:Bashkir|jw:Javanese|su:Sundanese").split("|").map(function (pair) {
    var cut = pair.indexOf(":");
    return { value: pair.slice(0, cut), label: pair.slice(cut + 1) };
  }).sort(function (a, b) {
    return a.label < b.label ? -1 : a.label > b.label ? 1 : 0;
  });

  var ICONS = {
    copy: ["M11.5 9h6A2.5 2.5 0 0 1 20 11.5v6a2.5 2.5 0 0 1-2.5 2.5h-6A2.5 2.5 0 0 1 9 17.5v-6A2.5 2.5 0 0 1 11.5 9Z", "M5 15V6.5A2.5 2.5 0 0 1 7.5 4H15"],
    check: ["M5 12.5l4.5 4.5L19 7.5"],
    search: ["M11 4.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13Z", "M16 16l4 4"],
    close: ["M7 7l10 10M17 7 7 17"],
    info: ["M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17Z", "M12 11v5", "M12 8h.01"],
    trash: ["M5 7h14", "M10 7V5h4v2", "M7 7l1 12h8l1-12", "M10.5 10.5v5M13.5 10.5v5"],
    chevron: ["M9 6l6 6-6 6"],
    freeze: ["M12 4v16", "M5.1 8l13.8 8", "M18.9 8 5.1 16"],
    minus: ["M8 12h8"],
    plus: ["M12 8v8M8 12h8"],
    up: ["M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17Z", "M12 16.5v-8", "M8.6 11.6 12 8.2l3.4 3.4"]
  };

  // ---------- small DOM helpers (text always goes through textContent) ----------

  function h(tag, attrs) {
    var node = document.createElement(tag);
    var props = attrs || {};
    Object.keys(props).forEach(function (key) {
      var value = props[key];
      if (value === null || value === undefined || value === false) return;
      if (key === "class") node.className = value;
      else if (key === "text") node.textContent = value;
      else if (key.indexOf("on") === 0) node.addEventListener(key.slice(2), value);
      else if (key === "hidden" || key === "disabled") node[key] = true;
      else node.setAttribute(key, value === true ? "" : String(value));
    });
    for (var i = 2; i < arguments.length; i++) append(node, arguments[i]);
    return node;
  }

  function append(parent, child) {
    if (child === null || child === undefined || child === false) return;
    if (Array.isArray(child)) child.forEach(function (c) { append(parent, c); });
    else if (typeof child === "string") parent.appendChild(document.createTextNode(child));
    else parent.appendChild(child);
  }

  function icon(name) {
    var svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("class", "ic ic-" + name);
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    ICONS[name].forEach(function (d) {
      var path = document.createElementNS(SVG_NS, "path");
      path.setAttribute("d", d);
      svg.appendChild(path);
    });
    return svg;
  }

  function clear(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
  }

  // ---------- formatting ----------

  function dash(value) {
    if (value === null || value === undefined || value === "") return "-";
    if (typeof value === "number" && !isFinite(value)) return "-";
    return String(value);
  }

  function errText(err) {
    if (typeof err === "string" && err) return err;
    if (err && typeof err.message === "string" && err.message) return err.message;
    return "Something went wrong.";
  }

  // the app's wording for a stop the user asked for; shown as a neutral note, never as an error
  function isStopped(message) {
    return typeof message === "string" && /^(Download|Summary) stopped\./.test(message);
  }

  function resultsText(count) {
    return count === 0 ? "No results." : count === 1 ? "1 result." : count + " results.";
  }

  function debounce(fn, ms) {
    var timer = 0;
    function run() {
      clearTimeout(timer);
      timer = setTimeout(fn, ms);
    }
    run.cancel = function () { clearTimeout(timer); };
    return run;
  }

  // the control a rebuild replaced, found again by its data-focus key
  function findFocus(root, key) {
    return Array.prototype.find.call(root.querySelectorAll("[data-focus]"), function (node) { return node.dataset.focus === key; }) || null;
  }

  // rebuilds root, then puts focus back on the control with the same key (or the first alternative that exists)
  function keepFocus(root, rebuild, alternatives) {
    var active = document.activeElement;
    var key = active && root.contains(active) && active.dataset ? active.dataset.focus || "" : "";
    rebuild();
    if (!key) return;
    var keys = [key].concat(alternatives ? alternatives(key) : []);
    for (var i = 0; i < keys.length; i++) {
      var back = findFocus(root, keys[i]);
      if (back) {
        back.focus();
        return;
      }
    }
  }

  function mb(bytes) {
    return typeof bytes === "number" && isFinite(bytes) ? Math.round(bytes / 1048576) + " MB" : "-";
  }

  function keyName(modifier, platform) {
    return (platform === "windows" ? WINDOWS_KEYS : MAC_KEYS)[modifier];
  }

  function comboParts(combo, platform) {
    if (!combo || !Array.isArray(combo.modifiers)) return [];
    var parts = MODIFIER_ORDER.filter(function (m) { return combo.modifiers.indexOf(m) !== -1; }).map(function (m) { return keyName(m, platform); });
    if (combo.key) parts.push(combo.key);
    return parts;
  }

  // the app sends text like "Ctrl + Alt"; rename its modifiers to this platform's keycap names
  function displayParts(display, platform) {
    return display.split(" + ").map(function (token) {
      var modifier = KEY_ALIASES[token.toLowerCase()];
      return modifier ? keyName(modifier, platform) : token;
    });
  }

  // one empty error per shortcut slot
  function noHotkeyErrors() {
    return { hold: "", toggle: "", edit: "" };
  }

  function sameCombo(a, b) {
    return JSON.stringify(comboParts(a, "macos")) === JSON.stringify(comboParts(b, "macos"));
  }

  function systemLabel(hw, platform) {
    if (!hw.os && !hw.arch) return "-";
    var arch = hw.arch ? (ARCH_LABELS[platform] || {})[String(hw.arch).toLowerCase()] || hw.arch : null;
    return [hw.os, arch].filter(Boolean).join(", ");
  }

  // Home and End jump to the ends, arrows wrap; -1 means the key is not navigation
  function stepTarget(event, current, count) {
    if (event.key === "Home") return 0;
    if (event.key === "End") return count - 1;
    var step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    return step ? (current + step + count) % count : -1;
  }

  function dayKey(date) {
    return date.getFullYear() + "-" + date.getMonth() + "-" + date.getDate();
  }

  function dayLabel(date) {
    var today = new Date();
    var yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
    if (dayKey(date) === dayKey(today)) return "Today";
    if (dayKey(date) === dayKey(yesterday)) return "Yesterday";
    return date.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: date.getFullYear() === today.getFullYear() ? undefined : "numeric" });
  }

  // ---------- reusable controls ----------

  function keycaps(parts) {
    var wrap = h("span", { class: "keys" });
    parts.forEach(function (part) { wrap.appendChild(h("kbd", { class: "key", text: part })); });
    return wrap;
  }

  function segmented(opts) {
    var isTabs = opts.role === "tablist";
    var root = h("div", { class: "seg init", role: opts.role, "aria-label": opts.label });
    root.style.setProperty("--n", String(opts.items.length));
    root.appendChild(h("span", { class: "seg-thumb", "aria-hidden": "true" }));

    var buttons = opts.items.map(function (item, index) {
      var button = h("button", {
        class: "seg-item",
        type: "button",
        role: isTabs ? "tab" : "radio",
        id: item.id,
        "aria-controls": item.controls,
        text: item.label,
        onclick: function () { choose(index, false); }
      });
      root.appendChild(button);
      return button;
    });

    function currentIndex() {
      var value = opts.value();
      for (var i = 0; i < opts.items.length; i++) if (opts.items[i].value === value) return i;
      return 0;
    }

    function choose(index, focus) {
      if (focus) buttons[index].focus();
      if (opts.items[index].value !== opts.value()) opts.onChange(opts.items[index].value);
    }

    function sync() {
      var current = currentIndex();
      root.style.setProperty("--i", String(current));
      buttons.forEach(function (button, i) {
        button.setAttribute(isTabs ? "aria-selected" : "aria-checked", i === current ? "true" : "false");
        button.tabIndex = i === current ? 0 : -1;
        if (opts.disabled) button.disabled = opts.disabled();
      });
      root.classList.toggle("is-disabled", !!(opts.disabled && opts.disabled()));
    }

    root.addEventListener("keydown", function (event) {
      var next = stepTarget(event, currentIndex(), buttons.length);
      if (next === -1) return;
      event.preventDefault();
      choose(next, true);
    });

    sync();
    requestAnimationFrame(function () { root.classList.remove("init"); });
    return { el: root, sync: sync };
  }

  function toggle(opts) {
    var button = h("button", { class: "sw", type: "button", role: "switch", "aria-label": opts.label }, h("span", { class: "sw-thumb" }));
    button.addEventListener("click", function () {
      if (opts.disabled && opts.disabled()) return;
      opts.onChange(!opts.value());
    });
    function sync() {
      button.setAttribute("aria-checked", opts.value() ? "true" : "false");
      var off = !!(opts.disabled && opts.disabled());
      button.disabled = off;
    }
    sync();
    return { el: button, sync: sync };
  }

  function select(opts) {
    var node = h("select", { class: "select", "aria-label": opts.label });
    node.addEventListener("change", function () { opts.onChange(node.value); });
    function sync() {
      clear(node);
      var current = opts.value();
      var options = opts.options();
      var known = options.some(function (o) { return o.value === current; });
      if (!known) options = options.concat([{ value: current, label: current + " (not connected)" }]);
      options.forEach(function (o) {
        var option = h("option", { value: o.value, text: o.label });
        node.appendChild(option);
      });
      node.value = current;
    }
    sync();
    return { el: node, sync: sync };
  }

  // ---------- the window ----------

  function mountMain(root, tauri) {
    var invoke = tauri && tauri.core && tauri.core.invoke ? tauri.core.invoke : function () { return Promise.reject("The app is not connected."); };
    var listen = tauri && tauri.event && tauri.event.listen ? tauri.event.listen : null;

    var S = {
      loaded: false,
      demo: false,
      loadError: "",
      config: null,
      models: [],
      hardware: null,
      inputs: [],
      version: "",
      platform: "macos",
      display: { hold: "", toggle: "", edit: "" }, // the app's text for each shortcut
      displayFor: { hold: "", toggle: "", edit: "" }, // JSON of the combo each display describes
      installed: false,
      tab: "history",
      history: [],
      historyLoaded: false,
      historyStale: false,
      historyQuery: "", // the search the rows on screen answer, "" for the newest list
      historyError: "",
      historySeq: 0, // drops an older answer that arrives after a newer one
      search: "",
      notes: { supported: true, reason: null, active: null }, // from the app: can notes run here, and the one recording
      noteList: [],
      noteListLoaded: false,
      noteListStale: false,
      noteQuery: "",
      noteError: "",
      noteSeq: 0,
      noteSearch: "",
      noteFolder: "", // the folder chip chosen in the notes list; empty shows every note
      insights: null, // the get_insights view, or null before the first load
      insightsError: "",
      insightsSeq: 0, // drops an older answer that arrives after a newer one
      openNote: null, // the whole note shown in the Notes tab, or null for the list
      openStatus: "done", // recording, tidying or done
      progress: {},
      modelErrors: {},
      modelNotes: {}, // a stopped download: a neutral line, not an error
      stoppingDownload: false, // Cancel was pressed and the app has not confirmed yet
      stoppingSummary: false,
      summaryModels: [], // summary model fits from the app
      summaryDownloading: null,
      summarizing: null, // the note id being summarized
      summaryStep: null, // { done, total } for that note
      activeModel: null, // the model actually loaded, which config.model may not be
      downloading: null,
      loadingModel: "",
      autostartEnabled: null,
      accessibility: null, // macOS: whether the shortcut and paste have their rights; null elsewhere
      fnKeyConflict: null, // macOS with an Fn shortcut: whether the Fn (Globe) key switches keyboard language; null otherwise
      fnConflictHidden: false, // the Fn banner was put off with Later, for this session
      shortcutClashes: [], // [{ slot, with, fix }]: shortcuts the system also uses
      clashHidden: false, // the clash banner was put off with Later, for this session
      moving: false,
      capturingSlot: null, // "hold", "toggle", "edit" or null: one capture at a time
      hotkeyErrors: noHotkeyErrors(),
      installing: false,
      update: null, // { current, latest, available, notesUrl } from the app, or null
      hiddenUpdate: "", // the version whose banner was dismissed (Later) or just skipped
      offeredUpdate: "", // a version the app just offered on request, which beats an earlier Skip
      installingUpdate: false,
      updateError: "",
      checkingUpdates: false
    };
    var syncers = []; // settings controls, refreshed after every config change
    var OB = { on: false, step: 1, name: "", nameError: "", custom: false, rows: null, run: 0, dl: null, mic: { state: "idle", level: 0, error: "" }, access: "idle", login: null, speakers: null, screen: "idle", syncers: [], refs: {}, primary: null }; // setup state
    var sink = syncers; // where the control builders register their sync, so setup can build its own copies
    var progressRefs = {}; // model id -> { bar, text, track }
    var unlisten = [];
    var toastTimer = 0;
    var checkTimer = 0;
    var bannerKey = "";

    root.classList.add("mw");
    root.dataset.platform = "macos";

    var reduceQuery = window.matchMedia ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
    function applyReduce() {
      root.classList.toggle("reduce-motion", !!(reduceQuery && reduceQuery.matches) || root.dataset.forceReduce === "1");
    }
    applyReduce();
    if (reduceQuery && reduceQuery.addEventListener) reduceQuery.addEventListener("change", applyReduce);

    // ---------- skeleton ----------

    var panels = {};
    var tabs = segmented({
      role: "tablist",
      label: "Sections",
      items: TABS.map(function (t) { return { value: t.value, label: t.label, id: "tab-" + t.value, controls: "panel-" + t.value }; }),
      value: function () { return S.tab; },
      onChange: function (value) { showTab(value); }
    });

    tabs.el.classList.add("toolbar-seg");
    var toolbar = h("header", { class: "mw-toolbar" }, tabs.el);
    var scroller = h("main", { class: "mw-scroll" });
    TABS.forEach(function (t) {
      panels[t.value] = h("section", { class: "panel", id: "panel-" + t.value, role: "tabpanel", "aria-labelledby": "tab-" + t.value, hidden: t.value !== S.tab });
      scroller.appendChild(panels[t.value]);
    });
    var toastHost = h("div", { class: "toast-host", role: "status", "aria-live": "polite" });
    var announcer = h("div", { class: "sr-only", role: "status", "aria-live": "polite" });
    var dialog = h("dialog", { class: "dlg", "aria-labelledby": "dlg-title" });
    var banner = h("section", { class: "mw-banner", role: "region", "aria-label": "Software update", hidden: true });

    root.appendChild(toolbar); // first in the DOM so the tabs lead the Tab order, CSS keeps them on top
    root.appendChild(banner);
    root.appendChild(scroller);
    root.appendChild(toastHost);
    root.appendChild(announcer);
    root.appendChild(dialog);

    scroller.addEventListener("scroll", function () {
      toolbar.classList.toggle("scrolled", scroller.scrollTop > 2);
    });

    function showTab(name) {
      if (name === S.tab) return;
      if (name !== "settings") stopMoving();
      S.tab = name;
      TABS.forEach(function (t) { panels[t.value].hidden = t.value !== name; });
      tabs.sync();
      scroller.scrollTop = 0;
      if (name !== "history" && historyPick.on) historyPick.set(false);
      if (name !== "notes" && notesPick.on) notesPick.set(false);
      if (name === "notes" && S.noteListStale) loadNotes();
      if (name === "insights") loadInsights(); // every visit, so a new day or a missed event never shows old numbers
      if (name === "history" && S.historyStale) loadHistory();
    }

    // ---------- keyboard shortcuts ----------

    // Cmd on macOS, Ctrl on Windows: 1 to 5 pick a tab, F searches the history, W closes the window
    function onShortcut(event) {
      var mod = S.platform === "windows" ? event.ctrlKey : event.metaKey;
      if (!mod || event.altKey || event.shiftKey || S.capturingSlot || dialog.open) return;
      var tab = { "1": "history", "2": "notes", "3": "insights", "4": "model", "5": "settings" }[event.key];
      var win = tauri && tauri.window && tauri.window.getCurrentWindow ? tauri.window.getCurrentWindow() : null;
      if ((event.key === "w" || event.key === "W") && win) {
        event.preventDefault();
        stopMoving();
        win.close();
      } else if (OB.on) {
        return; // setup replaces the tabs
      } else if (tab) {
        event.preventDefault();
        showTab(tab);
      } else if (event.key === "f" || event.key === "F") {
        event.preventDefault();
        // searches the list in front: notes on the Notes tab, dictations everywhere else
        var box = S.tab === "notes" ? notesSearch.input : searchInput;
        if (S.tab === "notes" && S.openNote) showNotesList();
        else if (S.tab !== "notes") showTab("history");
        box.focus();
        box.select();
      }
    }

    function onHidden() {
      if (document.visibilityState === "hidden") stopMoving();
    }

    document.addEventListener("keydown", onShortcut);
    document.addEventListener("visibilitychange", onHidden);
    window.addEventListener("pagehide", stopMoving);

    // ---------- toast and screen reader status ----------

    function announce(message) {
      announcer.textContent = "";
      setTimeout(function () { announcer.textContent = message; }, 60);
    }

    function toast(message) {
      clearTimeout(toastTimer);
      clear(toastHost);
      var node = h("div", { class: "toast", text: message });
      toastHost.appendChild(node);
      void node.offsetWidth;
      node.classList.add("in");
      toastTimer = setTimeout(function () {
        node.classList.remove("in");
        setTimeout(function () { if (node.parentNode) node.parentNode.removeChild(node); }, 200);
      }, Math.min(9000, Math.max(4200, message.length * 55))); // install notes run long, give them reading time
    }

    // ---------- data ----------

    function applyState(state) {
      S.config = state.config;
      S.demo = state.demo === true;
      S.models = Array.isArray(state.models) ? state.models : [];
      S.hardware = state.hardware || null;
      S.inputs = Array.isArray(state.inputs) ? state.inputs : [];
      S.version = state.version || "";
      S.platform = state.platform === "windows" ? "windows" : "macos";
      S.display.hold = state.hotkeyDisplay || "";
      S.display.toggle = state.toggleDisplay || "";
      S.displayFor.hold = JSON.stringify(slotCombo("hold"));
      S.displayFor.toggle = JSON.stringify(slotCombo("toggle"));
      S.display.edit = state.editDisplay || "";
      S.displayFor.edit = JSON.stringify(slotCombo("edit"));
      S.installed = state.installed === true;
      S.activeModel = typeof state.activeModel === "string" ? state.activeModel : null;
      S.downloading = typeof state.downloading === "string" ? state.downloading : null;
      S.summaryModels = Array.isArray(state.summaryModels) ? state.summaryModels : [];
      S.summaryDownloading = typeof state.summaryDownloading === "string" ? state.summaryDownloading : null;
      S.summarizing = typeof state.summarizing === "string" ? state.summarizing : null;
      S.autostartEnabled = typeof state.autostartEnabled === "boolean" ? state.autostartEnabled : null;
      S.livePaused = state.livePaused === true;
      S.accessibility = typeof state.accessibility === "boolean" ? state.accessibility : null;
      S.fnKeyConflict = typeof state.fnKeyConflict === "boolean" ? state.fnKeyConflict : null;
      if (S.fnKeyConflict !== true) S.fnConflictHidden = false; // fixed, so a later relapse shows the banner again
      S.shortcutClashes = Array.isArray(state.shortcutClashes) ? state.shortcutClashes.filter(function (c) {
        return c && SLOTS[c.slot] && typeof c.with === "string" && typeof c.fix === "string";
      }) : [];
      if (!S.shortcutClashes.length) S.clashHidden = false;
      S.update = state.update && typeof state.update === "object" ? state.update : null;
      if (state.notes && typeof state.notes === "object") {
        S.notes = {
          supported: state.notes.supported !== false,
          reason: typeof state.notes.reason === "string" ? state.notes.reason : null,
          active: state.notes.active && typeof state.notes.active.id === "string" ? state.notes.active : null
        };
      }
      if (S.downloading && !S.progress[S.downloading]) S.progress[S.downloading] = { downloaded: null, total: null };
      if (S.summaryDownloading && !S.progress[S.summaryDownloading]) S.progress[S.summaryDownloading] = { downloaded: null, total: null };
      if (S.loadingModel && S.loadingModel === S.activeModel) S.loadingModel = "";
      S.loaded = true;
      S.loadError = "";
      root.dataset.platform = S.platform;
      applyAppearance();
      renderBanner();
    }

    function refreshState() {
      return Promise.resolve(invoke("get_state")).then(function (state) {
        applyState(state);
        renderAll();
        obSync();
      }).catch(function (err) {
        if (!S.loaded) {
          S.loadError = errText(err);
          renderAll();
        } else {
          toast(errText(err));
        }
      });
    }

    // the app does the searching, over every saved dictation; a blank search is the newest list
    function loadHistory() {
      S.historyStale = false;
      var query = S.search.trim();
      var seq = ++S.historySeq;
      return Promise.resolve(invoke("get_history", { query: query === "" ? null : query })).then(function (entries) {
        if (seq !== S.historySeq) return;
        S.history = Array.isArray(entries) ? entries : [];
        S.historyQuery = query;
        S.historyError = "";
        S.historyLoaded = true;
        renderHistoryList();
        if (query !== "") announce(resultsText(S.history.length));
      }).catch(function (err) {
        if (seq !== S.historySeq) return;
        S.historyError = errText(err);
        S.historyLoaded = true;
        renderHistoryList();
      });
    }

    // re-read the app's state and repaint in place, so a focused control keeps focus
    function reloadState() {
      return Promise.resolve(invoke("get_state")).then(function (state) {
        applyState(state);
        syncSettings();
        renderHistoryEmptyHint();
        obSync();
      }).catch(function () {});
    }

    function displaysStale() {
      return Object.keys(SLOTS).some(function (slot) {
        return S.displayFor[slot] !== JSON.stringify(slotCombo(slot));
      });
    }

    function patchConfig(change) {
      var before = S.config;
      S.config = Object.assign({}, S.config, change);
      syncSettings();
      renderHistoryEmptyHint();
      // the Not for translation tag follows Output language
      if (change.translate !== undefined) renderModels();
      return Promise.resolve(invoke("set_config", { patch: change })).then(function (saved) {
        if (saved && typeof saved === "object") S.config = saved;
        if (change.autostart !== undefined) S.autostartEnabled = !!S.config.autostart;
        syncSettings();
        renderHistoryEmptyHint();
        // turning Start at login on installs the app first, and a new shortcut needs the app's own text
        if (change.autostart !== undefined || displaysStale()) return reloadState();
      }).catch(function (err) {
        S.config = before;
        syncSettings();
        renderHistoryEmptyHint();
        if (change.translate !== undefined) renderModels();
        toast("Couldn't save: " + errText(err));
      });
    }

    function slotCombo(slot) {
      return S.config ? S.config[SLOTS[slot].field] || null : null;
    }

    // keycap names for a slot: the app's own text while it matches the config, else built locally
    function slotParts(slot) {
      var combo = slotCombo(slot);
      var fresh = S.display[slot] && S.displayFor[slot] === JSON.stringify(combo);
      return fresh ? displayParts(S.display[slot], S.platform) : comboParts(combo, S.platform);
    }

    // ---------- Update banner ----------

    function updateVisible() {
      var u = S.update;
      if (!(u && u.available === true && typeof u.latest === "string" && u.latest !== "" && u.latest !== S.hiddenUpdate)) return false;
      return S.offeredUpdate === u.latest || !(S.config && S.config.skip_update === u.latest);
    }

    function renderUpdatedNotice() {
      if (bannerKey === "updated") return;
      bannerKey = "updated";
      var whatsNew = h("button", { class: "btn btn-quiet", type: "button", text: "What's New", onclick: openReleaseNotes });
      var close = h("button", { class: "btn btn-quiet", type: "button", text: "Close", onclick: function () {
        S.updatedNotice = false;
        renderBanner();
      } });
      clear(banner);
      banner.appendChild(h("div", { class: "banner-main banner-done" },
        icon("check"),
        h("div", { class: "banner-text", text: "Updated to local-stt " + dash(S.version) + "." })
      ));
      banner.appendChild(h("div", { class: "banner-actions" }, whatsNew, close));
    }

    // a short burst over the window on the first start of a new version; none when motion is reduced
    function confetti() {
      if (root.classList.contains("reduce-motion")) return;
      var colors = ["var(--accent)", "var(--green)", "var(--orange)", "var(--red)"];
      var layer = h("div", { class: "confetti", "aria-hidden": "true" });
      for (var i = 0; i < 60; i++) {
        var piece = h("i");
        piece.style.left = (Math.random() * 100).toFixed(1) + "%";
        piece.style.background = colors[i % colors.length];
        piece.style.animationDelay = (Math.random() * 0.4).toFixed(2) + "s";
        piece.style.animationDuration = (1.6 + Math.random() * 1.2).toFixed(2) + "s";
        piece.style.setProperty("--drift", Math.round((Math.random() - 0.5) * 160) + "px");
        piece.style.setProperty("--spin", Math.round(360 + Math.random() * 720) + "deg");
        layer.appendChild(piece);
      }
      document.body.appendChild(layer);
      setTimeout(function () { layer.remove(); }, 3600);
    }

    function celebrateUpdate() {
      S.updatedNotice = true;
      renderBanner();
      announce("Updated to local-stt " + dash(S.version) + ".");
      confetti();
    }

    function installButton() {
      return banner.querySelector(".btn-install");
    }

    function fnConflictVisible() {
      return S.fnKeyConflict === true && !S.fnConflictHidden;
    }

    function openKeyboardSettings() {
      Promise.resolve(invoke("open_keyboard_settings")).catch(function (err) { toast(errText(err)); });
    }

    // a shortcut that cannot work outranks any update news
    function renderFnConflict() {
      banner.hidden = false;
      root.classList.add("has-banner");
      if (bannerKey === "fn") return;
      bannerKey = "fn";
      banner.setAttribute("aria-label", "Shortcut problem");
      var open = h("button", { class: "btn btn-action", type: "button", text: "Open Keyboard Settings", onclick: openKeyboardSettings });
      var later = h("button", { class: "btn btn-quiet", type: "button", text: "Later", onclick: function () {
        S.fnConflictHidden = true;
        renderBanner();
      } });
      clear(banner);
      banner.appendChild(h("div", { class: "banner-main banner-warn" },
        icon("info"),
        h("div", { class: "banner-text" },
          h("div", { text: "Your Fn shortcut may not work: pressing Fn switches your keyboard language." }),
          h("div", { class: "banner-sub", text: "In Keyboard settings, set “Press 🌐 key to” to Do Nothing." })
        )
      ));
      banner.appendChild(h("div", { class: "banner-actions" }, open, later));
    }

    function osName() {
      return S.platform === "windows" ? "Windows" : "macOS";
    }

    function clashFor(slot) {
      return S.shortcutClashes.filter(function (c) { return c.slot === slot; })[0] || null;
    }

    // a shortcut the system also uses: say what for and take the user to the field
    function renderClash() {
      var c = S.shortcutClashes[0];
      banner.hidden = false;
      root.classList.add("has-banner");
      var key = "clash|" + c.slot + "|" + c.with;
      if (bannerKey === key) return;
      bannerKey = key;
      banner.setAttribute("aria-label", "Shortcut problem");
      var change = h("button", { class: "btn btn-action", type: "button", text: "Change Shortcut", onclick: function () {
        showTab("settings");
        var field = document.querySelector('.hk[data-slot="' + c.slot + '"]');
        if (field) {
          field.scrollIntoView({ block: "center" });
          field.focus();
        }
      } });
      var later = h("button", { class: "btn btn-quiet", type: "button", text: "Later", onclick: function () {
        S.clashHidden = true;
        renderBanner();
      } });
      clear(banner);
      banner.appendChild(h("div", { class: "banner-main banner-warn" },
        icon("info"),
        h("div", { class: "banner-text" },
          h("div", { text: "Your " + SLOTS[c.slot].name.toLowerCase() + " shortcut is also " + osName() + "’s for " + c.with + ", so it may not reach local-stt." }),
          h("div", { class: "banner-sub", text: c.fix })
        )
      ));
      banner.appendChild(h("div", { class: "banner-actions" }, change, later));
    }

    function renderBanner() {
      if (fnConflictVisible()) {
        renderFnConflict();
        return;
      }
      if (S.shortcutClashes.length && !S.clashHidden) {
        renderClash();
        return;
      }
      banner.setAttribute("aria-label", "Software update");
      if (bannerKey === "fn" || bannerKey.indexOf("clash|") === 0) bannerKey = "";
      var show = updateVisible();
      // a newer version on offer outranks the note that the last update finished
      var notice = !show && S.updatedNotice === true;
      banner.hidden = !(show || notice);
      root.classList.toggle("has-banner", show || notice);
      if (notice) {
        renderUpdatedNotice();
        return;
      }
      if (!show) {
        var lostFocus = banner.contains(document.activeElement);
        bannerKey = "";
        clear(banner);
        if (lostFocus) document.getElementById("tab-" + S.tab).focus(); // a button that vanished must not drop focus to the page
        return;
      }
      var u = S.update;
      var key = [u.latest, u.current, S.installingUpdate, S.updateError].join("|");
      if (key === bannerKey) return; // an unchanged banner keeps its focus
      bannerKey = key;
      var hadFocus = banner.contains(document.activeElement);
      var busy = S.installingUpdate;
      var install = h("button", { class: "btn btn-action btn-install" + (busy ? " btn-busy" : ""), type: "button", disabled: busy, onclick: installUpdate },
        busy ? [h("i", { class: "spin", "aria-hidden": "true" }), "Installing..."] : S.updateError ? "Try Again" : "Install and Restart");
      var notes = h("button", { class: "btn btn-quiet", type: "button", text: "Release Notes", disabled: busy, onclick: openReleaseNotes });
      var later = h("button", { class: "btn btn-quiet", type: "button", text: "Later", disabled: busy, onclick: dismissUpdate });
      var skip = h("button", { class: "btn btn-quiet", type: "button", text: "Skip This Version", disabled: busy, onclick: skipUpdate });
      clear(banner);
      banner.appendChild(h("div", { class: "banner-main" },
        icon("up"),
        h("div", { class: "banner-text", text: "local-stt " + u.latest + " is available. You have " + dash(u.current) + "." })
      ));
      banner.appendChild(h("div", { class: "banner-actions" }, install, notes, later, skip));
      if (S.updateError) banner.appendChild(h("div", { class: "banner-error", role: "alert", text: S.updateError }));
      if (hadFocus && !busy) install.focus();
    }

    function installUpdate() {
      if (S.installingUpdate || !updateVisible()) return;
      var latest = S.update.latest;
      S.installingUpdate = true;
      S.updateError = "";
      renderBanner();
      Promise.resolve(invoke("install_update")).then(function (sentence) {
        S.installingUpdate = false;
        S.hiddenUpdate = latest; // the app restarts itself, so the banner steps aside
        renderBanner();
        toast(typeof sentence === "string" && sentence ? sentence : "Update installed. local-stt will restart.");
      }).catch(function (err) {
        S.installingUpdate = false;
        S.updateError = errText(err);
        renderBanner();
        if (installButton()) installButton().focus();
      });
    }

    function openReleaseNotes() {
      Promise.resolve(invoke("open_release_notes")).catch(function (err) { toast(errText(err)); });
    }

    // Later hides this version for the session only; the app offers it again next launch
    function dismissUpdate() {
      if (S.update) S.hiddenUpdate = S.update.latest;
      renderBanner();
    }

    function skipUpdate() {
      if (!S.update) return;
      S.hiddenUpdate = S.update.latest;
      S.offeredUpdate = "";
      renderBanner();
      Promise.resolve(invoke("skip_update")).then(reloadState).catch(function (err) {
        S.hiddenUpdate = "";
        renderBanner();
        toast("Couldn't skip: " + errText(err));
      });
    }

    // the tray's Update item: bring the banner back even after Later, and put focus on Install
    function showUpdate() {
      S.hiddenUpdate = "";
      renderBanner();
      function focusInstall() {
        banner.scrollIntoView({ block: "nearest" });
        if (installButton() && !installButton().disabled) installButton().focus();
      }
      if (updateVisible()) focusInstall();
      else reloadState().then(function () { if (updateVisible()) focusInstall(); });
    }

    function finishCheck() {
      clearTimeout(checkTimer);
      if (!S.checkingUpdates) return;
      S.checkingUpdates = false;
      syncSettings();
    }

    // ---------- select mode, shared by History and Notes ----------

    // Select mode for one list: a sticky bar with Select All, a count and Delete, and a checkbox per row and per day.
    function picker(cfg) {
      var p = { on: false, chosen: new Set(), anchor: null, shown: [] };
      var allBox = h("input", { type: "checkbox", class: "check", id: cfg.allId });
      var count = h("span", { class: "select-count", "aria-live": "polite" });
      var del = h("button", { class: "btn btn-danger btn-icon", type: "button", onclick: askDelete }, icon("trash"), h("span", { text: "Delete" }));
      p.bar = h("div", { class: "select-bar", role: "toolbar", "aria-label": "Selected " + cfg.many, hidden: true },
        h("label", { class: "select-all", for: cfg.allId }, allBox, h("span", { text: "Select All" })),
        count,
        del
      );
      allBox.addEventListener("change", function () {
        var all = allShown();
        p.shown.forEach(function (id) {
          if (all) p.chosen.delete(id);
          else p.chosen.add(id);
        });
        p.anchor = null;
        sync();
      });

      function allShown() {
        return p.shown.length > 0 && p.shown.every(function (id) { return p.chosen.has(id); });
      }

      // a tri-state box: checked when all of ids are chosen, mixed when some are
      function syncBox(box, ids) {
        var n = ids.filter(function (id) { return p.chosen.has(id); }).length;
        box.checked = n > 0 && n === ids.length;
        box.indeterminate = n > 0 && n < ids.length;
      }

      // repaint the checks in place, so the focused checkbox keeps focus
      function sync() {
        cfg.list.querySelectorAll(".pickable").forEach(function (row) {
          var on = p.chosen.has(row._id);
          row.classList.toggle("is-selected", on);
          if (row._box) row._box.checked = on;
        });
        cfg.list.querySelectorAll(".group-check").forEach(function (box) { syncBox(box, box._ids); });
        syncBox(allBox, p.shown);
        count.textContent = p.chosen.size === 0 ? "None selected" : p.chosen.size + " selected";
        del.disabled = p.chosen.size === 0;
      }

      // click picks one; Shift-click picks the run from the last one, like Finder
      function toggle(id, shift) {
        var to = !p.chosen.has(id);
        var from = p.anchor === null ? -1 : p.shown.indexOf(p.anchor);
        var at = p.shown.indexOf(id);
        if (shift && from !== -1 && at !== -1) {
          p.shown.slice(Math.min(from, at), Math.max(from, at) + 1).forEach(function (other) {
            if (to) p.chosen.add(other);
            else p.chosen.delete(other);
          });
        } else if (to) {
          p.chosen.add(id);
        } else {
          p.chosen.delete(id);
        }
        p.anchor = id;
        sync();
      }

      function askDelete() {
        var ids = Array.from(p.chosen);
        if (ids.length === 0) return;
        askConfirm({
          title: ids.length === 1 ? "Delete this " + cfg.one + "?" : "Delete " + ids.length + " " + cfg.many + "?",
          body: (ids.length === 1 ? "It" : "They") + " will be removed from " + thisDevice() + ". This can't be undone.",
          confirm: "Delete",
          danger: true,
          onConfirm: function () {
            Promise.resolve(cfg.remove(ids)).then(function () {
              p.set(false);
              announce("Deleted " + (ids.length === 1 ? "1 " + cfg.one : ids.length + " " + cfg.many) + ".");
            }).catch(function (err) { toast("Couldn't delete: " + errText(err)); });
          }
        });
      }

      p.set = function (on) {
        p.on = on;
        p.chosen.clear();
        p.anchor = null;
        cfg.button.textContent = on ? "Done" : "Select";
        cfg.button.classList.toggle("btn-action", on);
        cfg.hideWhenOn.forEach(function (el) { el.hidden = on; });
        p.bar.hidden = !on;
        cfg.render();
        if (on) allBox.focus();
        else cfg.button.focus();
      };

      // what the list shows now; picks the search hides are dropped, so Delete never removes unseen rows
      p.show = function (ids) {
        p.shown = ids;
        var shown = new Set(ids);
        p.chosen.forEach(function (id) { if (!shown.has(id)) p.chosen.delete(id); });
        if (p.on) sync();
      };

      p.rowBox = function (id, label) {
        if (!p.on) return null;
        var box = h("input", { type: "checkbox", class: "check " + cfg.rowClass, "aria-label": label });
        box.addEventListener("click", function (event) { toggle(id, event.shiftKey); });
        return box;
      };

      p.attach = function (row, id, box) {
        row._id = id;
        row._box = box;
        row.classList.add("pickable");
        if (!p.on) return;
        row.classList.add("selecting");
        row.addEventListener("click", function (event) {
          if (event.target === box || event.target.closest("button, input, a")) return;
          if (window.getSelection && String(window.getSelection()).length > 0) return; // a text drag is not a pick
          toggle(id, event.shiftKey);
        });
      };

      // a day heading, with a box that picks the whole day while selecting
      p.dayTitle = function (label, ids) {
        var title = h("h3", { class: "group-title" });
        if (!p.on) {
          title.textContent = label;
          return title;
        }
        var box = h("input", { type: "checkbox", class: "check group-check", "aria-label": "Select all from " + label });
        box._ids = ids;
        box.addEventListener("change", function () {
          var all = ids.every(function (id) { return p.chosen.has(id); });
          ids.forEach(function (id) {
            if (all) p.chosen.delete(id);
            else p.chosen.add(id);
          });
          sync();
        });
        title.appendChild(h("label", { class: "group-pick" }, box, h("span", { text: label })));
        return title;
      };

      p.sync = sync;

      // Esc leaves select mode, Delete asks to delete, Cmd/Ctrl+A picks everything shown
      cfg.panel.addEventListener("keydown", function (event) {
        if (!p.on || dialog.open) return;
        var typing = event.target.tagName === "INPUT" && event.target.type === "text";
        var mod = S.platform === "windows" ? event.ctrlKey : event.metaKey;
        if (event.key === "Escape") {
          event.preventDefault();
          p.set(false);
        } else if ((event.key === "Delete" || event.key === "Backspace") && !typing) {
          event.preventDefault();
          askDelete();
        } else if (mod && (event.key === "a" || event.key === "A") && !typing) {
          event.preventDefault();
          p.shown.forEach(function (id) { p.chosen.add(id); });
          sync();
        }
      });
      return p;
    }

    // rows grouped under day headings, so History and Notes read the same way
    function dayGroups(list, items, timeOf, idOf, pick, rowOf) {
      var rows = [];
      var group = null;
      var card = null;
      items.forEach(function (item) {
        var ms = timeOf(item);
        var date = typeof ms === "number" ? new Date(ms) : null;
        var key = date ? dayKey(date) : "unknown";
        if (key !== group) {
          group = key;
          var ids = items.filter(function (other) {
            var t = timeOf(other);
            return (typeof t === "number" ? dayKey(new Date(t)) : "unknown") === key;
          }).map(idOf);
          list.appendChild(pick.dayTitle(date ? dayLabel(date) : "-", ids));
          card = h("div", { class: "card" });
          list.appendChild(card);
        }
        var row = rowOf(item);
        rows.push(row);
        card.appendChild(row);
      });
      if (pick.on) pick.sync();
      return rows;
    }

    function searchBox(placeholder, onChange) {
      var input = h("input", { class: "search-input", type: "text", placeholder: placeholder, "aria-label": placeholder, maxlength: "200", autocomplete: "off", spellcheck: "false" });
      var clearIt = h("button", { class: "icon-btn search-clear", type: "button", "aria-label": "Clear search", hidden: true, onclick: function () {
        input.value = "";
        changed();
        input.focus();
      } }, icon("close"));
      function changed() {
        clearIt.hidden = input.value === "";
        onChange(input.value);
      }
      input.addEventListener("input", changed);
      return { input: input, el: h("div", { class: "search" }, icon("search"), input, clearIt) };
    }

    // ---------- History ----------

    var historyPanel = panels.history;
    var searchHistoryLater = debounce(function () { loadHistory(); }, 200);
    var historySearch = searchBox("Search dictations", function (value) {
      S.search = value;
      if (value.trim() === "") {
        searchHistoryLater.cancel();
        loadHistory();
      } else {
        searchHistoryLater();
      }
    });
    var searchInput = historySearch.input;
    var selectButton = h("button", { class: "btn", type: "button", text: "Select", onclick: function () { historyPick.set(!historyPick.on); } });
    var clearButton = h("button", { class: "btn btn-danger", type: "button", text: "Clear History", onclick: askClearHistory });
    var historyList = h("div", { class: "history-list" });
    var historyBar = h("div", { class: "history-bar" }, historySearch.el, selectButton, clearButton);
    var historyPick = picker({
      allId: "select-all",
      one: "dictation",
      many: "dictations",
      rowClass: "hrow-check",
      list: historyList,
      panel: historyPanel,
      button: selectButton,
      hideWhenOn: [clearButton],
      render: function () { renderHistoryList(); },
      remove: function (ids) {
        return Promise.resolve(invoke("delete_history", { ids: ids })).then(function () {
          var gone = new Set(ids);
          S.history = S.history.filter(function (e) { return !gone.has(entryId(e)); });
        });
      }
    });
    historyPanel.appendChild(historyBar);
    historyPanel.appendChild(historyPick.bar);
    historyPanel.appendChild(historyList);

    // the app's id; entries saved before ids existed go by their time, as the app does
    function entryId(e) {
      return typeof e.id === "number" && e.id > 0 ? e.id : e.ts_ms;
    }

    function renderHistoryEmptyHint() {
      if (S.historyLoaded && S.history.length === 0) renderHistoryList();
    }

    function emptyState(title, body, extra) {
      return h("div", { class: "empty" }, h("div", { class: "empty-title", text: title }), h("div", { class: "empty-body" }, body), extra);
    }

    // a copy button that shows Copied for a second
    function copyButton(label, textOf) {
      var copy = h("button", { class: "icon-btn copy", type: "button", "aria-label": label }, icon("copy"));
      var timer = 0;
      copy.addEventListener("click", function () {
        Promise.resolve(invoke("copy_text", { text: textOf() })).then(function () {
          clearTimeout(timer);
          clear(copy);
          copy.appendChild(icon("check"));
          copy.classList.add("done");
          copy.setAttribute("aria-label", "Copied");
          announce("Copied to the clipboard.");
          timer = setTimeout(function () {
            clear(copy);
            copy.appendChild(icon("copy"));
            copy.classList.remove("done");
            copy.setAttribute("aria-label", label);
          }, 1000);
        }).catch(function (err) { toast("Couldn't copy: " + errText(err)); });
      });
      return copy;
    }

    function historyRow(entry) {
      var text = typeof entry.text === "string" ? entry.text : "";
      var date = typeof entry.ts_ms === "number" ? new Date(entry.ts_ms) : null;
      var time = date ? date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }) : "-";
      var seconds = typeof entry.duration_ms === "number" ? (entry.duration_ms / 1000).toFixed(1) + " s" : "-";
      var failed = entry.ok === false;

      var body = h("div", { class: "hrow-text" + (text ? "" : " is-empty"), text: text || "Nothing was transcribed." });
      var moreDot = h("span", { class: "dot-sep", "aria-hidden": "true", hidden: true });
      var more = h("button", { class: "linklike", type: "button", text: "Show More", hidden: true, onclick: function () {
        var open = body.classList.toggle("open");
        more.textContent = open ? "Show Less" : "Show More";
      } });
      var snippet = text.length > 40 ? text.slice(0, 40).trim() + "..." : text;
      var copy = copyButton(text === "" ? "Copy dictation (empty)" : "Copy dictation: " + snippet, function () { return text; });
      copy.disabled = text === "";

      var id = entryId(entry);
      var box = historyPick.rowBox(id, "Select dictation: " + (snippet || "empty"));
      var row = h("div", { class: "hrow" + (failed ? " failed" : "") },
        box,
        h("div", { class: "hrow-main" },
          body,
          h("div", { class: "hrow-meta" },
            h("span", { text: time }),
            h("span", { class: "dot-sep", "aria-hidden": "true" }),
            h("span", { text: seconds }),
            h("span", { class: "dot-sep", "aria-hidden": "true" }),
            h("span", { text: dash(entry.model) }),
            failed ? h("span", { class: "tag tag-red", text: "Failed" }) : null,
            moreDot,
            more
          )
        ),
        historyPick.on ? null : h("div", { class: "hrow-actions" }, copy)
      );
      historyPick.attach(row, id, box);
      row._body = body;
      row._more = more;
      row._moreDot = moreDot;
      return row;
    }

    function renderHistoryList() {
      keepFocus(historyList, paintHistoryList);
    }

    function paintHistoryList() {
      clear(historyList);
      var searching = S.historyQuery !== "";
      var entries = S.historyError ? [] : S.history;
      clearButton.disabled = entries.length === 0 && !searching;
      selectButton.disabled = entries.length === 0 && !historyPick.on;
      historyPick.show(entries.map(entryId));

      if (!S.historyLoaded) return;

      if (S.historyError) {
        historyList.appendChild(emptyState("Couldn't load", S.historyError,
          h("button", { class: "btn", type: "button", text: "Try Again", "data-focus": "retry-history", onclick: function () {
            loadHistory().then(function () { if (!S.historyError) searchInput.focus(); });
          } })));
        return;
      }

      if (entries.length === 0 && !searching) {
        if (S.config && S.config.save_history === false) {
          historyList.appendChild(emptyState("History is off", "Turn on Save history in Settings to keep your dictations here.",
            h("button", { class: "btn", type: "button", text: "Open Settings", onclick: function () { showTab("settings"); } })));
        } else {
          var pushKeys = slotParts("hold");
          var freeKeys = slotParts("toggle");
          historyList.appendChild(emptyState("No dictations yet", [
            "Hold ", pushKeys.length ? keycaps(pushKeys) : "your shortcut", " and speak",
            freeKeys.length ? [", or press ", keycaps(freeKeys), " for hands-free"] : null, // hands-free can be off
            ". Your text appears here."
          ]));
        }
        return;
      }

      if (entries.length === 0) {
        historyList.appendChild(emptyState("No results", "Nothing matches your search."));
        return;
      }

      var rows = dayGroups(historyList, entries, function (e) { return e.ts_ms; }, entryId, historyPick, historyRow);
      if (!searching && entries.length >= HISTORY_SHOWN) {
        historyList.appendChild(h("p", { class: "footnote history-cap", text: "Showing the newest " + HISTORY_SHOWN + ". Search finds older ones." }));
      }

      // reveal "Show More" only where the clamp actually hides text
      requestAnimationFrame(function () {
        rows.forEach(function (row) {
          if (row._body.scrollHeight > row._body.clientHeight + 1) {
            row._more.hidden = false;
            row._moreDot.hidden = false;
          }
        });
      });
    }

    // ---------- Notes ----------

    var CONSENT_LINE = "Heads up: I'm taking notes of this call with a transcription app that runs only on my computer. Tell me if you'd rather I didn't.";
    var notesPanel = panels.notes;
    var searchNotesLater = debounce(function () { loadNotes(); }, 200);
    var notesSearch = searchBox("Search notes", function (value) {
      S.noteSearch = value;
      if (value.trim() === "") {
        searchNotesLater.cancel();
        loadNotes();
      } else {
        searchNotesLater();
      }
    });
    var newNoteButton = h("button", { class: "btn btn-action", type: "button", text: "New Note", onclick: function () { newNote(); } });
    var notesSelectButton = h("button", { class: "btn", type: "button", text: "Select", onclick: function () { notesPick.set(!notesPick.on); } });
    var notesList = h("div", { class: "history-list notes-list" });
    var notesGate = h("p", { class: "footnote notes-gate", hidden: true });
    var notesBar = h("div", { class: "history-bar" }, notesSearch.el, notesSelectButton, newNoteButton);
    var notesPick = picker({
      allId: "select-all-notes",
      one: "note",
      many: "notes",
      rowClass: "nrow-check",
      list: notesList,
      panel: notesPanel,
      button: notesSelectButton,
      hideWhenOn: [newNoteButton],
      render: function () { renderNotesList(); },
      remove: function (ids) {
        return Promise.resolve(invoke("delete_notes", { ids: ids })).then(function () {
          var gone = new Set(ids);
          S.noteList = S.noteList.filter(function (n) { return !gone.has(n.id); });
        });
      }
    });
    var notesFolders = h("div", { class: "note-folders", role: "group", "aria-label": "Folders", hidden: true });
    var notesListView = h("div", { class: "notes-list-view" }, notesBar, notesGate, notesFolders, notesPick.bar, notesList);
    var noteView = h("div", { class: "note-view", hidden: true });
    notesPanel.appendChild(notesListView);
    notesPanel.appendChild(noteView);
    var noteTimer = 0;

    function noteTime(ms) {
      return typeof ms === "number" ? new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }) : "-";
    }

    // an untitled note reads "Zoom call, 10:30" when the app is known, else "Note, 10:30"
    function noteTitle(n) {
      if (n.title) return n.title;
      return (n.source ? n.source + " call" : "Note") + ", " + noteTime(n.started_ms !== undefined ? n.started_ms : n.startedMs);
    }

    function clock(ms) {
      var s = Math.max(0, Math.floor(ms / 1000));
      var hh = Math.floor(s / 3600);
      var mm = Math.floor((s % 3600) / 60);
      var ss = s % 60;
      var two = function (n) { return (n < 10 ? "0" : "") + n; };
      return (hh > 0 ? hh + ":" + two(mm) : mm) + ":" + two(ss);
    }

    function noteLength(start, end) {
      if (typeof start !== "number" || typeof end !== "number") return "-";
      var min = Math.round((end - start) / 60000);
      if (min < 1) return "Under a minute";
      if (min < 60) return min + " min";
      return Math.floor(min / 60) + " h " + (min % 60) + " min";
    }

    function isRecording(id) {
      return !!(S.notes.active && S.notes.active.id === id);
    }

    // a search matches titles and the whole transcript, and a row may carry a snippet of the match
    function loadNotes() {
      S.noteListStale = false;
      var query = S.noteSearch.trim();
      var seq = ++S.noteSeq;
      return Promise.resolve(invoke("list_notes", { query: query === "" ? null : query })).then(function (rows) {
        if (seq !== S.noteSeq) return;
        S.noteList = Array.isArray(rows) ? rows : [];
        S.noteQuery = query;
        S.noteError = "";
        S.noteListLoaded = true;
        renderNotesList();
        if (query !== "") announce(resultsText(S.noteList.length));
      }).catch(function (err) {
        if (seq !== S.noteSeq) return;
        S.noteError = errText(err);
        S.noteListLoaded = true;
        renderNotesList();
      });
    }

    function noteRow(n) {
      var recording = isRecording(n.id) || n.status === "recording";
      var title = noteTitle(n);
      var box = notesPick.rowBox(n.id, "Select note: " + title);
      var snippet = typeof n.snippet === "string" && n.snippet !== "" ? n.snippet : "";
      var open = h("button", { class: "nrow-open", type: "button", "data-focus": "note-" + n.id, "aria-label": "Open " + title, onclick: function () { openNote(n.id); } },
        h("div", { class: "nrow-title", text: title }),
        snippet ? h("div", { class: "nrow-snippet", text: snippet }) : null,
        h("div", { class: "hrow-meta" },
          n.title ? h("span", { text: noteTime(n.startedMs) }) : null, // an untitled note already has the time in its title
          n.title ? h("span", { class: "dot-sep", "aria-hidden": "true" }) : null,
          recording ? h("span", { class: "tag tag-red", text: "Recording" }) : h("span", { text: noteLength(n.startedMs, n.endedMs) }),
          n.folder && S.noteFolder === "" ? h("span", { class: "tag", text: n.folder }) : null
        ),
        n.firstLine && !snippet ? h("div", { class: "nrow-first", text: n.firstLine }) : null
      );
      var row = h("div", { class: "nrow" }, box, open, notesPick.on ? null : h("span", { class: "nrow-chevron", "aria-hidden": "true" }, icon("chevron")));
      notesPick.attach(row, n.id, box);
      if (notesPick.on) open.disabled = true;
      return row;
    }

    // every folder name in use, sorted, for the chips and the folder box suggestions
    function noteFolders() {
      var seen = [];
      S.noteList.forEach(function (n) { if (typeof n.folder === "string" && n.folder !== "" && seen.indexOf(n.folder) === -1) seen.push(n.folder); });
      return seen.sort(function (a, b) { return a.localeCompare(b); });
    }

    function paintFolderChips(folders) {
      clear(notesFolders);
      notesFolders.hidden = folders.length === 0;
      [""].concat(folders).forEach(function (name) {
        notesFolders.appendChild(h("button", { class: "chip", type: "button", "aria-pressed": String(S.noteFolder === name), "data-focus": "folder-" + name, text: name === "" ? "All" : name, onclick: function () {
          S.noteFolder = name;
          renderNotesList();
        } }));
      });
    }

    function saveFolder(id, folder) {
      Promise.resolve(invoke("set_note_folder", { id: id, folder: folder })).then(function (saved) {
        var next = saved && typeof saved.folder === "string" ? saved.folder : folder;
        if (S.openNote && S.openNote.id === id) S.openNote.folder = next;
        S.noteList.forEach(function (n) { if (n.id === id) n.folder = next; });
        announce(next ? "Moved to " + next + "." : "Removed from its folder.");
      }).catch(function (err) { toast("Couldn't move the note: " + errText(err)); });
    }

    // a folder box with the folders already in use as suggestions; empty takes the note out
    function folderField(note) {
      var listId = "note-folders-" + note.id;
      var input = h("input", { class: "speaker-input", type: "text", maxlength: "60", placeholder: "No folder", "aria-label": "Folder", list: listId, value: note.folder || "" });
      input.addEventListener("change", function () { saveFolder(note.id, input.value.trim()); });
      input.addEventListener("keydown", function (event) { if (event.key === "Enter") input.blur(); });
      return h("label", { class: "speaker-field note-folder" },
        h("span", { class: "folder-key", text: "Folder" }),
        input,
        h("datalist", { id: listId }, noteFolders().map(function (f) { return h("option", { value: f }); })));
    }

    function renderNotesList() {
      keepFocus(notesList, paintNotesList);
    }

    function paintNotesList() {
      clear(notesList);
      var gate = S.notes.supported === false ? (S.notes.reason || "Notes are not available on this computer.") : "";
      notesGate.textContent = gate;
      notesGate.hidden = gate === "";
      newNoteButton.disabled = gate !== "";
      newNoteButton.textContent = S.notes.active ? "Open Recording" : "New Note";
      var searching = S.noteQuery !== "";
      var folders = S.noteError ? [] : noteFolders();
      if (folders.indexOf(S.noteFolder) === -1) S.noteFolder = "";
      paintFolderChips(folders);
      var rows = S.noteError ? [] : S.noteList.filter(function (n) { return S.noteFolder === "" || n.folder === S.noteFolder; });
      notesSelectButton.disabled = rows.length === 0 && !notesPick.on;
      notesPick.show(rows.map(function (n) { return n.id; }));
      if (!S.noteListLoaded) return;
      if (S.noteError) {
        notesList.appendChild(emptyState("Couldn't load", S.noteError,
          h("button", { class: "btn", type: "button", text: "Try Again", "data-focus": "retry-notes", onclick: function () {
            loadNotes().then(function () { if (!S.noteError) notesSearch.input.focus(); });
          } })));
        return;
      }
      if (rows.length === 0 && !searching) {
        notesList.appendChild(emptyState("No notes yet", "Click New Note when a call starts. local-stt records your microphone as Me and the call as Others, and writes it all down on this computer."));
        return;
      }
      if (rows.length === 0) {
        notesList.appendChild(emptyState("No results", "Nothing matches your search."));
        return;
      }
      dayGroups(notesList, rows, function (n) { return n.startedMs; }, function (n) { return n.id; }, notesPick, noteRow);
    }

    // Back or a delete lands on the note's row when it is still listed, else on the search box
    function showNotesList() {
      var id = S.openNote ? S.openNote.id : "";
      S.openNote = null;
      clearInterval(noteTimer);
      noteView.hidden = true;
      notesListView.hidden = false;
      renderNotesList();
      var row = id ? findFocus(notesList, "note-" + id) : null;
      (row || notesSearch.input).focus();
    }

    function openNote(id) {
      return Promise.resolve(invoke("get_note", { id: id })).then(function (note) {
        S.openNote = note;
        S.openStatus = isRecording(id) ? "recording" : note.status === "recording" ? "tidying" : "done";
        notesListView.hidden = true;
        noteView.hidden = false;
        renderNoteView();
        var back = noteView.querySelector(".note-back");
        if (back) back.focus();
      }).catch(function (err) { toast(errText(err)); });
    }

    function noteText(note) {
      var lines = [noteTitle(note), new Date(note.started_ms).toLocaleString(), ""];
      if (note.summary) lines = lines.concat(summaryText(note), [""]);
      return lines.concat(transcriptLines(note)).join("\n");
    }

    // one line per turn, in time order, with the names given in this note
    function transcriptLines(note) {
      var segs = (note.segments || []).slice().sort(function (a, b) { return a.start_ms - b.start_ms; });
      return segs.map(function (seg) {
        return speakerName(seg.speaker, note) + " (" + clock(seg.start_ms) + "): " + seg.text;
      });
    }

    // "s2" is the second voice heard on the other side of the call
    function defaultSpeaker(id) {
      if (id === "me") return savedName() || "Me"; // the name given in setup
      if (id === "others") return "Others";
      var m = /^s([0-9]+)$/.exec(String(id || ""));
      return m ? "Speaker " + m[1] : String(id || "-");
    }

    // the name the user gave this speaker in this note, else the default
    function speakerName(id, note) {
      var names = (note || S.openNote || {}).speakers || {};
      return typeof names[id] === "string" && names[id] !== "" ? names[id] : defaultSpeaker(id);
    }

    // one name box per speaker; a name replaces the label on every line and in copied text
    function speakersRow(note) {
      var keys = ["me"];
      (note.segments || []).forEach(function (seg) { if (keys.indexOf(seg.speaker) === -1) keys.push(seg.speaker); });
      if (keys.length === 1) keys.push("others"); // nothing heard from the call yet
      var people = Array.isArray(note.participants) ? note.participants.filter(function (p) { return typeof p === "string" && p; }) : [];
      var listId = "call-people-" + note.id;
      var row = h("div", { class: "note-speakers", role: "group", "aria-label": "Speaker names" });
      var boxes = []; // the other speakers' name boxes, for the name chips
      var lastBox = null;
      if (people.length) row.appendChild(h("datalist", { id: listId }, people.map(function (p) { return h("option", { value: p }); })));
      keys.forEach(function (key) {
        var input = h("input", { class: "speaker-input", type: "text", maxlength: "60", placeholder: people.length && key !== "me" ? "Pick or type a name" : "Add a name", list: people.length && key !== "me" ? listId : null, value: (note.speakers || {})[key] || "" });
        input.addEventListener("change", function () { saveSpeaker(note.id, key, input.value.trim()); });
        if (key !== "me") {
          boxes.push(input);
          input.addEventListener("focus", function () { lastBox = input; });
        }
        input.addEventListener("keydown", function (event) { if (event.key === "Enter") input.blur(); });
        row.appendChild(h("label", { class: "speaker-field" }, h("span", { class: "speaker-key", text: defaultSpeaker(key) }), input));
      });
      if (!people.length) return row;
      // names Zoom never showed talking during a voice's lines: the user matches them, one click each
      var hint = h("div", { class: "call-people" },
        h("span", { class: "call-people-label", text: (note.source || "The call") + " showed:" }),
        people.map(function (p) {
          return h("button", { class: "chip", type: "button", text: p, "aria-label": "Use " + p + " as a speaker name", onclick: function () {
            var target = lastBox || boxes.filter(function (b) { return !b.value; })[0];
            if (!target) return;
            target.value = p;
            target.dispatchEvent(new Event("change"));
            lastBox = null;
          } });
        }),
        h("span", { class: "call-people-help", text: "Click a speaker's box, then a name, or pick from the box's list. A call app does not say who spoke, so local-stt only names a speaker on its own in a one-to-one call." })
      );
      return h("div", {}, row, hint);
    }

    function saveSpeaker(id, key, name) {
      Promise.resolve(invoke("rename_speaker", { id: id, speaker: key, name: name })).then(function (saved) {
        if (!S.openNote || S.openNote.id !== id) return;
        S.openNote.speakers = saved && saved.speakers && typeof saved.speakers === "object" ? saved.speakers : {};
        if (noteView._card) renderTranscript(noteView._card);
        announce(name ? defaultSpeaker(key) + " is now " + name + "." : defaultSpeaker(key) + " has its default name again.");
      }).catch(function (err) { toast("Couldn't rename: " + errText(err)); });
    }

    function turnRow(seg) {
      var row = h("div", { class: "turn turn-" + (seg.speaker === "me" ? "me" : "others"), "data-speaker": seg.speaker },
        h("div", { class: "turn-who" },
          h("span", { class: "turn-name", text: seg.heard && !(S.openNote && (S.openNote.speakers || {})[seg.speaker]) ? seg.heard : speakerName(seg.speaker) }),
          h("span", { class: "turn-time", text: clock(seg.start_ms) })
        ),
        h("div", { class: "turn-text", text: seg.text })
      );
      row._start = seg.start_ms;
      return row;
    }

    function renderTranscript(card) {
      clear(card);
      var segs = (S.openNote.segments || []).slice().sort(function (a, b) { return a.start_ms - b.start_ms; });
      if (segs.length === 0) {
        card.appendChild(h("div", { class: "turn-empty", text: S.openStatus === "recording" ? "Listening. Lines appear a few seconds after each pause." : "Nothing was transcribed." }));
        return;
      }
      segs.forEach(function (seg) { card.appendChild(turnRow(seg)); });
    }

    function renderNoteView() {
      var note = S.openNote;
      if (!note) return;
      // a re-render replaces the mute button, so keyboard focus follows it to the new one
      var active = document.activeElement;
      var refocusMute = !!(active && active.classList && active.classList.contains("note-mute"));
      var mute = null;
      clearInterval(noteTimer);
      clear(noteView);
      var recording = S.openStatus === "recording";
      var back = h("button", { class: "btn btn-quiet note-back", type: "button", onclick: showNotesList }, h("span", { text: "Notes" }));
      back.insertBefore(icon("chevron"), back.firstChild);
      var actions = h("div", { class: "note-actions" });
      if (!recording) {
        actions.appendChild(copyButton("Copy note", function () { return noteText(S.openNote); }));
        actions.appendChild(h("button", { class: "icon-btn", type: "button", "aria-label": "Delete note", onclick: function () { askDeleteNote(note.id); } }, icon("trash")));
      }
      var title = h("input", { class: "note-title", type: "text", maxlength: "200", "aria-label": "Note title", placeholder: noteTitle(Object.assign({}, note, { title: "" })), value: note.title || "" });
      function saveTitle() {
        var next = title.value.trim();
        if (next === (S.openNote.title || "")) return;
        Promise.resolve(invoke("rename_note", { id: note.id, title: next })).then(function (saved) {
          var title = saved && typeof saved.title === "string" ? saved.title : next;
          if (S.openNote && S.openNote.id === note.id) S.openNote.title = title;
          S.noteList.forEach(function (n) { if (n.id === note.id) n.title = title; });
        }).catch(function (err) { toast("Couldn't rename: " + errText(err)); });
      }
      title.addEventListener("change", saveTitle);
      title.addEventListener("keydown", function (event) { if (event.key === "Enter") title.blur(); });
      var meta = h("div", { class: "note-meta" },
        h("span", { text: new Date(note.started_ms).toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" }) + ", " + noteTime(note.started_ms) }),
        recording ? null : h("span", { class: "dot-sep", "aria-hidden": "true" }),
        recording ? null : h("span", { text: S.openStatus === "tidying" ? "Tidying..." : noteLength(note.started_ms, note.ended_ms) })
      );
      noteView.appendChild(h("div", { class: "note-top" }, back, actions));
      noteView.appendChild(title);
      noteView.appendChild(meta);
      noteView.appendChild(folderField(note));
      noteView.appendChild(speakersRow(note));
      if (recording) {
        var timer = h("span", { class: "note-timer", text: clock(Date.now() - S.notes.active.startedMs) });
        var muted = S.notes.active.micMuted === true;
        mute = h("button", { class: "btn note-mute", type: "button", "aria-pressed": muted ? "true" : "false", text: muted ? "Unmute" : "Mute my mic", onclick: toggleMicMute });
        noteView.appendChild(h("div", { class: "note-live", role: "group", "aria-label": "Recording" },
          h("span", { class: "rec-dot", "aria-hidden": "true" }),
          h("span", { class: "note-rec-label", text: "Recording" }),
          timer,
          muted ? h("span", { class: "tag tag-orange note-muted", text: "Mic muted" }) : null,
          h("span", { class: "note-live-gap" }),
          mute,
          h("button", { class: "btn", type: "button", text: "Copy Consent Line", onclick: copyConsent }),
          h("button", { class: "btn btn-danger-solid", type: "button", text: "Stop", onclick: stopNote })
        ));
        noteView.appendChild(h("p", { class: "footnote", text: "Use headphones, so your own words are not picked up twice." }));
        noteTimer = setInterval(function () {
          if (S.notes.active) timer.textContent = clock(Date.now() - S.notes.active.startedMs);
        }, 1000);
      }
      if (S.openStatus === "done" && summariesOn()) noteView.appendChild(summaryCard(note));
      var card = h("div", { class: "card transcript", role: "log", "aria-live": recording ? "polite" : "off" });
      if (!recording && (note.segments || []).length) {
        noteView.appendChild(h("div", { class: "transcript-head" },
          h("h3", { class: "sum-title", text: "Transcript" }),
          copyButton("Copy transcript", function () { return transcriptLines(S.openNote).join("\n"); })
        ));
      }
      noteView.appendChild(card);
      renderTranscript(card);
      noteView._card = card;
      if (refocusMute && mute) mute.focus();
    }

    // only your side goes silent; the call keeps recording
    function toggleMicMute() {
      var next = !(S.notes.active && S.notes.active.micMuted === true);
      Promise.resolve(invoke("set_note_mic_muted", { muted: next })).then(function () {
        if (S.notes.active) S.notes.active.micMuted = next;
        announce(next ? "Your microphone is muted in the note." : "Your microphone is back on in the note.");
        renderNoteView();
      }).catch(function (err) { toast("Couldn't change the mute: " + errText(err)); });
    }

    function copyConsent() {
      Promise.resolve(invoke("copy_text", { text: CONSENT_LINE })).then(function () {
        announce("Consent line copied.");
        toast("Consent line copied. Paste it in the meeting chat.");
      }).catch(function (err) { toast("Couldn't copy: " + errText(err)); });
    }

    // shown once: recording other people needs their consent in many places
    function askConsent(onContinue) {
      clear(dialog);
      dialog.appendChild(h("h2", { class: "dlg-title", id: "dlg-title", text: "Before you take notes" }));
      dialog.appendChild(h("p", { class: "dlg-body", text: "Taking notes records the other people on the call. In many places you need their consent. Tell them you are taking notes." }));
      dialog.appendChild(h("p", { class: "dlg-body consent-line", text: CONSENT_LINE }));
      var cancel = h("button", { class: "btn", type: "button", text: "Cancel", onclick: function () { closeDialog(); } });
      var copy = h("button", { class: "btn", type: "button", text: "Copy Consent Line", onclick: copyConsent });
      var go = h("button", { class: "btn btn-action", type: "button", text: "Continue", onclick: function () {
        closeDialog();
        patchConfig({ notes_consent_seen: true });
        onContinue();
      } });
      dialog.appendChild(h("div", { class: "dlg-actions" }, cancel, copy, go));
      if (typeof dialog.showModal === "function") dialog.showModal();
      else dialog.setAttribute("open", "");
      go.focus();
    }

    function newNote() {
      if (S.notes.supported === false) {
        toast(S.notes.reason || "Notes are not available on this computer.");
        return;
      }
      if (S.notes.active) {
        openNote(S.notes.active.id);
        return;
      }
      if (!(S.config && S.config.notes_consent_seen)) askConsent(startNote);
      else startNote();
    }

    function startNote() {
      Promise.resolve(invoke("start_note")).then(function (id) {
        var now = Date.now();
        S.notes.active = { id: id, startedMs: now };
        S.openNote = { id: id, title: "", started_ms: now, status: "recording", segments: [] };
        S.openStatus = "recording";
        notesListView.hidden = true;
        noteView.hidden = false;
        renderNoteView();
        announce("Taking notes.");
        loadNotes();
      }).catch(function (err) { toast("Couldn't start the note: " + errText(err)); });
    }

    function stopNote() {
      Promise.resolve(invoke("stop_note")).catch(function (err) { toast(errText(err)); });
    }

    function askDeleteNote(id) {
      askConfirm({
        title: "Delete this note?",
        body: "It will be removed from " + thisDevice() + ". This can't be undone.",
        confirm: "Delete",
        danger: true,
        onConfirm: function () {
          Promise.resolve(invoke("delete_notes", { ids: [id] })).then(function () {
            S.noteList = S.noteList.filter(function (n) { return n.id !== id; });
            showNotesList();
            announce("Deleted 1 note.");
          }).catch(function (err) { toast("Couldn't delete: " + errText(err)); });
        }
      });
    }

    function onNoteState(p) {
      if (!p || typeof p.id !== "string") return;
      if (p.status === "recording") {
        S.notes.active = { id: p.id, startedMs: typeof p.startedMs === "number" ? p.startedMs : Date.now(), micMuted: p.micMuted === true };
      } else if (S.notes.active && S.notes.active.id === p.id) {
        S.notes.active = null;
      }
      var open = S.openNote && S.openNote.id === p.id;
      if (open && p.status === "done") {
        openNote(p.id);
      } else if (open) {
        S.openStatus = p.status === "recording" ? "recording" : "tidying";
        renderNoteView();
      }
      if (S.tab === "notes") loadNotes();
      else S.noteListStale = true;
    }

    function onNoteSegment(p) {
      if (!p || !S.openNote || p.id !== S.openNote.id || !p.segment) return;
      S.openNote.segments = (S.openNote.segments || []).concat([p.segment]);
      var card = noteView._card;
      if (!card) return;
      var atEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 40;
      // one new row in time order, so a screen reader hears only the new line and a long call stays cheap
      var empty = card.querySelector(".turn-empty");
      if (empty) card.removeChild(empty);
      // while recording, a call line carries the name the call app showed; it is display only, Stop decides
      var row = turnRow(typeof p.heard === "string" && p.heard ? Object.assign({}, p.segment, { heard: p.heard }) : p.segment);
      var after = Array.prototype.find.call(card.children, function (el) { return el._start > p.segment.start_ms; });
      card.insertBefore(row, after || null);
      if (atEnd) scroller.scrollTop = scroller.scrollHeight; // follow the call unless the reader scrolled up
    }

    // one confirmation dialog for every action that deletes or downloads something
    function askConfirm(opts) {
      clear(dialog);
      dialog.appendChild(h("h2", { class: "dlg-title", id: "dlg-title", text: opts.title }));
      dialog.appendChild(h("p", { class: "dlg-body", text: opts.body }));
      var cancel = h("button", { class: "btn", type: "button", text: "Cancel", onclick: function () { closeDialog(); } });
      var confirm = h("button", { class: "btn " + (opts.danger ? "btn-danger-solid" : "btn-action"), type: "button", text: opts.confirm, onclick: function () {
        closeDialog();
        opts.onConfirm();
      } });
      dialog.appendChild(h("div", { class: "dlg-actions" }, cancel, confirm));
      if (typeof dialog.showModal === "function") dialog.showModal();
      else dialog.setAttribute("open", "");
      (opts.danger ? cancel : confirm).focus();
    }

    function thisDevice() {
      return S.platform === "windows" ? "this PC" : "this Mac";
    }

    function askClearHistory() {
      askConfirm({
        title: "Clear all history?",
        body: "This deletes every saved dictation from " + thisDevice() + ". It can't be undone.",
        confirm: "Clear History",
        danger: true,
        onConfirm: function () {
          Promise.resolve(invoke("clear_history")).then(function () {
            S.history = [];
            renderHistoryList();
            searchInput.focus(); // Clear History is off now
          }).catch(function (err) { toast("Couldn't clear history: " + errText(err)); });
        }
      });
    }

    function askTurnOffHistory() {
      askConfirm({
        title: "Turn off history?",
        body: "Saved dictations will be deleted from " + thisDevice() + ".",
        confirm: "Turn Off",
        danger: true,
        onConfirm: function () {
          patchConfig({ save_history: false }).then(function () {
            if (S.config && S.config.save_history === false) {
              S.history = [];
              renderHistoryList();
            }
          });
        }
      });
    }

    function closeDialog() {
      if (typeof dialog.close === "function") dialog.close();
      else dialog.removeAttribute("open");
    }

    // ---------- Model ----------

    var modelPanel = panels.model;

    function hardwareCard() {
      var hw = S.hardware || {};
      var system = systemLabel(hw, S.platform);
      var accel = hw.gpu_accel === true ? "Used for dictation" : hw.gpu_accel === false ? "Not used for dictation" : null;
      var items = [
        ["System", system, null],
        ["Processor", dash(hw.cpu), null],
        ["CPU threads", dash(hw.threads), null],
        ["Memory", hw.ram_gb === null || hw.ram_gb === undefined ? "-" : hw.ram_gb + " GB", null],
        ["Graphics", dash(hw.gpu), accel],
        ["Free disk", hw.free_disk_gb === null || hw.free_disk_gb === undefined ? "-" : hw.free_disk_gb + " GB", null]
      ];
      var grid = h("dl", { class: "hw-grid" });
      items.forEach(function (item) {
        grid.appendChild(h("div", { class: "hw-item" },
          h("dt", { text: item[0] }),
          h("dd", {}, item[1], item[2] ? h("span", { class: "hw-sub", text: item[2] }) : null)
        ));
      });
      return h("div", { class: "card hw" }, grid);
    }

    function sizeText(fit) {
      return typeof fit.size_mb === "number" ? fit.size_mb + " MB" : null;
    }

    function modelAction(fit, active, downloading, loading) {
      if (downloading) return h("span", { class: "pill pill-busy", text: "Downloading" });
      if (loading) return h("span", { class: "pill pill-busy", text: "Loading" });
      if (active) return h("span", { class: "pill pill-active" }, icon("check"), "Active");
      if (!fit.supported) return null;
      var size = sizeText(fit);
      var label = fit.downloaded ? "Use" : size ? "Download " + size : "Download";
      return h("button", {
        class: "btn btn-action",
        type: "button",
        text: label,
        "data-focus": "act-" + fit.id,
        "aria-label": (fit.downloaded ? "Use " : "Download ") + dash(fit.label) + (fit.downloaded || !size ? "" : ", " + size),
        onclick: function () { requestModel(fit); }
      });
    }

    // the checksum and a link to the same file on Hugging Face, where its page shows that checksum too
    function modelMeta(fit, inUse, ops) {
      ops = ops || { page: openModelPage, del: askDeleteModel };
      var hash = typeof fit.sha256 === "string" && fit.sha256 ? fit.sha256 : "-";
      var page = h("button", {
        class: "btn btn-quiet",
        type: "button",
        text: "View on Hugging Face",
        "data-focus": "page-" + fit.id,
        "aria-label": "View " + dash(fit.label) + " on Hugging Face",
        onclick: function () { ops.page(fit); }
      });
      var del = fit.downloaded && !inUse
        ? h("button", { class: "btn btn-danger btn-icon", type: "button", "data-focus": "del-" + fit.id, "aria-label": "Delete " + dash(fit.label), onclick: function () { ops.del(fit); } }, icon("trash"), h("span", { text: "Delete" }))
        : null;
      return h("div", { class: "mrow-meta" },
        h("span", { class: "mrow-sum" }, "SHA-256 ", h("span", { class: "mrow-hash", text: hash })),
        h("span", { class: "mrow-links" }, page, del)
      );
    }

    function modelRow(fit) {
      var active = S.activeModel === fit.id;
      var loading = S.loadingModel === fit.id;
      var progress = S.progress[fit.id];
      var inUse = active || loading || !!progress || (S.config && S.config.model === fit.id);
      var disabled = !fit.supported;
      var reasons = Array.isArray(fit.reasons) ? fit.reasons : [];

      var badges = h("span", { class: "badges" },
        fit.recommended ? h("span", { class: "tag tag-blue", text: "Recommended" }) : null,
        fit.downloaded ? h("span", { class: "tag tag-green", text: "Downloaded" }) : null,
        disabled ? h("span", { class: "tag tag-grey", text: "Not supported" }) : null,
        fit.translates === false && !(S.config && S.config.translate === false) ? h("span", { class: "tag tag-grey", text: "Not for translation" }) : null
      );

      var detail = null;
      if (progress) detail = progressBlock(fit, progressRefs);
      else delete progressRefs[fit.id];

      var error = S.modelErrors[fit.id] ? h("div", { class: "model-error", role: "alert", text: S.modelErrors[fit.id] }) : null;
      var stopped = S.modelNotes[fit.id] ? h("div", { class: "model-note", text: S.modelNotes[fit.id] }) : null;
      var why = disabled && reasons.length
        ? h("ul", { class: "reasons" }, reasons.map(function (r) { return h("li", {}, icon("info"), h("span", { text: r })); }))
        : null;

      return h("div", {
        class: "mrow" + (disabled ? " is-disabled" : "") + (active ? " is-active" : ""),
        role: "listitem"
      },
        h("div", { class: "mrow-head" },
          h("div", { class: "mrow-title" },
            h("span", { class: "mrow-name", text: dash(fit.label) }),
            h("span", { class: "mrow-size", text: sizeText(fit) || "-" }),
            badges
          ),
          modelAction(fit, active, !!progress, loading)
        ),
        modelMeta(fit, inUse), why, detail, error, stopped
      );
    }

    // the bar with a quiet Cancel beside it; one cancel stops every running download
    function progressBlock(fit, refs) {
      var track = h("div", { class: "track", role: "progressbar", "aria-label": "Download progress", "aria-valuemin": "0", "aria-valuemax": "100" }, h("i"));
      var line = h("div", { class: "progress-text" });
      refs[fit.id] = { track: track, bar: track.firstChild, text: line };
      paintProgress(fit.id);
      return h("div", { class: "progress" }, h("div", { class: "progress-bar-row" }, track, stopButton("cancel-" + fit.id, "Cancel download of " + dash(fit.label))), line);
    }

    function stopButton(key, label) {
      return h("button", { class: "btn btn-quiet stop-dl", type: "button", "data-focus": key, "aria-label": label,
        "aria-disabled": S.stoppingDownload ? "true" : null, text: S.stoppingDownload ? "Stopping..." : "Cancel", onclick: stopDownloads });
    }

    // every Cancel on screen follows the one flag, so a repaint never rebuilds a focused button
    function paintStops() {
      root.querySelectorAll(".stop-dl").forEach(function (node) {
        node.textContent = S.stoppingDownload ? "Stopping..." : "Cancel";
        if (S.stoppingDownload) node.setAttribute("aria-disabled", "true");
        else node.removeAttribute("aria-disabled");
      });
    }

    // the stopped event ends the flag; with nothing left running there is no event to wait for
    function settleStops() {
      if (!S.stoppingDownload || Object.keys(S.progress).length > 0) return;
      S.stoppingDownload = false;
      paintStops();
    }

    function stopDownloads() {
      if (S.stoppingDownload) return;
      S.stoppingDownload = true;
      paintStops();
      Promise.resolve(invoke("cancel_download")).then(settleStops).catch(function (err) {
        S.stoppingDownload = false;
        paintStops();
        toast("Couldn't stop the download: " + errText(err));
      });
    }

    function modelFocusAlternatives(key) {
      var at = key.indexOf("-");
      var id = key.slice(at + 1);
      var kind = key.slice(0, at);
      if (kind === "act") return ["cancel-" + id];
      if (kind === "cancel" || kind === "del") return ["act-" + id];
      return [];
    }

    function renderModels() {
      keepFocus(modelPanel, paintModels, modelFocusAlternatives);
    }

    function paintModels() {
      clear(modelPanel);
      progressRefs = {};
      if (!S.loaded) return;
      modelPanel.appendChild(h("h3", { class: "group-title", text: "This computer" }));
      modelPanel.appendChild(hardwareCard());
      modelPanel.appendChild(h("h3", { class: "group-title", text: "Speech model" }));
      var list = h("div", { class: "card speech-list", role: "list", "aria-label": "Speech models" });
      S.models.forEach(function (fit) { list.appendChild(modelRow(fit)); });
      modelPanel.appendChild(list);
      modelPanel.appendChild(h("p", { class: "footnote", text: "Models run on this computer. A download is checked against a fixed checksum before it is used." }));
      renderSummaryModels();
    }

    function paintProgress(id) {
      var ref = progressRefs[id] || summaryRefs[id];
      var info = S.progress[id];
      if (!ref || !info) return;
      var known = typeof info.total === "number" && info.total > 0 && typeof info.downloaded === "number";
      var fraction = known ? Math.min(1, info.downloaded / info.total) : 0;
      ref.bar.style.transform = "scaleX(" + fraction.toFixed(4) + ")";
      ref.track.classList.toggle("indeterminate", !known);
      if (known) ref.track.setAttribute("aria-valuenow", String(Math.round(fraction * 100)));
      else ref.track.removeAttribute("aria-valuenow");
      ref.text.textContent = known
        ? mb(info.downloaded) + " of " + mb(info.total) + "  (" + Math.round(fraction * 100) + "%)"
        : "Starting download...";
    }

    // a model that is not on disk costs a big download, so say how big before starting it
    function requestModel(fit) {
      if (fit.downloaded) {
        chooseModel(fit);
        return;
      }
      var size = sizeText(fit);
      askConfirm({
        title: "Download " + dash(fit.label) + "?",
        body: (size ? size + " will be downloaded" : "It will be downloaded") + ", checked against a fixed checksum, and kept on " + thisDevice() + " for quick switching.",
        confirm: size ? "Download " + size : "Download",
        onConfirm: function () { chooseModel(fit); }
      });
    }

    function openModelPage(fit) {
      Promise.resolve(invoke("open_model_page", { id: fit.id })).catch(function (err) { toast(errText(err)); });
    }

    function askDeleteModel(fit) {
      var size = sizeText(fit);
      askConfirm({
        title: "Delete " + dash(fit.label) + "?",
        body: (size ? "This frees " + size + " on " : "This removes it from ") + thisDevice() + ". You can download it again here.",
        confirm: "Delete",
        danger: true,
        onConfirm: function () {
          delete S.modelErrors[fit.id];
          Promise.resolve(invoke("delete_model", { id: fit.id })).then(function () {
            toast(dash(fit.label) + " deleted.");
            return refreshState();
          }).catch(function (err) {
            S.modelErrors[fit.id] = errText(err);
            renderModels();
          });
        }
      });
    }

    function chooseModel(fit) {
      if (!fit.supported || S.progress[fit.id] || S.loadingModel === fit.id || S.activeModel === fit.id) return;
      delete S.modelErrors[fit.id];
      delete S.modelNotes[fit.id];
      if (fit.downloaded) S.loadingModel = fit.id;
      else S.progress[fit.id] = { downloaded: null, total: null };
      renderModels();
      Promise.resolve(invoke("choose_model", { id: fit.id })).catch(function (err) {
        delete S.progress[fit.id];
        if (S.loadingModel === fit.id) S.loadingModel = "";
        S.modelErrors[fit.id] = errText(err);
        renderModels();
      });
    }


    // ---------- Summary models (a section of the Model tab) ----------

    var summaryRefs = {};

    // the model a Summarize click uses, as the app picks it: chosen and downloaded, else the recommended one
    function summaryModel() {
      var list = S.summaryModels || [];
      var chosen = S.config && S.config.summary_model;
      var usable = list.filter(function (f) { return f.downloaded && f.supported; });
      return usable.filter(function (f) { return f.id === chosen; })[0] ||
        usable.filter(function (f) { return f.recommended; })[0] ||
        usable[usable.length - 1] || null;
    }

    function summaryRow(fit) {
      var used = summaryModel();
      var inUse = !!used && used.id === fit.id;
      var progress = S.progress[fit.id];
      var busy = !!progress || (inUse && !!S.summarizing);
      var disabled = !fit.supported;
      var reasons = Array.isArray(fit.reasons) ? fit.reasons : [];
      var badges = h("span", { class: "badges" },
        fit.recommended ? h("span", { class: "tag tag-blue", text: "Recommended" }) : null,
        fit.downloaded ? h("span", { class: "tag tag-green", text: "Downloaded" }) : null,
        disabled ? h("span", { class: "tag tag-grey", text: "Not supported" }) : null
      );
      var action = null;
      if (progress) action = h("span", { class: "pill pill-busy", text: "Downloading" });
      else if (inUse) action = h("span", { class: "pill pill-active" }, icon("check"), "In use");
      else if (!disabled) {
        var size = sizeText(fit);
        action = h("button", {
          class: "btn btn-action", type: "button", "data-focus": "act-" + fit.id,
          text: fit.downloaded ? "Use" : size ? "Download " + size : "Download",
          "aria-label": (fit.downloaded ? "Use " : "Download ") + dash(fit.label) + (fit.downloaded || !size ? "" : ", " + size),
          onclick: function () { requestSummaryModel(fit); }
        });
      }
      var detail = progress ? progressBlock(fit, summaryRefs) : null;
      var notes = reasons.slice();
      if (fit.hint) notes.push(fit.hint);
      var why = notes.length
        ? h("ul", { class: "reasons" }, notes.map(function (r) { return h("li", {}, icon("info"), h("span", { text: r })); }))
        : null;
      var error = S.modelErrors[fit.id] ? h("div", { class: "model-error", role: "alert", text: S.modelErrors[fit.id] }) : null;
      var stopped = S.modelNotes[fit.id] ? h("div", { class: "model-note", text: S.modelNotes[fit.id] }) : null;
      return h("div", { class: "mrow" + (disabled ? " is-disabled" : "") + (inUse ? " is-active" : ""), role: "listitem" },
        h("div", { class: "mrow-head" },
          h("div", { class: "mrow-title" },
            h("span", { class: "mrow-name", text: dash(fit.label) }),
            h("span", { class: "mrow-size", text: sizeText(fit) || "-" }),
            badges
          ),
          action
        ),
        h("p", { class: "mrow-about", text: dash(fit.maker) + ". " + dash(fit.about) }),
        modelMeta(fit, busy, { page: openSummaryModelPage, del: askDeleteSummaryModel }), why, detail, error, stopped
      );
    }

    // appended by renderModels, below the speech models
    // off unless the user turned it on or picked a summary model
    function summariesOn() {
      return !!(S.config && S.config.summaries === true);
    }

    function renderSummaryModels() {
      summaryRefs = {};
      modelPanel.appendChild(h("h3", { class: "group-title", id: "summary-models", text: "Summary model" }));
      modelPanel.appendChild(h("p", { class: "footnote", text: "Optional. A summary model writes an overview, what each person said and the action items for a note. Notes work without one." }));
      var sw = toggle({
        label: "Summaries",
        value: summariesOn,
        onChange: function (v) {
          Promise.resolve(patchConfig({ summaries: v })).then(function () {
            renderModels();
            if (S.openNote && S.openStatus === "done") renderNoteView();
          });
        }
      });
      sw.el.dataset.focus = "summaries";
      modelPanel.appendChild(card([settingRow("Summaries", function () {
        return summariesOn()
          ? "Shows Summarize on finished notes. A summary runs only when you click it."
          : "Off: notes show no Summarize button and no summary model runs. Downloading a model below turns it on.";
      }, sw.el)]));
      var list = h("div", { class: "card summary-list" + (summariesOn() ? "" : " is-off"), role: "list", "aria-label": "Summary models" });
      S.summaryModels.forEach(function (fit) { list.appendChild(summaryRow(fit)); });
      modelPanel.appendChild(list);
      modelPanel.appendChild(h("p", { class: "footnote", text: "Recommended fits this computer's memory and graphics. Summaries are written on this computer; the note never leaves it." }));
    }

    function showSummaryModels() {
      showTab("model");
      var head = document.getElementById("summary-models");
      if (head) head.scrollIntoView({ block: "start" });
    }

    function requestSummaryModel(fit) {
      if (fit.downloaded) {
        chooseSummaryModel(fit);
        return;
      }
      var size = sizeText(fit);
      askConfirm({
        title: "Download " + dash(fit.label) + "?",
        body: (size ? size + " will be downloaded from " : "It will be downloaded from ") + dash(fit.maker) + "'s page on Hugging Face, checked against a fixed checksum, and kept on " + thisDevice() + ". After that, summaries need no network.",
        confirm: size ? "Download " + size : "Download",
        onConfirm: function () { chooseSummaryModel(fit); }
      });
    }

    function chooseSummaryModel(fit) {
      if (!fit.supported || S.progress[fit.id]) return;
      delete S.modelErrors[fit.id];
      delete S.modelNotes[fit.id];
      if (!fit.downloaded) S.progress[fit.id] = { downloaded: null, total: null };
      renderModels();
      Promise.resolve(invoke("choose_summary_model", { id: fit.id })).then(function () {
        if (fit.downloaded) return refreshState();
      }).catch(function (err) {
        delete S.progress[fit.id];
        S.modelErrors[fit.id] = errText(err);
        renderModels();
      });
    }

    function openSummaryModelPage(fit) {
      Promise.resolve(invoke("open_summary_model_page", { id: fit.id })).catch(function (err) { toast(errText(err)); });
    }

    function askDeleteSummaryModel(fit) {
      var size = sizeText(fit);
      askConfirm({
        title: "Delete " + dash(fit.label) + "?",
        body: (size ? "This frees " + size + " on " : "This removes it from ") + thisDevice() + ". Summaries you already have stay.",
        confirm: "Delete",
        danger: true,
        onConfirm: function () {
          delete S.modelErrors[fit.id];
          Promise.resolve(invoke("delete_summary_model", { id: fit.id })).then(function () {
            toast(dash(fit.label) + " deleted.");
            return refreshState();
          }).catch(function (err) {
            S.modelErrors[fit.id] = errText(err);
            renderModels();
          });
        }
      });
    }

    // the summary as plain lines, for Copy note
    function summaryText(note) {
      var sum = note.summary;
      var lines = ["Summary", sum.overview || ""];
      (sum.by_speaker || []).forEach(function (p) {
        lines.push("", speakerName(p.speaker, note) + ":");
        (p.points || []).forEach(function (point) { lines.push("- " + point); });
      });
      if ((sum.action_items || []).length) {
        lines.push("", "Action items:");
        sum.action_items.forEach(function (a) {
          lines.push("- " + a.task + " (" + (a.owner ? speakerName(a.owner, note) : "Unassigned") + ", " + clock(a.at_ms) + ")");
        });
      }
      return lines;
    }

    function summaryCard(note) {
      var box = h("section", { class: "card note-summary", "aria-label": "Summary" });
      var head = h("div", { class: "sum-head" }, h("h3", { class: "sum-title", text: "Summary" }));
      box.appendChild(head);
      var mine = S.summarizing === note.id;
      if (mine) {
        var step = S.summaryStep;
        var part = step && typeof step.total === "number" && step.total > 0
          ? "Summarizing: step " + Math.min(step.done + 1, step.total) + " of " + step.total + "..."
          : "Summarizing...";
        var stop = h("button", { class: "btn btn-quiet", type: "button", "data-focus": "stop-summary", "aria-disabled": S.stoppingSummary ? "true" : null,
          text: S.stoppingSummary ? "Stopping..." : "Stop", onclick: function () { stopSummary(stop); } });
        box.appendChild(h("div", { class: "sum-busy-row" }, h("p", { class: "sum-busy", role: "status", text: part }), stop));
        box.appendChild(h("p", { class: "footnote", text: "This runs on this computer and can take a few minutes for a long call." }));
        return box;
      }
      var model = summaryModel();
      var label = note.summary ? "Summarize Again" : "Summarize";
      var tools = h("div", { class: "sum-tools" });
      head.appendChild(tools);
      if (note.summary) tools.appendChild(copyButton("Copy summary", function () { return summaryText(S.openNote).join("\n"); }));
      if (model) {
        tools.appendChild(h("button", { class: note.summary ? "btn" : "btn btn-action", type: "button", text: label,
          disabled: !!S.summarizing, onclick: function () { summarize(note.id); } }));
      } else {
        tools.appendChild(h("button", { class: "btn", type: "button", text: "Choose a Summary Model", onclick: showSummaryModels }));
      }
      if (!note.summary) {
        box.appendChild(h("p", { class: "sum-empty", text: model
          ? "An overview, what each person said and the action items, written on this computer with " + dash(model.label) + "."
          : "Download a summary model in the Model tab to summarize notes on this computer." }));
        return box;
      }
      var sum = note.summary;
      box.appendChild(h("p", { class: "sum-overview", text: sum.overview || "-" }));
      if ((sum.by_speaker || []).length) {
        box.appendChild(h("h4", { class: "sum-sub", text: "Who said what" }));
        var people = h("div", { class: "sum-people" });
        sum.by_speaker.forEach(function (p) {
          people.appendChild(h("div", { class: "sum-person" },
            h("div", { class: "sum-name", text: speakerName(p.speaker, note) }),
            h("ul", { class: "sum-list" }, (p.points || []).map(function (point) { return h("li", { text: point }); }))
          ));
        });
        box.appendChild(people);
      }
      box.appendChild(h("h4", { class: "sum-sub", text: "Action items" }));
      var items = sum.action_items || [];
      box.appendChild(items.length
        ? h("ul", { class: "sum-list sum-actions" }, items.map(function (a) {
          return h("li", {},
            h("span", { text: a.task }),
            h("span", { class: "sum-owner", text: (a.owner ? speakerName(a.owner, note) : "Unassigned") + ", " + clock(a.at_ms) })
          );
        }))
        : h("p", { class: "sum-empty", text: "None found." }));
      var made = (S.summaryModels || []).filter(function (f) { return f.id === sum.model; })[0];
      box.appendChild(h("p", { class: "footnote", text: "Written on this computer by " + (made ? made.label : "a summary model") + ". Check it against the transcript below." }));
      return box;
    }

    // the app ends the summary with the usual event, whose "stopped" wording is a quiet end
    function stopSummary(button) {
      if (S.stoppingSummary || !S.summarizing) return;
      S.stoppingSummary = true;
      button.textContent = "Stopping...";
      button.setAttribute("aria-disabled", "true");
      Promise.resolve(invoke("cancel_summary")).then(function () {
        if (!S.summarizing) S.stoppingSummary = false;
      }).catch(function (err) {
        S.stoppingSummary = false;
        button.textContent = "Stop";
        button.removeAttribute("aria-disabled");
        toast("Couldn't stop the summary: " + errText(err));
      });
    }

    function summarize(id) {
      if (S.summarizing) return;
      S.summarizing = id;
      S.summaryStep = null;
      S.stoppingSummary = false;
      renderNoteView();
      var stop = findFocus(noteView, "stop-summary");
      if (stop) stop.focus(); // Summarize turned into Stop in place
      Promise.resolve(invoke("summarize_note", { id: id })).catch(function (err) {
        S.summarizing = null;
        toast("Couldn't summarize: " + errText(err));
        renderNoteView();
      });
    }

    // ---------- Settings ----------

    var settingsPanel = panels.settings;

    function syncSettings() {
      applyAppearance();
      syncers.forEach(function (fn) { fn(); });
      OB.syncers.forEach(function (fn) { fn(); });
      if (S.insightsSync) S.insightsSync(); // the Insights switch lives outside the settings syncers
    }

    // a function description is re-read on every sync, for text that depends on another setting
    function settingRow(title, description, control, extra) {
      var desc = description ? h("div", { class: "srow-desc" }) : null;
      if (typeof description === "function") {
        desc.textContent = description();
        sink.push(function () { desc.textContent = description(); });
      } else if (desc) {
        desc.textContent = description;
      }
      return h("div", { class: "srow" },
        h("div", { class: "srow-text" },
          h("div", { class: "srow-title", text: title }),
          desc
        ),
        h("div", { class: "srow-control" }, control),
        extra || null
      );
    }

    function card(rows) {
      return h("div", { class: "card" }, rows);
    }

    function addSync(control) {
      sink.push(control.sync);
      return control.el;
    }

    // builds with controls registering into list, then restores the Settings list
    function withSink(list, build) {
      var saved = sink;
      sink = list;
      try { return build(); } finally { sink = saved; }
    }

    function cfg() {
      return S.config;
    }

    function langOptions() {
      return [{ value: "auto", label: "Auto-detect" }].concat(LANGUAGES);
    }

    // the controls below serve both Settings and the Customize step of setup
    function pushRow() {
      return settingRow("Push to talk", "Hold to talk, release to paste.", addSync(hotkeyControl("hold")));
    }

    function outputLanguageRow() {
      return settingRow("Output language", "English translates what you say and can shorten long speech. Spoken language keeps every word.", addSync(segmented({
        role: "radiogroup", label: "Output language",
        items: [{ value: "english", label: "English" }, { value: "spoken", label: "Spoken language" }],
        value: function () { return cfg().translate ? "english" : "spoken"; },
        onChange: function (v) { patchConfig({ translate: v === "english" }); }
      })));
    }

    function spokenLanguageRow() {
      return settingRow("Spoken language", "Auto-detect works for most speech.", addSync(select({
        label: "Spoken language", options: langOptions,
        value: function () { return cfg().language; },
        onChange: function (v) { patchConfig({ language: v }); }
      })));
    }

    function pasteRow() {
      return settingRow("Paste into the focused app", "Off copies to the clipboard only.", addSync(toggle({
        label: "Paste into the focused app",
        value: function () { return cfg().paste; },
        onChange: function (v) { patchConfig({ paste: v }); }
      })));
    }

    function smartFormatRow() {
      return settingRow("Smart formatting", "Turns spoken lists (\"point one, point two\" or \"first, second\") into numbered lists, removes \"uh\" and \"um\", and fixes spacing.", addSync(toggle({
        label: "Smart formatting",
        value: function () { return cfg().smart_format; },
        onChange: function (v) { patchConfig({ smart_format: v }); }
      })));
    }

    function saveHistoryRow() {
      return settingRow("Save history", "Off keeps nothing on disk and deletes what is saved.", addSync(toggle({
        label: "Save history",
        value: function () { return cfg().save_history; },
        onChange: function (v) {
          if (v) patchConfig({ save_history: true });
          else askTurnOffHistory();
        }
      })));
    }

    var KEEP_CHOICES = [
      { value: "0", label: "Forever" },
      { value: "365", label: "1 year" },
      { value: "90", label: "90 days" },
      { value: "30", label: "30 days" },
      { value: "7", label: "7 days" }
    ];
    var KEEP_KINDS = {
      history: { field: "history_keep_days", title: "Keep dictation history", one: "dictation", many: "dictations", desc: "Older dictations are deleted when you choose, and each time local-stt starts." },
      notes: { field: "notes_keep_days", title: "Keep notes", one: "note", many: "notes", desc: "Older finished notes are deleted when you choose, and each time local-stt starts." }
    };

    function keepLabel(days) {
      var known = KEEP_CHOICES.find(function (o) { return o.value === String(days); });
      if (known) return known.label;
      return days === 1 ? "1 day" : days + " days";
    }

    function keptDays(info) {
      var days = cfg()[info.field];
      return typeof days === "number" && days >= 0 ? days : 0;
    }

    // a shorter choice deletes at once, so it says how many go before it is saved
    function chooseKeep(kind, days) {
      var info = KEEP_KINDS[kind];
      var was = keptDays(info);
      var change = {};
      change[info.field] = days;
      syncSettings(); // the saved choice stays shown until this one is confirmed
      var shorter = days > 0 && (was === 0 || days < was);
      if (!shorter) {
        patchConfig(change);
        return;
      }
      Promise.resolve(invoke("count_older_than", { kind: kind, days: days })).then(function (n) {
        if (typeof n !== "number" || !isFinite(n)) throw "no count came back";
        if (n === 0) {
          patchConfig(change);
          return;
        }
        askConfirm({
          title: "Delete " + n.toLocaleString("en-US") + " " + (n === 1 ? info.one : info.many) + "?",
          body: "Your " + info.many + " older than " + keepLabel(days) + " will be deleted from " + thisDevice() + " now, and each time local-stt starts. It can't be undone.",
          confirm: "Delete",
          danger: true,
          onConfirm: function () { patchConfig(change); }
        });
      }).catch(function (err) { toast("Couldn't count " + info.many + ": " + errText(err)); });
    }

    function keepRow(kind) {
      var info = KEEP_KINDS[kind];
      return settingRow(info.title, info.desc, addSync(select({
        label: info.title,
        options: function () {
          var days = keptDays(info);
          var known = KEEP_CHOICES.some(function (o) { return o.value === String(days); });
          return known ? KEEP_CHOICES : KEEP_CHOICES.concat([{ value: String(days), label: keepLabel(days) }]);
        },
        value: function () { return String(keptDays(info)); },
        onChange: function (v) { chooseKeep(kind, Number(v)); }
      })));
    }

    function startAtLoginRow() {
      return settingRow("Start at login", "Opens local-stt when you log in. Turning it on installs local-stt first if needed.", addSync(toggle({
        label: "Start at login",
        value: function () { return typeof S.autostartEnabled === "boolean" ? S.autostartEnabled : cfg().autostart; },
        onChange: function (v) { patchConfig({ autostart: v }); }
      })));
    }

    // saves on change (blur or Enter) and shows the app's refusal under the field
    function nameControl() {
      var input = h("input", { class: "ob-input srow-input", type: "text", maxlength: "60", placeholder: "Your name", autocomplete: "off", spellcheck: "false", "aria-label": "Your name" });
      var error = h("div", { class: "field-error", role: "alert", hidden: true });
      input.addEventListener("change", function () {
        var name = input.value.trim();
        if (name === savedName()) {
          error.hidden = true;
          return;
        }
        Promise.resolve(invoke("set_config", { patch: { user_name: name } })).then(function (saved) {
          if (saved && typeof saved === "object") S.config = saved;
          error.hidden = true;
          syncSettings();
        }).catch(function (err) {
          error.textContent = errText(err);
          error.hidden = false;
        });
      });
      function sync() {
        if (document.activeElement !== input) input.value = savedName();
      }
      sync();
      return { el: h("div", { class: "hk-wrap" }, input, error), sync: sync };
    }

    function startCapture(slot) {
      S.capturingSlot = slot;
      S.hotkeyErrors = noHotkeyErrors();
      syncSettings();
      announce("Press your shortcut now. Escape cancels.");
      Promise.resolve(invoke("start_hotkey_capture", { slot: slot })).catch(function (err) {
        if (S.capturingSlot === slot) S.capturingSlot = null;
        S.hotkeyErrors[slot] = errText(err);
        syncSettings();
      });
    }

    function stopCapture() {
      if (!S.capturingSlot) return;
      S.capturingSlot = null;
      syncSettings();
      Promise.resolve(invoke("cancel_hotkey_capture")).catch(function () {});
    }

    // one shortcut field with its own Reset; hands-free and edit also get Turn off, and edit has no default
    function hotkeyControl(slot) {
      var info = SLOTS[slot];
      var defaults = { hold: DEFAULT_COMBO, toggle: DEFAULT_TOGGLE }[slot] || null;
      var field = h("button", { class: "hk", type: "button", "data-slot": slot });
      var reset = h("button", { class: "btn btn-quiet", type: "button", text: "Reset", "aria-label": "Reset " + info.name + " shortcut", onclick: function () {
        var change = {};
        change[info.field] = defaults[S.platform];
        patchConfig(change);
      } });
      var turnOff = slot !== "hold" ? h("button", { class: "btn btn-quiet", type: "button", text: "Turn Off", "aria-label": "Turn off " + info.name.toLowerCase(), onclick: function () {
        var change = {};
        change[info.field] = null;
        patchConfig(change);
      } }) : null;
      var error = h("div", { class: "field-error", role: "alert", hidden: true });
      var warn = h("div", { class: "field-warn", hidden: true });

      field.addEventListener("click", function () {
        if (S.capturingSlot === slot) {
          stopCapture();
        } else {
          field.focus(); // WebKit does not focus a button on click, and blur is how capture ends
          startCapture(slot);
        }
      });
      field.addEventListener("blur", function () {
        if (S.capturingSlot === slot) stopCapture(); // another slot's capture is not ours to end
      });
      field.addEventListener("keydown", function (event) {
        if (S.capturingSlot !== slot) return;
        event.preventDefault(); // keys belong to the OS hook while capturing
        if (event.key === "Escape") stopCapture();
      });

      var drawn = null; // what the field shows now; redrawing an unchanged field would eat a click already under way
      function sync() {
        var capturing = S.capturingSlot === slot;
        var parts = slotParts(slot);
        var off = !slotCombo(slot);
        var shown = capturing ? "capturing" : parts.join("+") + (off ? "off" : "");
        field.classList.toggle("capturing", capturing);
        if (capturing) field.setAttribute("aria-label", info.name + " shortcut: press your shortcut now.");
        else if (off) field.setAttribute("aria-label", info.name + " shortcut: off. Click to turn on.");
        else field.setAttribute("aria-label", info.name + " shortcut: " + parts.join(" plus ") + ". Click to change.");
        if (shown !== drawn) {
          drawn = shown;
          clear(field);
          if (capturing) field.appendChild(h("span", { class: "hk-prompt" }, h("i", { class: "hk-pulse" }), "Press your shortcut..."));
          else if (parts.length) field.appendChild(keycaps(parts));
          else field.appendChild(h("span", { class: "hk-prompt", text: slot === "hold" ? "-" : "Off" }));
        }
        error.hidden = S.hotkeyErrors[slot] === "";
        error.textContent = S.hotkeyErrors[slot];
        var clash = capturing ? null : clashFor(slot);
        warn.hidden = !clash;
        warn.textContent = clash ? osName() + " also uses this for " + clash.with + ", so it may not reach local-stt. " + clash.fix : "";
        reset.hidden = capturing || !S.config || !defaults || sameCombo(slotCombo(slot), defaults[S.platform]);
        if (turnOff) turnOff.hidden = capturing || off;
      }
      sync();
      return { el: h("div", { class: "hk-wrap" }, h("div", { class: "hk-line" }, field, reset, turnOff), error, warn), sync: sync };
    }

    // edit runs the summary model, so without one the row says so and offers the Model tab
    function editRow() {
      var key = hotkeyControl("edit");
      sink.push(key.sync);
      var needs = h("div", { class: "field-warn edit-needs-model", hidden: true },
        "Needs a summary model. ",
        h("button", { class: "linklike", type: "button", text: "Open the Model tab", onclick: function () { showTab("model"); } }));
      sink.push(function () { needs.hidden = editModelReady(); });
      needs.hidden = editModelReady();
      key.el.appendChild(needs);
      return settingRow("Edit selection", "Select text in any app, hold this and say how to change it, like \"make it friendlier\" or \"turn this into bullets\". The summary model rewrites it on this computer; Undo brings the original back.", key.el);
    }

    function editModelReady() {
      return (S.summaryModels || []).some(function (f) { return f.downloaded === true; });
    }

    // the right macOS needs for the shortcut and paste, with a way straight to the setting
    function accessControl() {
      var status = h("span", { class: "tag" });
      var open = h("button", { class: "btn", type: "button", text: "Open Settings", onclick: function () {
        Promise.resolve(invoke("open_accessibility_settings")).catch(function (err) { toast(errText(err)); });
      } });
      function sync() {
        var ok = S.accessibility === true;
        status.className = "tag " + (ok ? "tag-green" : "tag-red");
        status.textContent = ok ? "Allowed" : "Not allowed";
        open.hidden = ok;
      }
      sync();
      return { el: h("div", { class: "srow-controls" }, status, open), sync: sync };
    }

    // macOS can make Fn (Globe) switch keyboard language, which swallows an Fn shortcut
    function fnKeyControl() {
      var status = h("span", { class: "tag" });
      var open = h("button", { class: "btn", type: "button", text: "Open Settings", onclick: openKeyboardSettings });
      function sync() {
        var ok = S.fnKeyConflict !== true;
        status.className = "tag " + (ok ? "tag-green" : "tag-red");
        status.textContent = ok ? "Ready" : "Switches language";
        open.hidden = ok;
      }
      sync();
      return { el: h("div", { class: "srow-controls" }, status, open), sync: sync };
    }

    function fnKeyDescription() {
      return S.fnKeyConflict === true
        ? "Pressing Fn switches your keyboard language, so the shortcut may not work. In Keyboard settings, set “Press 🌐 key to” to Do Nothing."
        : "Fn is free for your shortcut.";
    }

    function accessDescription() {
      return S.accessibility === true
        ? "The shortcut, paste and call names in notes work."
        : "Needed for the shortcut, paste and call names in notes. Already on? Remove local-stt with the minus button and add it again.";
    }

    // quits, installs again (the newest version when one is out), and reopens
    function reinstallControl() {
      var busy = false;
      var button = h("button", { class: "btn", type: "button", onclick: askReinstall });
      function sync() {
        button.disabled = busy;
        button.textContent = busy ? "Reinstalling..." : "Reinstall...";
      }
      function askReinstall() {
        if (busy) return;
        clear(dialog);
        dialog.appendChild(h("h2", { class: "dlg-title", id: "dlg-title", text: "Reinstall local-stt?" }));
        var mac = S.platform !== "windows";
        var intro = "local-stt quits, installs again (the newest version when one is out) and opens again." + (mac ? " macOS then asks for its permissions afresh." : "");
        var body = h("p", { class: "dlg-body", text: intro });
        dialog.appendChild(body);
        var wipe = h("input", { type: "checkbox", class: "check", id: "reinstall-clean" });
        dialog.appendChild(h("label", { class: "dlg-check", for: "reinstall-clean" }, wipe, h("span", { text: "Also delete my settings, history, notes, insights, voice fingerprint and logs. Downloaded models stay." })));
        var cancel = h("button", { class: "btn", type: "button", text: "Cancel", onclick: function () { closeDialog(); } });
        var go = h("button", { class: "btn btn-action", type: "button", text: "Reinstall", onclick: function () {
          var clean = wipe.checked;
          closeDialog();
          busy = true;
          sync();
          Promise.resolve(invoke("reinstall_app", { clean: clean })).then(function (message) {
            toast(typeof message === "string" && message !== "" ? message : "Reinstalled. local-stt opens again in a moment.");
          }).catch(function (err) {
            busy = false;
            sync();
            toast("Couldn't reinstall: " + errText(err));
          });
        } });
        // deleting data turns the confirm red, like every other delete
        wipe.addEventListener("change", function () {
          body.textContent = intro + (wipe.checked ? " Setup runs again afterwards." : "");
          go.className = "btn " + (wipe.checked ? "btn-danger-solid" : "btn-action");
          go.textContent = wipe.checked ? "Delete and Reinstall" : "Reinstall";
        });
        dialog.appendChild(h("div", { class: "dlg-actions" }, cancel, go));
        if (typeof dialog.showModal === "function") dialog.showModal();
        else dialog.setAttribute("open", "");
        cancel.focus();
      }
      sync();
      return { el: button, sync: sync };
    }

    // saves a report in the app's folder and shows it in Finder or Explorer; nothing is sent anywhere
    function reportControl() {
      var busy = false;
      var savedPath = ""; // where this session's last report went
      var finder = S.platform === "windows" ? "Explorer" : "Finder";
      var button = h("button", { class: "btn", type: "button", onclick: function () {
        if (busy) return;
        busy = true;
        sync();
        Promise.resolve(invoke("export_diagnostics")).then(function (path) {
          savedPath = typeof path === "string" ? path : "";
          toast("Report saved and shown in " + finder + ". Read it before you share it.");
        }).catch(function (err) {
          toast("Couldn't save the report: " + errText(err));
        }).then(function () {
          busy = false;
          sync();
        });
      } });
      var show = h("button", { class: "btn btn-quiet", type: "button", text: "Show in " + finder, hidden: true, onclick: function () {
        Promise.resolve(invoke("reveal_diagnostics")).catch(function (err) { toast(errText(err)); });
      } });
      var where = h("div", { class: "report-path", hidden: true });
      function sync() {
        button.disabled = busy;
        button.textContent = busy ? "Saving..." : "Export Report";
        show.hidden = savedPath === "";
        where.hidden = savedPath === "";
        where.textContent = savedPath ? "Saved to " + savedPath : "";
      }
      sync();
      return { el: h("div", { class: "hk-wrap" }, h("div", { class: "hk-line" }, show, button), where), sync: sync };
    }

    // the button reads Checking... until the app answers with a notice or update-available
    function checkControl() {
      var button = h("button", { class: "btn", type: "button", onclick: function () {
        if (S.checkingUpdates) return;
        S.checkingUpdates = true;
        syncSettings();
        clearTimeout(checkTimer);
        checkTimer = setTimeout(finishCheck, 30000); // an unanswered check must not leave the button stuck
        Promise.resolve(invoke("check_for_updates")).catch(function (err) {
          finishCheck();
          toast("Couldn't check for updates: " + errText(err));
        });
      } });
      function sync() {
        button.textContent = S.checkingUpdates ? "Checking..." : "Check for Updates";
        button.disabled = S.checkingUpdates;
      }
      sync();
      return { el: button, sync: sync };
    }

    // wording and button follow the app's installed flag and the platform's launcher names
    function installRow() {
      var desc = h("div", { class: "srow-desc" });
      var button = h("button", { class: "btn", type: "button", onclick: function () {
        if (S.installed || S.installing) return;
        S.installing = true;
        syncSettings();
        Promise.resolve(invoke("install_app")).then(function (sentence) {
          toast(typeof sentence === "string" && sentence ? sentence : "Installed.");
          return reloadState();
        }).catch(function (err) {
          toast("Couldn't install: " + errText(err));
        }).then(function () {
          S.installing = false;
          syncSettings();
        });
      } });
      function sync() {
        var windows = S.platform === "windows";
        var where = windows ? "your Start menu" : "your Applications folder";
        var finder = windows ? "Windows search" : "Spotlight";
        desc.textContent = S.installed
          ? "local-stt is in " + where + " (" + finder + " finds it) and the local-stt terminal command is set up."
          : "Add local-stt to " + (windows ? "the Start menu so Windows search finds it" : "Applications so Spotlight finds it") + ", and add the local-stt terminal command.";
        clear(button);
        button.classList.toggle("btn-done", S.installed);
        button.disabled = S.installed || S.installing;
        append(button, S.installed ? [icon("check"), "Installed"] : S.installing ? "Installing..." : "Install");
      }
      syncers.push(sync);
      sync();
      return h("div", { class: "srow" },
        h("div", { class: "srow-text" }, h("div", { class: "srow-title", text: "Install" }), desc),
        h("div", { class: "srow-control" }, button)
      );
    }

    // Light or Dark pins the window's look; System leaves it to the OS
    function applyAppearance() {
      var a = S.config && S.config.appearance;
      var doc = document.documentElement;
      if (a === "light" || a === "dark") doc.dataset.scheme = a;
      else delete doc.dataset.scheme;
    }

    // a tiny window drawn in one look, for the Appearance tiles
    function miniWindow(look) {
      return h("span", { class: "look-win look-" + look, "aria-hidden": "true" },
        h("span", { class: "look-bar" }, h("i"), h("i"), h("i")),
        h("span", { class: "look-body" },
          h("span", { class: "look-side" }),
          h("span", { class: "look-lines" }, h("i", { class: "look-accent" }), h("i"), h("i"))
        )
      );
    }

    function appearanceControl() {
      var system = S.platform === "windows" ? "Matches Windows" : "Matches macOS";
      var cards = [
        { value: "system", name: "System", note: system },
        { value: "light", name: "Light", note: "Always light" },
        { value: "dark", name: "Dark", note: "Always dark" }
      ];
      var group = h("div", { class: "themes looks", role: "radiogroup", "aria-label": "Appearance" });
      var current = function () { return (S.config && S.config.appearance) || "system"; };
      var buttons = cards.map(function (c) {
        var stage = h("div", { class: "theme-stage look-stage" },
          c.value === "system"
            ? h("span", { class: "look-split" }, miniWindow("light"), miniWindow("dark"))
            : miniWindow(c.value));
        var button = h("button", { class: "theme-card", type: "button", role: "radio" },
          stage,
          h("span", { class: "theme-name", text: c.name }),
          h("span", { class: "theme-note", text: c.note })
        );
        button.addEventListener("click", function () {
          if (current() !== c.value) patchConfig({ appearance: c.value });
        });
        group.appendChild(button);
        return button;
      });
      function sync() {
        buttons.forEach(function (button, i) {
          var on = current() === cards[i].value;
          button.setAttribute("aria-checked", on ? "true" : "false");
          button.tabIndex = on ? 0 : -1;
        });
      }
      group.addEventListener("keydown", function (event) {
        var at = cards.findIndex(function (c) { return c.value === current(); });
        var next = stepTarget(event, at, cards.length);
        if (next === -1) return;
        event.preventDefault();
        buttons[next].focus();
        patchConfig({ appearance: cards[next].value });
      });
      sync();
      return { el: group, sync: sync };
    }

    function themeControl() {
      var cards = [
        { value: "pill", name: "Pill", note: "Level bars" },
        { value: "waveform", name: "Waveform", note: "Last 2 seconds" },
        { value: "minimal", name: "Minimal", note: "Dot and ring" }
      ];
      var group = h("div", { class: "themes", role: "radiogroup", "aria-label": "Overlay theme" });
      var buttons = cards.map(function (c) {
        var stage = h("div", { class: "theme-stage" }, miniOverlay(c.value));
        var button = h("button", { class: "theme-card", type: "button", role: "radio" },
          stage,
          h("span", { class: "theme-name", text: c.name }),
          h("span", { class: "theme-note", text: c.note })
        );
        button.addEventListener("click", function () {
          if (S.config.theme !== c.value) patchConfig({ theme: c.value });
        });
        group.appendChild(button);
        return button;
      });
      function sync() {
        buttons.forEach(function (button, i) {
          var on = S.config && S.config.theme === cards[i].value;
          button.setAttribute("aria-checked", on ? "true" : "false");
          button.tabIndex = on ? 0 : -1;
          button.disabled = !!(S.config && S.config.show_overlay === false);
        });
      }
      group.addEventListener("keydown", function (event) {
        var current = cards.findIndex(function (c) { return c.value === S.config.theme; });
        var next = stepTarget(event, current, cards.length);
        if (next === -1) return;
        event.preventDefault();
        buttons[next].focus();
        patchConfig({ theme: cards[next].value });
      });
      sync();
      return { el: group, sync: sync };
    }

    function setMoving(on) {
      if (S.moving === on) return;
      S.moving = on;
      syncSettings();
      announce(on ? "The pill is on screen. Drag it where you like." : "Pill position saved.");
      Promise.resolve(invoke("move_overlay", { on: on })).catch(function (err) {
        S.moving = !on;
        syncSettings();
        toast(errText(err));
      });
    }

    function stopMoving() {
      setMoving(false);
    }

    function pillPositionControl() {
      var move = h("button", { class: "btn", type: "button", onclick: function () { setMoving(!S.moving); } });
      var reset = h("button", { class: "btn", type: "button", text: "Reset Position", onclick: function () {
        Promise.resolve(invoke("reset_overlay_position")).then(function () {
          toast("Position reset.");
          if (!S.moving) return null;
          // the app places only a hidden pill, so hide it and show it again
          return Promise.resolve(invoke("move_overlay", { on: false })).then(function () {
            return new Promise(function (done) { setTimeout(done, 200); });
          }).then(function () {
            if (S.moving) return invoke("move_overlay", { on: true });
          });
        }).catch(function (err) { toast(errText(err)); });
      } });
      function sync() { move.textContent = S.moving ? "Done" : "Move Pill"; }
      sync();
      return { el: h("div", { class: "btn-row" }, move, reset), sync: sync };
    }

    // tiny static drawing of each overlay theme, built from plain elements
    function miniOverlay(theme) {
      var capsule = h("div", { class: "mini mini-" + theme }, h("span", { class: "mini-dot" }));
      if (theme === "minimal") {
        capsule.insertBefore(h("span", { class: "mini-ring" }), capsule.firstChild);
        return capsule;
      }
      var heights = theme === "pill" ? [5, 8, 12, 15, 12, 8, 5] : [4, 6, 9, 5, 12, 15, 8, 5, 10, 13, 7, 5, 9, 14, 11, 6];
      var bars = h("span", { class: "mini-bars" });
      heights.forEach(function (px) {
        var bar = h("i");
        bar.style.height = px + "px";
        bars.appendChild(bar);
      });
      capsule.appendChild(h("span", { class: "mini-label" }));
      capsule.appendChild(bars);
      return capsule;
    }

    // ----- Words: "heard" to "write" pairs and a vocabulary list, both kept by the app -----

    function savedPairs() {
      var rows = cfg().word_replacements;
      return Array.isArray(rows) ? rows.map(function (r) { return { from: String(r && r.from || ""), to: String(r && r.to || ""), armed: true }; }) : [];
    }

    // an empty Write side is a delete rule: kept once saved or chosen (typed and cleared, or Enter), so a half-typed row never drops words
    function pairsToSave(rows) {
      return rows.filter(function (r) { return r.from.trim() !== "" && (r.armed || r.to !== ""); }).map(function (r) { return { from: r.from.trim(), to: r.to }; });
    }

    function writeHint(row) {
      return row.armed ? "Removes these words" : "Leave empty, press Enter to remove";
    }

    function replacementsControl() {
      var draft = savedPairs();
      var list = h("ul", { class: "pairs", "aria-label": "Replacements" });
      var add = h("button", { class: "btn", type: "button", text: "Add Replacement", "data-focus": "add", onclick: function () {
        draft.push({ from: "", to: "", armed: false });
        build("from-" + (draft.length - 1));
      } });
      var full = h("span", { class: "words-full", hidden: true, text: "That is the most you can keep (" + WORDS_MAX + ")." });
      var wrap = h("div", { class: "words-edit" }, list, h("div", { class: "words-foot" }, add, full));

      function unsaved() {
        return JSON.stringify(pairsToSave(draft)) !== JSON.stringify(pairsToSave(savedPairs()));
      }

      function save() {
        patchConfig({ word_replacements: pairsToSave(draft) });
      }

      function field(i, key, placeholder, label) {
        var row = draft[i];
        var input = h("input", { class: "ob-input pair-input", type: "text", maxlength: String(WORD_CHARS), placeholder: placeholder, autocomplete: "off", spellcheck: "false",
          "aria-label": label + ", replacement " + (i + 1), "data-focus": key + "-" + i, value: row[key] });
        input.addEventListener("change", function () {
          // the heard side is trimmed like the app does; the written side keeps its spaces
          var value = key === "from" ? input.value.trim() : input.value;
          input.value = value;
          row[key] = value;
          if (unsaved()) save();
        });
        // typing then clearing Write is a choice; tabbing or clicking past it is not
        if (key === "to") {
          input.addEventListener("input", function () {
            row.armed = true;
            input.placeholder = writeHint(row);
          });
          // typed-and-cleared fires no change event, so save a chosen delete rule on the way out
          input.addEventListener("blur", function () {
            if (row.armed && draft.indexOf(row) !== -1 && unsaved()) save();
          });
        }
        input.addEventListener("keydown", function (event) {
          if (event.key !== "Enter") return;
          row[key] = key === "from" ? input.value.trim() : input.value;
          input.value = row[key];
          row.armed = true;
          var write = wrap.querySelector('[data-focus="to-' + i + '"]');
          if (write) write.placeholder = writeHint(row);
          if (unsaved()) save();
          input.blur();
        });
        return input;
      }

      function build(focusKey) {
        clear(list);
        draft.forEach(function (row, i) {
          var remove = h("button", { class: "icon-btn", type: "button", "data-focus": "rm-" + i,
            "aria-label": "Remove replacement " + (i + 1) + (row.from ? ": " + row.from : ""), onclick: function () {
              draft.splice(i, 1);
              build(draft.length ? "rm-" + Math.min(i, draft.length - 1) : "add");
              if (unsaved()) save();
            } }, icon("trash"));
          list.appendChild(h("li", { class: "pair" }, field(i, "from", "Heard", "Heard"), h("span", { class: "pair-arrow", "aria-hidden": "true" }, icon("chevron")), field(i, "to", writeHint(row), "Write instead"), remove));
        });
        add.disabled = draft.length >= WORDS_MAX;
        full.hidden = draft.length < WORDS_MAX;
        var back = focusKey ? findFocus(wrap, focusKey) : null;
        if (back) back.focus();
      }

      // another change to the saved list (a refused save, say) wins over the rows on screen
      function sync() {
        if (!unsaved()) return;
        draft = savedPairs();
        var active = document.activeElement;
        build(wrap.contains(active) && active.dataset ? active.dataset.focus : "");
      }

      build("");
      return { el: wrap, sync: sync };
    }

    function vocabularyControl() {
      var box = h("textarea", { class: "ob-box words-box", rows: "5", placeholder: "One word or phrase per line", autocomplete: "off", spellcheck: "false", "aria-label": "Vocabulary, one word or phrase per line" });
      var error = h("div", { class: "field-error", role: "alert", hidden: true });

      function saved() {
        var words = cfg().vocabulary;
        return Array.isArray(words) ? words.filter(function (w) { return typeof w === "string"; }) : [];
      }

      function typed() {
        return box.value.split(/\r?\n/).map(function (line) { return line.trim(); }).filter(function (line) { return line !== ""; });
      }

      box.addEventListener("change", function () {
        var words = typed();
        var tooLong = words.some(function (w) { return Array.from(w).length > WORD_CHARS; });
        if (words.length > WORDS_MAX || tooLong) {
          error.textContent = words.length > WORDS_MAX ? "Keep it to " + WORDS_MAX + " lines." : "Each line can be up to " + WORD_CHARS + " characters.";
          error.hidden = false;
          return;
        }
        error.hidden = true;
        box.value = words.join("\n");
        if (JSON.stringify(words) !== JSON.stringify(saved())) patchConfig({ vocabulary: words });
      });

      function sync() {
        if (document.activeElement !== box && error.hidden) box.value = saved().join("\n");
      }

      sync();
      return { el: h("div", { class: "words-edit" }, box, error), sync: sync };
    }

    // ----- Learned from your fixes: rows the app adds after you fix a misheard word; Forget removes one for good -----

    var learnedRefresh = null; // set while Settings shows the list, so a words-learned event repaints it

    function learnedControl() {
      var rows = null; // null until the app answers, so an empty list never flashes before the real one
      var list = h("ul", { class: "pairs", "aria-label": "Learned from your fixes" });
      // focusable so Forget on the last row leaves focus here, read out, instead of on the page
      var empty = h("div", { class: "learned-empty", tabindex: "-1", "data-focus": "learned-empty", hidden: true });
      var wrap = h("div", { class: "words-edit" }, empty, list);

      function take(got) {
        rows = Array.isArray(got) ? got.filter(function (r) { return r && typeof r.from === "string" && typeof r.to === "string"; }) : [];
      }

      function paint(focusKey) {
        clear(list);
        if (rows === null) {
          list.hidden = true;
          return;
        }
        rows.forEach(function (row, i) {
          var forget = h("button", { class: "icon-btn", type: "button", "data-focus": "forget-" + i,
            "aria-label": "Forget " + row.from + " written as " + row.to, onclick: function () { forgetRow(row, i); } }, icon("trash"));
          list.appendChild(h("li", { class: "learned-row" }, h("span", { class: "learned-word", text: row.from }), h("span", { class: "pair-arrow", "aria-hidden": "true" }, icon("chevron")), h("span", { class: "learned-word", text: row.to }), forget));
        });
        list.hidden = rows.length === 0;
        empty.textContent = "Nothing learned yet.";
        empty.hidden = rows.length > 0;
        var back = focusKey ? findFocus(wrap, focusKey) : null;
        if (back) back.focus();
      }

      function load() {
        return Promise.resolve(invoke("learned_words")).then(function (got) {
          take(got);
          paint("");
        }).catch(function (err) {
          // a failed read says so; it never shows as an empty list
          rows = null;
          paint("");
          empty.textContent = "Couldn't load what was learned: " + errText(err);
          empty.hidden = false;
        });
      }

      function forgetRow(row, i) {
        Promise.resolve(invoke("forget_learned_word", { from: row.from, to: row.to })).then(function (got) {
          take(got);
          paint(rows.length ? "forget-" + Math.min(i, rows.length - 1) : "learned-empty");
        }).catch(function (err) { toast("Couldn't forget: " + errText(err)); });
      }

      learnedRefresh = load;
      load();
      return wrap;
    }

    function replacementsCard() {
      function stacked(title, description, control) {
        return h("div", { class: "srow srow-stack" }, h("div", { class: "srow-text" }, h("div", { class: "srow-title", text: title }), h("div", { class: "srow-desc", text: description })), control);
      }
      return card([
        stacked("Replacements", "When you say the words on the left, local-stt writes the words on the right. Stays on " + thisDevice() + ".", addSync(replacementsControl())),
        stacked("Vocabulary", "Names and terms to spell right, one per line. It guides the speech model but can't promise a spelling. Use a replacement for a word that still comes out wrong.", addSync(vocabularyControl())),
        settingRow("Learn from my fixes", "After a paste, local-stt reads that text box for a minute and a half and learns names and words you fix that it misheard. English output only; never password fields or common terminal apps. Off deletes what it learned.", addSync(toggle({
          label: "Learn from my fixes",
          value: function () { return cfg().learn_from_fixes !== false; },
          onChange: function (v) { patchConfig({ learn_from_fixes: v }); }
        }))),
        stacked("Learned from your fixes", "Used after your replacements. Forget one that's wrong and it won't be learned again.", learnedControl())
      ]);
    }

    function buildSettings() {
      clear(settingsPanel);
      syncers = [];
      if (!S.loaded) return;
      sink = syncers;
      var micOptions = function () {
        return [{ value: "", label: "System default" }].concat(S.inputs.map(function (name) { return { value: name, label: name }; }));
      };

      var freeKey = hotkeyControl("toggle");
      syncers.push(freeKey.sync);

      var dictation = card([
        pushRow(),
        settingRow("Hands-free", "Press once to start listening, again to stop. Adding the extra key while holding push to talk switches to hands-free.", freeKey.el),
        editRow(),
        settingRow("Double-tap to keep listening", "Tap push to talk twice quickly to keep listening without holding. Tap it once more to stop.", addSync(toggle({
          label: "Double-tap to keep listening",
          value: function () { return cfg().double_tap_hands_free === true; },
          onChange: function (v) { patchConfig({ double_tap_hands_free: v }); }
        }))),
        outputLanguageRow(),
        spokenLanguageRow()
      ]);

      var outputCard = card([
        pasteRow(),
        smartFormatRow(),
        settingRow("Spoken commands", "Say \"new line\", \"new paragraph\" or \"scratch that\" while you dictate. English output only; notes are never edited.", addSync(toggle({
          label: "Spoken commands",
          value: function () { return cfg().spoken_commands !== false; },
          onChange: function (v) { patchConfig({ spoken_commands: v }); }
        }))),
        settingRow("Say \"press enter\" to send", "End with \"press enter\" or \"send it\" to paste and then press Return once. English output only.", addSync(toggle({
          label: "Say \"press enter\" to send",
          value: function () { return cfg().press_enter_to_send === true; },
          disabled: function () { return !cfg().paste; },
          onChange: function (v) { patchConfig({ press_enter_to_send: v }); }
        }))),
        settingRow("Restore clipboard", "Put back what you had copied before, after pasting.", addSync(toggle({
          label: "Restore clipboard",
          value: function () { return cfg().restore_clipboard; },
          disabled: function () { return !cfg().paste; },
          onChange: function (v) { patchConfig({ restore_clipboard: v }); }
        }))),
        settingRow("Microphone", null, addSync(select({
          label: "Microphone", options: micOptions,
          value: function () { return cfg().microphone || ""; },
          onChange: function (v) { patchConfig({ microphone: v === "" ? null : v }); }
        }))),
        settingRow("Use the built-in microphone", function () {
          if (cfg().microphone) return "Applies only when Microphone is System default.";
          return "Records from this computer's own microphone, not a Bluetooth headset, whose call mode sounds worse.";
        }, addSync(toggle({
          label: "Use the built-in microphone",
          value: function () { return cfg().builtin_microphone === true; },
          disabled: function () { return !!cfg().microphone; },
          onChange: function (v) { patchConfig({ builtin_microphone: v }); }
        }))),
        settingRow("Sounds", "A short tone when the microphone starts listening, and one when it stops.", addSync(toggle({
          label: "Sounds",
          value: function () { return cfg().sounds; },
          onChange: function (v) { patchConfig({ sounds: v }); }
        })))
      ]);

      var themes = themeControl();
      syncers.push(themes.sync);
      var looks = appearanceControl();
      syncers.push(looks.sync);
      var appearanceCard = card([h("div", { class: "srow srow-stack" }, looks.el)]);
      var overlayCard = card([
        settingRow("Show overlay", "A small indicator while you dictate.", addSync(toggle({
          label: "Show overlay",
          value: function () { return cfg().show_overlay; },
          onChange: function (v) { patchConfig({ show_overlay: v }); }
        }))),
        settingRow("Live transcription", function () {
          if (cfg().show_overlay === false) return "Needs the overlay. Turn on Show overlay to use it.";
          if (S.livePaused && cfg().live_transcription) return "Paused: this computer is too slow for live text without delaying the paste. It comes back on its own once dictation runs faster.";
          return "Shows your words above the pill while you speak.";
        }, addSync(toggle({
          label: "Live transcription",
          value: function () { return cfg().live_transcription; },
          disabled: function () { return cfg().show_overlay === false; },
          onChange: function (v) { patchConfig({ live_transcription: v }); }
        }))),
        h("div", { class: "srow srow-stack" }, h("div", { class: "srow-title", text: "Theme" }), themes.el),
        settingRow("Pill position", "Show the pill, then drag it where you like. It snaps to the corners.", addSync(pillPositionControl()))
      ]);

      var general = card([
        S.platform === "macos" && S.accessibility !== null ? settingRow("Accessibility", accessDescription, addSync(accessControl())) : null,
        S.platform === "macos" && S.fnKeyConflict !== null ? settingRow("Fn key", fnKeyDescription, addSync(fnKeyControl())) : null,
        saveHistoryRow(),
        keepRow("history"),
        installRow(),
        startAtLoginRow(),
        settingRow("Your name", "Used for greetings. Stays on " + thisDevice() + ".", addSync(nameControl())),
        settingRow("Learn my voice", "Lets notes tell you apart from people in the room. A voice fingerprint, never audio, stays on this computer. Off deletes it.", addSync(toggle({
          label: "Learn my voice",
          value: function () { return cfg().learn_my_voice !== false; },
          onChange: function (v) { patchConfig({ learn_my_voice: v }); }
        }))),
        settingRow("Run Setup Again", "Walks through setup again. Your settings stay as they are.", h("button", { class: "btn", type: "button", text: "Run Setup Again", onclick: openOnboarding })),
        settingRow("Updates", "local-stt " + dash(S.version), addSync(checkControl())),
        settingRow("Check automatically", "Looks for a new version once a day. Only the request is sent.", addSync(toggle({
          label: "Check automatically",
          value: function () { return cfg().check_updates; },
          onChange: function (v) { patchConfig({ check_updates: v }); }
        })))
      ]);

      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Appearance" }));
      settingsPanel.appendChild(appearanceCard);
      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Dictation" }));
      settingsPanel.appendChild(dictation);
      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Output" }));
      settingsPanel.appendChild(outputCard);
      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Words" }));
      settingsPanel.appendChild(replacementsCard());
      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Overlay" }));
      settingsPanel.appendChild(overlayCard);
      var troubleRows = [
        settingRow("Troubleshooting log", "Keeps app events like starts, errors and timings on this computer. Never your words, audio or key presses. Off deletes it.", addSync(toggle({
          label: "Troubleshooting log",
          value: function () { return cfg().diagnostic_log !== false; },
          onChange: function (v) { patchConfig({ diagnostic_log: v }); }
        }))),
        settingRow("Diagnostic report", "Saves a text file with app, system and settings details and the log, to share when something goes wrong. Read it before you share it.", addSync(reportControl())),
        settingRow("Reinstall", "Fixes a broken install: installs local-stt again, resets its permissions and opens setup to allow them, keeping your settings and history unless you choose otherwise.", addSync(reinstallControl()))
      ];
      // Mac always uses its GPU; on Windows a bad graphics driver can crash, so there is a way out.
      if (S.platform === "windows") {
        troubleRows.splice(1, 0, settingRow("Use the graphics chip", "Runs speech on the GPU when this PC has one, which is much faster. Turn off if dictation crashes or types nonsense. Applies after local-stt restarts.", addSync(toggle({
          label: "Use the graphics chip",
          value: function () { return cfg().use_gpu !== false; },
          onChange: function (v) {
            patchConfig({ use_gpu: v });
            toast("Restart local-stt to apply this.");
          }
        }))));
      }
      var troubleshooting = card(troubleRows);

      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Notes" }));
      settingsPanel.appendChild(card([settingRow("Detect calls", "When Zoom, Teams, Slack, Webex, FaceTime or a Google Meet tab starts using your microphone, a small prompt offers to take a note.", addSync(toggle({
        label: "Detect calls",
        value: function () { return cfg().detect_calls !== false; },
        onChange: function (v) { patchConfig({ detect_calls: v }); }
      }))), settingRow("Echo cancellation", "Takes the call's sound out of your microphone when you use speakers. Turn off if your own words go missing from notes.", addSync(toggle({
        label: "Echo cancellation",
        value: function () { return cfg().echo_cancellation !== false; },
        onChange: function (v) { patchConfig({ echo_cancellation: v }); }
      }))), settingRow("Read Zoom's speaking border", "In gallery view Zoom marks whoever is talking only with a green border. With this on, local-stt checks a thin strip around each video tile once a second to name the talker. It needs Screen Recording; the pixels are checked in memory and never saved.", addSync(toggle({
        label: "Read Zoom's speaking border",
        value: function () { return cfg().speaking_border === true; },
        onChange: function (v) {
          patchConfig({ speaking_border: v });
          if (v) Promise.resolve(invoke("request_screen_access")).then(function (ok) {
            if (ok === false) toast("Allow local-stt under Screen & System Audio Recording, then start the next note.");
          }).catch(function () {});
        }
      }))), keepRow("notes")]));
      settingsPanel.appendChild(h("h3", { class: "group-title", text: "General" }));
      settingsPanel.appendChild(general);
      settingsPanel.appendChild(h("h3", { class: "group-title", text: "Troubleshooting" }));
      settingsPanel.appendChild(troubleshooting);
      settingsPanel.appendChild(h("p", { class: "footnote", text: "local-stt " + dash(S.version) + ". Audio is processed on this computer and is never uploaded." }));
      syncSettings();
    }

    // ---------- Insights ----------

    var WEEKDAYS = { Mon: "Monday", Tue: "Tuesday", Wed: "Wednesday", Thu: "Thursday", Fri: "Friday", Sat: "Saturday", Sun: "Sunday" };
    var DAY_STATES = {
      active: { say: "active", icon: "check" },
      frozen: { say: "covered by a freeze", icon: "freeze" },
      missed: { say: "missed", icon: "minus" },
      today: { say: "today", icon: null },
      upcoming: { say: "still to come", icon: null },
      rest: { say: "rest day", icon: "minus" },
      bonus: { say: "bonus", icon: "plus" }
    };
    var MIX = [
      { key: "noun", label: "Nouns", cls: "mix-noun" },
      { key: "verb", label: "Verbs", cls: "mix-verb" },
      { key: "adjective", label: "Adjectives", cls: "mix-adj" },
      { key: "adverb", label: "Adverbs", cls: "mix-adv" }
    ];
    var insightsPanel = panels.insights;

    function isNum(v) {
      return typeof v === "number" && isFinite(v);
    }

    function num(v) {
      return isNum(v) ? v.toLocaleString("en-US") : "-";
    }

    function percent(v) {
      return isNum(v) ? Math.round(v * 100) + "%" : "-";
    }

    // minutes read better as hours once they pass 60
    function duration(minutes) {
      if (!isNum(minutes)) return "-";
      if (minutes < 60) return num(Math.round(minutes)) + " min";
      return (Math.round(minutes / 6) / 10).toLocaleString("en-US") + " hours";
    }

    function shortDate(iso) {
      var m = typeof iso === "string" ? iso.match(/^(\d{4})-(\d{2})-(\d{2})$/) : null;
      if (!m) return "-";
      return new Date(+m[1], +m[2] - 1, +m[3]).toLocaleDateString("en-US", { day: "numeric", month: "short", year: "numeric" });
    }

    function stat(value, label) {
      return h("div", { class: "stat" }, h("div", { class: "stat-value", text: value }), h("div", { class: "stat-label", text: label }));
    }

    function insightsTitle(text) {
      return h("h3", { class: "group-title", text: text });
    }

    function weekRow(week) {
      var row = h("div", { class: "week" });
      for (var i = 0; i < 7; i++) {
        var day = Array.isArray(week) && week[i] ? week[i] : {};
        var info = DAY_STATES[day.state] || null;
        var name = WEEKDAYS[day.weekday] || dash(day.weekday);
        var dot = h("span", { class: "week-dot" }, info && info.icon ? icon(info.icon) : null);
        row.appendChild(h("div", { class: "week-cell state-" + (info ? day.state : "unknown"), role: "img", "aria-label": name + ", " + (info ? info.say : "no data") },
          h("span", { class: "week-name", "aria-hidden": "true", text: dash(day.weekday) }), dot));
      }
      return row;
    }

    // stays open across Insights refreshes until closed
    var freezeHelpOpen = false;

    // the rules as streak.rs applies them; freezes come from all-time active workdays, not the current streak
    var FREEZE_RULES = [
      "A freeze covers a missed workday, so your streak keeps going. It's used for you automatically.",
      "An active workday is a Monday to Friday with at least one dictation.",
      "You start with 5 freezes. Every 10 active workdays earns one more, up to 10.",
      "Weekends never count and never break a streak.",
      "If you miss more workdays than you have freezes, the streak restarts and you keep your freezes."
    ];

    function nextFreezeText(s) {
      if (isNum(s.nextFreezeIn)) return "+1 freeze after " + num(s.nextFreezeIn) + " more active " + (s.nextFreezeIn === 1 ? "workday" : "workdays");
      if (isNum(s.freezes) && s.freezes === s.freezeCap) return "Freezes are full: " + num(s.freezeCap) + " is the most you can hold";
      return null;
    }

    function freezesStat(s) {
      var help = h("div", { class: "freeze-help", id: "freeze-help" },
        h("div", { class: "freeze-help-title", text: "How freezes work" }),
        h("ul", {}, FREEZE_RULES.map(function (rule) { return h("li", { text: rule }); })));
      help.hidden = !freezeHelpOpen;
      var btn = h("button", { class: "icon-btn info-btn", type: "button", "aria-label": "How freezes work", "aria-controls": "freeze-help", "aria-expanded": String(freezeHelpOpen), onclick: function () {
        freezeHelpOpen = !freezeHelpOpen;
        help.hidden = !freezeHelpOpen;
        btn.setAttribute("aria-expanded", String(freezeHelpOpen));
      } }, icon("info"));
      var cell = h("div", { class: "stat" },
        h("div", { class: "stat-value", text: num(s.freezes) + " of " + num(s.freezeCap) }),
        h("div", { class: "stat-label stat-label-info" }, h("span", { text: "Freezes" }), btn));
      return { cell: cell, help: help };
    }

    function streakCard(v) {
      var s = v.streak || {};
      var text = nextFreezeText(s);
      var next = text ? h("div", { class: "ins-line", text: text }) : null;
      var freezes = freezesStat(s);
      return h("div", { class: "card ins-card" },
        h("div", { class: "streak-hero" },
          h("span", { class: "streak-num", text: num(s.current) }),
          h("span", { class: "streak-unit", text: "workdays" })),
        h("div", { class: "stats" },
          stat(num(s.longest), "Longest streak"),
          freezes.cell),
        next,
        freezes.help,
        weekRow(v.week));
    }

    function hoursChart(hours) {
      var values = Array.isArray(hours) && hours.length === 24 ? hours : null;
      var peak = 0;
      if (values) values.forEach(function (n) { if (isNum(n) && n > peak) peak = n; });
      var bars = h("div", { class: "hours", role: "img", "aria-label": values && peak > 0 ? "Words by hour of the day. Busiest hour: " + values.indexOf(peak) + ":00." : "Words by hour of the day. No data yet." });
      for (var i = 0; i < 24; i++) {
        var bar = h("i", { class: "hour" });
        var n = values ? values[i] : null;
        // a 2 px floor keeps an empty hour visible as a baseline
        bar.style.height = (isNum(n) && peak > 0 ? Math.max(2, Math.round(n / peak * 64)) : 2) + "px";
        bars.appendChild(bar);
      }
      var axis = h("div", { class: "hours-axis", "aria-hidden": "true" });
      ["0:00", "6:00", "12:00", "18:00", "23:00"].forEach(function (t) { axis.appendChild(h("span", { text: t })); });
      return h("div", { class: "card ins-card" }, bars, axis);
    }

    var MONTH_NAMES = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

    // "2026-12" -> 11, the month's index; -1 when unreadable
    function monthIndex(ym) {
      var m = typeof ym === "string" ? ym.match(/^\d{4}-(\d{2})$/) : null;
      return m ? +m[1] - 1 : -1;
    }

    // a change needs both months measured and a last month with words
    function changeText(now, before) {
      if (!isNum(now) || !isNum(before) || before === 0) return "-";
      var pct = Math.round((now - before) / before * 100);
      return (pct > 0 ? "+" : "") + pct + "%";
    }

    function monthCard(m) {
      m = m || {};
      var i = monthIndex(m.month);
      var last = i < 0 ? "last month" : MONTH_NAMES[(i + 11) % 12];
      var best = m.bestDay ? shortDate(m.bestDay).replace(/, \d{4}$/, "") : "-";
      var line = "Spoke at " + (isNum(m.wpm) ? num(m.wpm) + " wpm" : "-") + ", saved " + duration(m.minutesSaved) + " against typing, over " + num(m.dictations) + " dictations";
      return h("div", { class: "card ins-card" },
        h("div", { class: "stats stats-4" },
          stat(num(m.words), "Words"),
          stat(num(m.activeDays), "Active days"),
          stat(best, isNum(m.bestDayWords) ? "Best day, " + num(m.bestDayWords) + " words" : "Best day"),
          stat(changeText(m.words, m.wordsLastMonth), "vs " + last)),
        h("div", { class: "ins-line", text: line }));
    }

    // one bar per month, January first; a month before Insights began shows as a dashed baseline
    function yearStrip(months) {
      var list = Array.isArray(months) && months.length === 12 ? months : [];
      var peak = 0;
      list.forEach(function (n) { if (isNum(n) && n > peak) peak = n; });
      var best = peak > 0 ? list.indexOf(peak) : -1;
      var bars = h("div", { class: "hours ymonths", role: "img", "aria-label": "Words by month." + (best >= 0 ? " Busiest month: " + MONTH_NAMES[best] + ", " + num(peak) + " words." : " No data yet.") });
      for (var i = 0; i < 12; i++) {
        var n = list[i];
        var bar = h("i", { class: "hour" + (isNum(n) ? "" : " ymonth-none"), title: MONTH_NAMES[i] + ": " + (isNum(n) ? num(n) + " words" : "-") });
        bar.style.height = (isNum(n) && peak > 0 ? Math.max(2, Math.round(n / peak * 64)) : 2) + "px";
        bars.appendChild(bar);
      }
      var axis = h("div", { class: "hours-axis ymonths-axis", "aria-hidden": "true" });
      MONTH_NAMES.forEach(function (name) { axis.appendChild(h("span", { text: name.charAt(0) })); });
      return h("div", {}, bars, axis);
    }

    function yearCard(y, typingWpm, appsOn) {
      var mi = monthIndex(y.bestMonth);
      var best = y.bestDay ? shortDate(y.bestDay).replace(/, \d{4}$/, "") : "-";
      var streak = isNum(y.longestStreak) ? num(y.longestStreak) + (y.longestStreak === 1 ? " workday" : " workdays") : "-";
      var cells = [
        stat(mi < 0 ? "-" : MONTH_NAMES[mi], isNum(y.bestMonthWords) ? "Best month, " + num(y.bestMonthWords) + " words" : "Best month"),
        stat(best, isNum(y.bestDayWords) ? "Best day, " + num(y.bestDayWords) + " words" : "Best day"),
        stat(duration(y.minutesSaved), "Time saved")
      ];
      if (appsOn) cells.push(stat(typeof y.topApp === "string" && y.topApp ? y.topApp : "-", "Top app, all time"));
      return h("div", { class: "card ins-card year-card" },
        h("div", { class: "stats stats-4" },
          stat(num(y.words), "Words"),
          stat(num(y.dictations), "Dictations"),
          stat(num(y.activeDays), "Active days"),
          stat(streak, "Longest streak")),
        h("div", { class: "stats " + (appsOn ? "stats-4" : "stats-3") }, cells),
        yearStrip(y.months),
        h("div", { class: "ins-line", text: "Time saved is estimated against typing at " + num(typingWpm) + " words a minute" }));
    }

    // GitHub-style squares: one column per week, Monday on top; shade is the day's share of the busiest day
    function calendarCard(days) {
      var list = Array.isArray(days) ? days : [];
      var peak = 0;
      var active = 0;
      list.forEach(function (d) {
        if (d && isNum(d.words) && d.words > 0) { active++; if (d.words > peak) peak = d.words; }
      });
      var grid = h("div", { class: "cal", role: "img", "aria-label": "Words per day over the last " + Math.ceil(list.length / 7) + " weeks. " + num(active) + " active days" + (peak > 0 ? ", busiest day " + num(peak) + " words." : ".") });
      list.forEach(function (d) {
        var words = d ? d.words : null;
        var level = !isNum(words) ? "none" : words === 0 || peak === 0 ? "0" : String(Math.min(4, Math.ceil(words / peak * 4)));
        grid.appendChild(h("i", { class: "cal-day cal-" + level, title: shortDate(d && d.date) + ": " + (isNum(words) ? num(words) + " words" : "-") }));
      });
      var key = h("div", { class: "cal-key", "aria-hidden": "true" }, h("span", { text: "Less" }));
      ["0", "1", "2", "3", "4"].forEach(function (l) { key.appendChild(h("i", { class: "cal-day cal-" + l })); });
      key.appendChild(h("span", { text: "More" }));
      return h("div", { class: "card ins-card" }, grid, key);
    }

    function wordList(title, items) {
      var list = h("ol", { class: "wlist" });
      var rows = Array.isArray(items) ? items : [];
      rows.forEach(function (item) {
        list.appendChild(h("li", {}, h("span", { class: "wlist-word", text: dash(item && item.word) }), h("span", { class: "wlist-count", text: num(item && item.count) })));
      });
      if (rows.length === 0) list.appendChild(h("li", {}, h("span", { class: "wlist-word", text: "-" })));
      return h("div", { class: "wcol" }, h("div", { class: "wcol-title", text: title }), list);
    }

    function mixBar(mix) {
      var bar = h("div", { class: "mix", role: "img" });
      var legend = h("ul", { class: "mix-legend" });
      var spoken = [];
      MIX.forEach(function (part) {
        var value = mix ? mix[part.key] : null;
        if (isNum(value) && value > 0) {
          var seg = h("i", { class: "mix-seg " + part.cls });
          seg.style.width = value * 100 + "%";
          bar.appendChild(seg);
        }
        spoken.push(part.label + " " + percent(value));
        legend.appendChild(h("li", {}, h("span", { class: "mix-dot " + part.cls, "aria-hidden": "true" }), part.label + " " + percent(value)));
      });
      bar.setAttribute("aria-label", "Part of speech mix. " + spoken.join(", "));
      return h("div", { class: "mixwrap" }, bar, legend);
    }

    function wordsCard(w) {
      return h("div", { class: "card ins-card" },
        h("div", { class: "wcols" }, wordList("Top nouns", w.nouns), wordList("Top verbs", w.verbs), wordList("Top words", w.top)),
        mixBar(w.mix));
    }

    function appsCard(apps) {
      var list = h("ol", { class: "wlist apps-list" });
      apps.forEach(function (a) {
        list.appendChild(h("li", {},
          h("span", { class: "wlist-word", text: dash(a && a.name) }),
          h("span", { class: "wlist-count", text: num(a && a.words) + " words" })));
      });
      if (apps.length === 0) list.appendChild(h("li", {}, h("span", { class: "wlist-word", text: "-" })));
      return h("div", { class: "card ins-card" }, list);
    }

    function milestonesCard(list) {
      var card = h("div", { class: "card" });
      (Array.isArray(list) ? list : []).forEach(function (m) {
        card.appendChild(h("div", { class: "srow ins-row" },
          h("div", { class: "srow-title", text: num(m && m.words) + " words" }),
          h("div", { class: "ins-date", text: shortDate(m && m.reachedOn) })));
      });
      return card;
    }

    function askResetInsights() {
      askConfirm({
        title: "Reset Insights?",
        body: "Your streak, freezes, word and app counts and milestones will be removed from " + thisDevice() + ". This can't be undone.",
        confirm: "Reset",
        danger: true,
        onConfirm: function () {
          Promise.resolve(invoke("reset_insights")).then(loadInsights).catch(function (err) { toast("Couldn't reset: " + errText(err)); });
        }
      });
    }

    function insightsFooter() {
      var sw = toggle({
        label: "Word insights",
        value: function () { return !(S.config && S.config.word_insights === false); },
        onChange: function (v) { patchConfig({ word_insights: v }).then(loadInsights); }
      });
      sw.el.id = "ins-words-sw";
      var apps = toggle({
        label: "App insights",
        value: function () { return !(S.config && S.config.app_insights === false); },
        onChange: function (v) { patchConfig({ app_insights: v }).then(loadInsights); }
      });
      apps.el.id = "ins-apps-sw";
      S.insightsSync = function () { sw.sync(); apps.sync(); };
      return h("div", { class: "card" },
        h("div", { class: "ins-privacy", text: "Everything here stays on " + thisDevice() + "." }),
        settingRow("Word insights", "Counts the words you use most. Off deletes the counts.", sw.el),
        settingRow("App insights", "Counts words per app you dictate into, by app name only. Off deletes the counts.", apps.el),
        settingRow("Reset Insights", "Removes your streak, freezes, word and app counts and milestones.",
          h("button", { class: "btn btn-danger", id: "ins-reset", type: "button", text: "Reset Insights...", onclick: askResetInsights })));
    }

    function renderInsights() {
      var v = S.insights;
      var focusId = insightsPanel.contains(document.activeElement) ? document.activeElement.id : "";
      var top = scroller.scrollTop;
      clear(insightsPanel);
      if (!v) {
        if (S.insightsError) {
          insightsPanel.appendChild(emptyState("Couldn't load", S.insightsError, h("button", { class: "btn", type: "button", text: "Try Again", onclick: loadInsights })));
        }
        return;
      }
      if (v.empty === true) {
        insightsPanel.appendChild(emptyState("No insights yet", "Dictate once to start your first streak."));
      } else {
        var t = v.totals || {};
        var sp = v.speed || {};
        if (v.year && typeof v.year === "object") {
          insightsPanel.appendChild(insightsTitle("Your " + (isNum(v.year.year) ? v.year.year : "year") + " in words"));
          insightsPanel.appendChild(yearCard(v.year, sp.typingWpm, Array.isArray(v.apps)));
        }
        insightsPanel.appendChild(insightsTitle("Workday streak"));
        insightsPanel.appendChild(streakCard(v));
        insightsPanel.appendChild(insightsTitle("Words"));
        insightsPanel.appendChild(h("div", { class: "card ins-card" }, h("div", { class: "stats stats-4" },
          stat(num(t.wordsToday), "Today"), stat(num(t.wordsWeek), "This week"), stat(num(t.wordsAll), "All time"), stat(num(t.dictationsAll), "Dictations"))));
        var mi = monthIndex(v.month && v.month.month);
        insightsPanel.appendChild(insightsTitle(mi < 0 ? "This month" : MONTH_NAMES[mi] + " so far"));
        insightsPanel.appendChild(monthCard(v.month));
        insightsPanel.appendChild(insightsTitle("Every day"));
        insightsPanel.appendChild(calendarCard(v.calendar));
        insightsPanel.appendChild(insightsTitle("Speed and time saved"));
        insightsPanel.appendChild(h("div", { class: "card ins-card" },
          h("div", { class: "stats stats-3" },
            stat(isNum(sp.wpm) ? num(sp.wpm) + " wpm" : "-", "Speaking speed"),
            stat(duration(sp.minutesSavedWeek), "Time saved this week"),
            stat(duration(sp.minutesSavedAll), "Time saved all time")),
          h("div", { class: "ins-line", text: "Estimated against typing at " + num(sp.typingWpm) + " words a minute" })));
        insightsPanel.appendChild(insightsTitle("When you dictate"));
        insightsPanel.appendChild(hoursChart(v.hours));
        if (v.words) {
          insightsPanel.appendChild(insightsTitle("Your words"));
          insightsPanel.appendChild(wordsCard(v.words));
          insightsPanel.appendChild(h("p", { class: "footnote", text: "Approximate, English only" }));
        }
        if (Array.isArray(v.apps)) {
          insightsPanel.appendChild(insightsTitle("Where you dictate"));
          insightsPanel.appendChild(appsCard(v.apps));
        }
        insightsPanel.appendChild(insightsTitle("Milestones"));
        insightsPanel.appendChild(milestonesCard(v.milestones));
      }
      insightsPanel.appendChild(h("div", { class: "ins-gap" }));
      insightsPanel.appendChild(insightsFooter());
      scroller.scrollTop = top;
      var back = focusId ? document.getElementById(focusId) : null;
      if (back) back.focus();
    }

    function loadInsights() {
      var seq = ++S.insightsSeq;
      return Promise.resolve(invoke("get_insights")).then(function (view) {
        if (seq !== S.insightsSeq) return;
        S.insights = view && typeof view === "object" ? view : null;
        S.insightsError = S.insights ? "" : "No insights came back.";
        renderInsights();
      }).catch(function (err) {
        if (seq !== S.insightsSeq) return;
        if (!S.insights) {
          S.insightsError = errText(err);
          renderInsights();
        } else {
          toast(errText(err));
        }
      });
    }

    // ---------- Onboarding ----------

    var OB_STEPS = 6;
    var OB_PERMS = 5;
    var OB_TRY = 6;
    var obView = h("section", { class: "ob", "aria-label": "Setup", hidden: true });
    root.appendChild(obView);

    function savedName() {
      return S.config && typeof S.config.user_name === "string" ? S.config.user_name : "";
    }

    function openOnboarding() {
      OB.on = true;
      OB.name = savedName();
      OB.nameError = "";
      OB.custom = false;
      OB.rows = null;
      OB.dl = null;
      OB.mic = { state: "idle", level: 0, error: "" };
      OB.access = "idle";
      OB.login = null;
      OB.speakers = null;
      OB.screen = "idle";
      OB.run += 1;
      stopMoving();
      toolbar.hidden = true;
      scroller.hidden = true;
      root.classList.add("is-onboarding");
      obView.hidden = false;
      obGo(1);
    }

    function closeOnboarding() {
      OB.on = false;
      OB.run += 1;
      obView.hidden = true;
      clear(obView);
      toolbar.hidden = false;
      scroller.hidden = false;
      root.classList.remove("is-onboarding");
      showTab("history");
      if (S.historyStale) loadHistory();
      document.getElementById("tab-" + S.tab).focus();
    }

    // saves the name and marks setup done; a name the app rejects sends the user back to step 1
    function obFinish() {
      var name = OB.name.trim();
      return Promise.resolve(invoke("set_config", { patch: { setup_done: true, user_name: name } })).then(function (saved) {
        if (saved && typeof saved === "object") S.config = saved;
        closeOnboarding();
        toast("local-stt lives in the " + trayPlace());
      }).catch(function (err) {
        // only a name problem can be fixed on step 1; a full disk must not lock the user in setup
        if (/^the settings file/.test(errText(err))) {
          closeOnboarding();
          toast("Couldn't save: " + errText(err));
          return;
        }
        OB.nameError = errText(err);
        obGo(1);
      });
    }

    function obGo(step) {
      OB.step = step;
      OB.syncers = [];
      OB.refs = {};
      OB.primary = null;
      clear(obView);
      var body = [obWelcome, obCheck, obChoice, obChoices, obPerms, obTry][step - 1]();
      var head = h("header", { class: "ob-head" },
        h("div", { class: "ob-step", text: "Step " + step + " of " + OB_STEPS }),
        h("button", { class: "linklike ob-skip", type: "button", text: "Skip Setup", onclick: obFinish })
      );
      var title = h("h1", { class: "ob-title", tabindex: "-1", id: "ob-title", text: body.title });
      obView.appendChild(h("div", { class: "ob-page" }, head, title, body.el, obActions(body)));
      obSyncContinue();
      if (body.focus) body.focus.focus();
      else title.focus();
      obView.scrollTop = 0;
    }

    function obActions(body) {
      var back = OB.step > 1 ? h("button", { class: "btn", type: "button", text: "Back", onclick: function () {
        if (OB.step === 3 && OB.custom) {
          OB.custom = false;
          obGo(3);
        } else {
          obGo(OB.step - 1);
        }
      } }) : null;
      var buttons = (body.buttons || []).map(function (b) {
        var node = h("button", { class: "btn" + (b.primary ? " btn-action" : ""), type: "button", text: b.label, disabled: b.disabled, onclick: b.onClick });
        if (b.primary) OB.primary = node;
        if (b.ref) OB.refs[b.ref] = node;
        return node;
      });
      return h("div", { class: "ob-actions" }, h("div", { class: "ob-actions-start" }, back), h("div", { class: "ob-actions-end" }, buttons));
    }

    // Enter presses the primary button, except in a multi-line box or on another button
    obView.addEventListener("keydown", function (event) {
      if (event.key !== "Enter" || event.isComposing || !OB.primary || OB.primary.disabled) return;
      var tag = event.target.tagName;
      if (tag === "BUTTON" || tag === "TEXTAREA" || tag === "SELECT" || tag === "A") return;
      event.preventDefault();
      OB.primary.click();
    });

    // ----- step 1 -----

    function obWelcome() {
      var input = h("input", { class: "ob-input", type: "text", id: "ob-name", maxlength: "60", placeholder: "Your name", autocomplete: "off", spellcheck: "false", "aria-describedby": "ob-name-hint" });
      input.value = OB.name;
      var error = h("div", { class: "field-error ob-error", role: "alert", text: OB.nameError, hidden: OB.nameError === "" });
      input.addEventListener("input", function () {
        OB.name = input.value;
        OB.nameError = "";
        error.hidden = true;
      });
      function next() {
        var name = OB.name.trim();
        OB.name = name;
        input.value = name;
        if (name === savedName()) return obGo(2);
        Promise.resolve(invoke("set_config", { patch: { user_name: name } })).then(function (saved) {
          if (saved && typeof saved === "object") S.config = saved;
          obGo(2);
        }).catch(function (err) {
          OB.nameError = errText(err);
          error.textContent = OB.nameError;
          error.hidden = false;
          input.focus();
        });
      }
      var el = h("div", { class: "card ob-card" },
        h("label", { class: "ob-label", for: "ob-name", text: "What should we call you?" }),
        input,
        h("div", { class: "ob-hint", id: "ob-name-hint", text: "Optional. Stays on " + thisDevice() + "." }),
        error
      );
      return {
        title: "Dictate anywhere. Your voice stays on " + thisDevice() + ".",
        el: el,
        buttons: [
          { label: "Skip", onClick: function () { OB.name = ""; input.value = ""; next(); } },
          { label: "Continue", primary: true, onClick: next }
        ]
      };
    }

    // ----- step 2 -----

    var ROW_MIN_MS = 300;

    function obRows() {
      var rows = [
        { id: "hw", title: "Checking your computer", doing: "Reading the chip, memory and disk" },
        { id: "gpu", title: "Checking the graphics chip", doing: "Looking for a GPU the speech engine can use" },
        { id: "model", title: "Choosing a speech model", doing: "Comparing models with " + thisDevice() },
        { id: "mic", title: "Finding a microphone", doing: "Looking for microphones" }
      ];
      if (S.platform === "macos" && S.accessibility !== null) rows.push({ id: "access", title: "Checking Accessibility", doing: "Asking macOS what local-stt may do" });
      rows.push({ id: "download", title: "Downloading the speech model", doing: "Starting the download" });
      rows.forEach(function (r) { r.state = "waiting"; r.detail = ""; });
      return rows;
    }

    function obRow(id) {
      return OB.rows ? OB.rows.filter(function (r) { return r.id === id; })[0] : null;
    }

    function setRow(row, state, detail) {
      row.state = state;
      row.detail = detail;
      paintRow(row);
      if (state === "done" || state === "needs" || state === "failed") announce(row.title + ": " + ROW_STATES[state].label + ". " + detail);
    }

    var ROW_STATES = {
      waiting: { label: "Waiting" },
      running: { label: "Running" },
      done: { label: "Done" },
      needs: { label: "Needs You" },
      failed: { label: "Failed" }
    };

    function rowNode(row) {
      var state = h("span", { class: "ob-state" });
      var detail = h("div", { class: "ob-detail" });
      var retry = h("button", { class: "btn btn-quiet ob-retry", type: "button", text: "Try Again", hidden: true, onclick: function () { retryRow(row); } });
      var stop = row.id === "download" ? h("button", { class: "btn btn-quiet stop-dl ob-stop", type: "button", "data-focus": "ob-cancel", "aria-label": "Cancel the speech model download",
        text: "Cancel", hidden: true, onclick: stopDownloads }) : null;
      var node = h("li", { class: "ob-row", "data-row": row.id }, h("div", { class: "ob-row-main" }, h("div", { class: "ob-row-title", text: row.title }), detail), state, retry, stop);
      row.node = { li: node, state: state, detail: detail, retry: retry, stop: stop };
      paintRow(row);
      return node;
    }

    function paintRow(row) {
      var n = row.node;
      if (!n) return;
      n.li.dataset.state = row.state;
      clear(n.state);
      if (row.state === "running") n.state.appendChild(h("i", { class: "spin", "aria-hidden": "true" }));
      if (row.state === "done") n.state.appendChild(icon("check"));
      if (row.state === "needs") n.state.appendChild(icon("info"));
      n.state.appendChild(document.createTextNode(ROW_STATES[row.state].label));
      n.detail.textContent = row.state === "running" && row.detail === "" ? row.doing : row.detail;
      // a stopped download offers Resume; the app keeps what it had fetched
      var resumable = row.id === "download" && row.state === "needs" && !!OB.dl && OB.dl.status === "stopped";
      n.retry.hidden = row.state !== "failed" && !resumable;
      n.retry.textContent = resumable ? "Resume" : "Try Again";
      if (n.stop) {
        n.stop.hidden = !(row.state === "running" && !!OB.dl && OB.dl.status === "running");
        n.stop.textContent = S.stoppingDownload ? "Stopping..." : "Cancel";
        if (S.stoppingDownload) n.stop.setAttribute("aria-disabled", "true");
        else n.stop.removeAttribute("aria-disabled");
      }
      obSyncContinue();
    }

    function hardwareText() {
      var hw = S.hardware || {};
      var memory = typeof hw.ram_gb === "number" ? hw.ram_gb + " GB memory" : "memory -";
      var disk = typeof hw.free_disk_gb === "number" ? Math.round(hw.free_disk_gb) + " GB free" : "free disk -";
      return dash(hw.cpu) + ", " + memory + ", " + disk;
    }

    // the model setup uses: the loaded one when it is on disk, else the recommended one
    function setupModel() {
      var active = S.models.filter(function (m) { return m.id === S.activeModel && m.downloaded; })[0];
      if (active) return active;
      var pick = S.models.filter(function (m) { return m.recommended && m.supported; })[0];
      return pick || S.models.filter(function (m) { return m.supported; })[0] || null;
    }

    function dlText(info) {
      var known = info && typeof info.total === "number" && info.total > 0 && typeof info.downloaded === "number";
      return known ? Math.round(info.downloaded / 1048576) + " of " + mb(info.total) : "Starting the download";
    }

    // shows Running for ROW_MIN_MS so rows do not flicker, then reads the live result
    function runRow(row, run, work) {
      setRow(row, "running", "");
      return new Promise(function (resolve) {
        setTimeout(resolve, ROW_MIN_MS);
      }).then(function () {
        if (run !== OB.run) return;
        var result = work();
        setRow(row, result.state, result.detail);
      });
    }

    function startChecks() {
      var run = ++OB.run;
      OB.rows = obRows();
      OB.dl = { id: null, status: "none", info: null, announced: 0 };
      paintAllRows();
      Promise.resolve(invoke("get_state")).then(function (state) {
        if (run !== OB.run) return null;
        applyState(state);
        syncSettings();
        var model = setupModel();
        planDownload(model);
        var chain = Promise.resolve();
        OB.rows.forEach(function (row) {
          chain = chain.then(function () {
            if (run !== OB.run) return null;
            return runRow(row, run, function () { return evalRow(row, model); });
          });
        });
        return chain;
      }).catch(function (err) {
        if (run !== OB.run) return;
        var first = OB.rows[0];
        setRow(first, "failed", errText(err));
      });
    }

    function paintAllRows() {
      if (OB.rows) OB.rows.forEach(paintRow);
    }

    function retryRow(row) {
      if (row.id === "download") {
        var model = setupModel();
        row.state = "running";
        row.detail = "";
        paintRow(row);
        planDownload(model);
        applyDownloadRow();
      } else {
        startChecks();
      }
    }

    function evalRow(row, model) {
      if (row.id === "hw") {
        var lacks = (S.hardware && S.hardware.cpu_missing) || [];
        return lacks.length ? { state: "needs", detail: "This processor lacks " + lacks.join(", ") + ", which the speech engine needs." } : { state: "done", detail: hardwareText() };
      }
      if (row.id === "gpu") {
        var hwNow = S.hardware || {};
        return hwNow.gpu_accel ? { state: "done", detail: "Speech runs on " + dash(hwNow.gpu) } : { state: "done", detail: "No GPU it can use, so speech runs on the processor" };
      }
      if (row.id === "model") {
        return model ? { state: "done", detail: dash(model.label) + " fits " + thisDevice() } : { state: "needs", detail: "No speech model fits " + thisDevice() + "." };
      }
      if (row.id === "mic") {
        var n = S.inputs.length;
        return n > 0 ? { state: "done", detail: n === 1 ? "1 microphone found" : n + " microphones found" } : { state: "needs", detail: "No microphone found. Connect one, then try the microphone test." };
      }
      if (row.id === "access") {
        return S.accessibility === true ? { state: "done", detail: "Allowed" } : { state: "needs", detail: "You'll allow this in a moment" };
      }
      return downloadResult(row);
    }

    // decides what the download row follows; starts a download only when nothing is running or on disk
    function planDownload(model) {
      var dl = OB.dl;
      dl.announced = 0;
      if (S.downloading) {
        dl.id = S.downloading;
        dl.status = "running";
        dl.info = S.progress[S.downloading] || null;
      } else if (!model) {
        dl.status = "none";
      } else if (model.downloaded) {
        dl.id = model.id;
        dl.status = "already";
      } else {
        dl.id = model.id;
        dl.status = "running";
        dl.info = null;
        S.progress[model.id] = { downloaded: null, total: null };
        Promise.resolve(invoke("choose_model", { id: model.id })).catch(function (err) {
          delete S.progress[model.id];
          dl.status = "failed";
          dl.error = errText(err);
          applyDownloadRow();
        });
      }
    }

    function downloadResult() {
      var dl = OB.dl;
      if (dl.status === "already") return { state: "done", detail: "Already downloaded" };
      if (dl.status === "done") return { state: "done", detail: "Downloaded" };
      if (dl.status === "failed") return { state: "failed", detail: dl.error || "The download failed." };
      if (dl.status === "stopped") return { state: "needs", detail: dl.error || "Download stopped. It resumes where it left off." };
      if (dl.status === "none") return { state: "needs", detail: "Nothing to download." };
      return { state: "running", detail: dlText(dl.info) };
    }

    // pushes the live download state into its row once that row has had its turn
    function applyDownloadRow() {
      var row = obRow("download");
      if (!row || row.state === "waiting") return;
      var result = downloadResult();
      if (result.state === "running") {
        row.state = "running";
        row.detail = result.detail;
        paintRow(row);
      } else {
        setRow(row, result.state, result.detail);
      }
      if (OB.step === OB_TRY) obTryDownload();
    }

    function obDownloadProgress(p) {
      var dl = OB.dl;
      if (!OB.on || !dl || p.id !== dl.id) return;
      dl.status = "running";
      dl.info = { downloaded: p.downloaded, total: p.total };
      var pct = p.total > 0 ? Math.floor((p.downloaded / p.total) * 4) : 0;
      if (pct > dl.announced && pct < 4) announce("Downloading the speech model, " + pct * 25 + " percent.");
      dl.announced = Math.max(dl.announced, pct);
      applyDownloadRow();
    }

    function obDownloadDone(p) {
      var dl = OB.dl;
      if (!OB.on || !dl || p.id !== dl.id) return;
      dl.status = p.ok === false ? (isStopped(p.error) ? "stopped" : "failed") : "done";
      dl.error = p.error || "";
      applyDownloadRow();
    }

    function obSyncContinue() {
      if (OB.step === 4) return obChoicesReady();
      var go = OB.refs.next;
      if (!go || !OB.rows || OB.step !== 2) return;
      var ready = OB.rows.every(function (r) { return r.id === "download" || r.state === "done" || r.state === "needs"; });
      go.disabled = !ready;
    }

    function obCheck() {
      if (!OB.rows) startChecks();
      var list = h("ul", { class: "card ob-list", "aria-label": "System check" });
      OB.rows.forEach(function (row) { list.appendChild(rowNode(row)); });
      var name = OB.name.trim();
      return {
        title: name ? "Setting things up for you, " + name : "Setting things up for you",
        el: list,
        buttons: [{ label: "Continue", primary: true, ref: "next", disabled: true, onClick: function () { obGo(3); } }]
      };
    }

    // ----- step 3 -----

    function yesNo(on) {
      return on ? "On" : "Off";
    }

    function recommendedList() {
      var model = setupModel();
      var cfgNow = S.config || {};
      var items = [
        ["Speech model", dash(model && model.label)],
        ["Push to talk", keycaps(slotParts("hold"))],
        ["Output", cfgNow.translate === false ? "Spoken language" : "English"],
        ["Smart formatting", yesNo(cfgNow.smart_format !== false)],
        ["Paste into the focused app", yesNo(cfgNow.paste !== false)],
        ["Save history", yesNo(cfgNow.save_history !== false)]
      ];
      var list = h("ul", { class: "ob-facts", "aria-label": "Recommended settings" });
      items.forEach(function (item) {
        list.appendChild(h("li", {}, h("span", { class: "ob-fact-name", text: item[0] }), h("span", { class: "ob-fact-value" }, item[1])));
      });
      return list;
    }

    function obChoice() {
      if (OB.custom) return obCustomize();
      var recommended = h("div", { class: "card ob-choice" },
        h("h2", { class: "ob-choice-title", text: "Use Recommended Settings" }),
        h("p", { class: "ob-note", text: "Works well on " + thisDevice() + ". Nothing changes when you pick this." }),
        recommendedList(),
        h("button", { class: "btn btn-action", type: "button", text: "Use Recommended Settings", onclick: function () { obGo(4); } })
      );
      var customize = h("div", { class: "card ob-choice" },
        h("h2", { class: "ob-choice-title", text: "Customize" }),
        h("p", { class: "ob-note", text: "Pick the shortcut, language, paste, formatting and history yourself. Everything else stays in Settings." }),
        h("button", { class: "btn", type: "button", text: "Customize", onclick: function () { OB.custom = true; obGo(3); } })
      );
      return { title: "How do you want to set up?", el: h("div", { class: "ob-choices" }, recommended, customize), buttons: [] };
    }

    function obCustomize() {
      var rows = withSink(OB.syncers, function () {
        return [pushRow(), outputLanguageRow(), spokenLanguageRow(), pasteRow(), smartFormatRow(), saveHistoryRow()];
      });
      OB.syncers.forEach(function (fn) { fn(); });
      return {
        title: "Customize your setup",
        el: card(rows),
        buttons: [{ label: "Continue", primary: true, onClick: function () { obGo(4); } }]
      };
    }

    // ----- step 4 -----

    // a Yes / No pair whose pressed button shows the choice; onPick saves it
    function yesNoPicker(label, yesText, current, onPick) {
      var yes = h("button", { class: "btn", type: "button", text: yesText });
      var no = h("button", { class: "btn", type: "button", text: "No" });
      function paint(value) {
        yes.setAttribute("aria-pressed", String(value === true));
        no.setAttribute("aria-pressed", String(value === false));
        yes.classList.toggle("btn-action", value === true);
        no.classList.toggle("btn-action", value === false);
      }
      yes.addEventListener("click", function () { paint(true); onPick(true); });
      no.addEventListener("click", function () { paint(false); onPick(false); });
      paint(current);
      return h("div", { class: "ob-perm-actions", role: "group", "aria-label": label }, yes, no);
    }

    function obChoicesReady() {
      var go = OB.refs.next;
      if (go) go.disabled = OB.login === null || OB.speakers === null;
    }

    function paintScreen() {
      var line = OB.refs.screenLine;
      if (!line) return;
      clear(line);
      if (OB.speakers !== true || S.platform !== "macos") return;
      if (OB.screen === "allowed") line.appendChild(tagLine("green", "Allowed"));
      else if (OB.screen === "denied") line.appendChild(h("div", {}, tagLine("red", "Not allowed yet"), h("div", { class: "ob-note", text: "Turn on local-stt under System Settings > Privacy & Security > Screen & System Audio Recording. Names still come from the call's own labels until then." })));
      else if (OB.screen === "asking") line.appendChild(h("span", { class: "ob-waiting", text: "Waiting for macOS" }));
    }

    // Windows 11 puts a new tray icon behind the arrow until the user drags it out
    function trayPlace() {
      return S.platform === "windows" ? "system tray, under the ^ arrow by the clock" : "menu bar";
    }

    function obChoices() {
      var place = trayPlace();
      var login = h("div", { class: "card ob-perm", "data-choice": "login" },
        h("h2", { class: "ob-choice-title", text: "Start local-stt when you log in?" }),
        h("p", { class: "ob-note", text: "It waits in the " + place + ", so your shortcut works as soon as you sign in. It uses little memory until you dictate. You can change this in Settings." }),
        yesNoPicker("Start at login", "Yes, Start at Login", OB.login, function (v) {
          OB.login = v;
          var loginNow = typeof S.autostartEnabled === "boolean" ? S.autostartEnabled : cfg().autostart === true;
          if (v !== loginNow) patchConfig({ autostart: v });
          obChoicesReady();
        })
      );
      var mac = S.platform === "macos";
      var speakerText = "During a meeting note, local-stt names who said what. It reads the names Zoom, Google Meet, Teams and Slack show on screen. In Zoom's gallery view it also checks the green border around whoever is talking: a thin strip around each video tile, looked at in memory once a second and never saved. Nothing leaves " + thisDevice() + ".";
      if (mac) speakerText += " macOS will ask you to allow Screen & System Audio Recording.";
      OB.refs.screenLine = h("div", { class: "ob-line" });
      var speakers = h("div", { class: "card ob-perm", "data-choice": "speakers" },
        h("h2", { class: "ob-choice-title", text: "Name who is talking in calls?" }),
        h("p", { class: "ob-note", text: speakerText }),
        yesNoPicker("Name who is talking", "Yes, Name Speakers", OB.speakers, function (v) {
          OB.speakers = v;
          if (v !== (cfg().speaking_border === true)) patchConfig({ speaking_border: v });
          if (v && mac) {
            OB.screen = "asking";
            paintScreen();
            Promise.resolve(invoke("request_screen_access")).then(function (ok) {
              OB.screen = ok === false ? "denied" : "allowed";
              paintScreen();
            }).catch(function () {
              OB.screen = "denied";
              paintScreen();
            });
          }
          paintScreen();
          obChoicesReady();
        }),
        OB.refs.screenLine
      );
      return {
        title: "Two quick choices",
        el: h("div", { class: "ob-choices" }, login, speakers),
        buttons: [{ label: "Continue", primary: true, ref: "next", disabled: OB.login === null || OB.speakers === null, onClick: function () { obGo(OB_PERMS); } }]
      };
    }

    // ----- step 5 -----

    function levelBar() {
      var bar = h("i");
      var track = h("div", { class: "track ob-level", role: "progressbar", "aria-label": "Microphone level", "aria-valuemin": "0", "aria-valuemax": "100", "aria-valuenow": "0" }, bar);
      return { track: track, bar: bar };
    }

    function permCard(title, text, ref) {
      var status = h("div", { class: "ob-perm-status", role: "status" });
      var actions = h("div", { class: "ob-perm-actions" });
      var el = h("div", { class: "card ob-perm", "data-perm": ref }, h("h2", { class: "ob-choice-title", text: title }), h("p", { class: "ob-note", text: text }), status, actions);
      return { el: el, status: status, actions: actions };
    }

    function obPerms() {
      var cards = [];
      var mic = permCard("Microphone", "Needed to hear you. Audio stays on " + thisDevice() + " and is never saved.", "mic");
      OB.refs.mic = mic;
      mic.level = levelBar();
      mic.test = h("button", { class: "btn btn-action", type: "button", text: "Test Microphone", onclick: testMicrophone });
      mic.skip = h("button", { class: "btn btn-quiet", type: "button", text: "Skip For Now", onclick: function () { OB.mic.state = "skipped"; paintMic(); } });
      mic.actions.appendChild(mic.test);
      mic.actions.appendChild(mic.skip);
      mic.status.appendChild(mic.level.track);
      mic.line = h("div", { class: "ob-line" });
      mic.status.appendChild(mic.line);
      cards.push(mic.el);
      paintMic();

      if (S.platform === "macos" && S.accessibility !== null) {
        var ax = permCard("Accessibility", "Needed for the shortcut and to paste into the app you are using. Notes also use it to read who is in a Zoom call.", "access");
        OB.refs.ax = ax;
        ax.open = h("button", { class: "btn btn-action", type: "button", text: "Open Settings", onclick: function () {
          OB.access = "waiting";
          paintAccess();
          Promise.resolve(invoke("open_accessibility_settings")).catch(function (err) { toast(errText(err)); });
        } });
        ax.skip = h("button", { class: "btn btn-quiet", type: "button", text: "Skip For Now", onclick: function () { OB.access = "skipped"; paintAccess(); } });
        ax.actions.appendChild(ax.open);
        ax.actions.appendChild(ax.skip);
        ax.line = h("div", { class: "ob-line" });
        ax.status.appendChild(ax.line);
        cards.push(ax.el);
        paintAccess();
      }

      if (S.platform === "macos" && S.fnKeyConflict === true) {
        var fk = permCard("Fn key", "Pressing Fn switches your keyboard language, so the Fn shortcut may not work. In Keyboard settings, set “Press 🌐 key to” to Do Nothing.", "fnkey");
        OB.refs.fk = fk;
        fk.open = h("button", { class: "btn btn-action", type: "button", text: "Open Keyboard Settings", onclick: openKeyboardSettings });
        fk.actions.appendChild(fk.open);
        fk.line = h("div", { class: "ob-line" });
        fk.status.appendChild(fk.line);
        cards.push(fk.el);
        paintFnKey();
      }
      return {
        title: S.platform === "macos" ? "Allow what local-stt needs" : "Check your microphone",
        el: h("div", { class: "ob-choices" }, cards),
        buttons: [{ label: "Continue", primary: true, onClick: function () { obGo(OB_TRY); } }]
      };
    }

    function tagLine(kind, text) {
      return h("span", { class: "tag tag-" + kind, text: text });
    }

    function paintMic() {
      var m = OB.refs.mic;
      if (!m) return;
      var s = OB.mic.state;
      var hint = S.platform === "macos" ? "Open System Settings > Privacy & Security > Microphone and turn on local-stt."
        : OB.mic.blocked ? "Windows blocks the microphone. Open Settings > Privacy & security > Microphone and turn on Microphone access and Let desktop apps access your microphone."
        : "Check that your microphone is connected and not muted.";
      clear(m.line);
      m.level.track.hidden = s !== "testing";
      m.test.disabled = s === "testing";
      m.test.textContent = s === "testing" ? "Listening..." : s === "heard" || s === "silent" || s === "error" ? "Try Again" : "Test Microphone";
      m.test.classList.toggle("btn-action", s !== "heard");
      m.skip.hidden = s === "testing" || s === "heard" || s === "skipped";
      if (s === "testing") m.line.appendChild(document.createTextNode("Listening... Say something."));
      if (s === "heard") m.line.appendChild(tagLine("green", "Heard you"));
      if (s === "silent") m.line.appendChild(h("div", {}, tagLine("red", "Didn't hear anything"), h("div", { class: "ob-note", text: hint })));
      if (s === "error") m.line.appendChild(h("div", { role: "alert" }, tagLine("red", "Couldn't test"), h("div", { class: "ob-note", text: OB.mic.error })));
      if (s === "skipped") m.line.appendChild(tagLine("grey", "Skipped for now"));
    }

    function paintMicLevel() {
      var m = OB.refs.mic;
      if (!m) return;
      var level = Math.max(0, Math.min(1, OB.mic.level));
      m.level.bar.style.transform = "scaleX(" + level.toFixed(3) + ")";
      m.level.track.setAttribute("aria-valuenow", String(Math.round(level * 100)));
    }

    function testMicrophone() {
      if (OB.mic.state === "testing") return;
      OB.mic = { state: "testing", level: 0, error: "" };
      paintMic();
      paintMicLevel();
      announce("Listening for 2 seconds. Say something.");
      Promise.resolve(invoke("check_microphone")).then(function (result) {
        OB.mic.state = result && result.heard === true ? "heard" : "silent";
        OB.mic.blocked = !!(result && result.blocked === true);
        paintMic();
        announce(OB.mic.state === "heard" ? "Heard you." : "Didn't hear anything.");
      }).catch(function (err) {
        OB.mic.state = "error";
        OB.mic.error = errText(err);
        paintMic();
      });
    }

    function paintAccess() {
      var a = OB.refs.ax;
      if (!a) return;
      var allowed = S.accessibility === true;
      clear(a.line);
      a.open.hidden = allowed;
      a.skip.hidden = allowed || OB.access === "skipped";
      if (allowed) a.line.appendChild(tagLine("green", "Allowed"));
      else if (OB.access === "waiting") a.line.appendChild(h("span", { class: "ob-waiting", text: "Waiting for you to turn on local-stt" }));
      else if (OB.access === "skipped") a.line.appendChild(tagLine("grey", "Skipped for now"));
    }

    function paintFnKey() {
      var f = OB.refs.fk;
      if (!f) return;
      var fixed = S.fnKeyConflict !== true;
      clear(f.line);
      f.open.hidden = fixed;
      f.line.appendChild(fixed ? tagLine("green", "Fixed") : tagLine("red", "Switches language"));
    }

    // ----- step 6 -----

    function obTry() {
      var el = h("div", { class: "ob-try" });
      OB.refs.try = el;
      var step = { title: "Try it", el: el, buttons: [{ label: "Skip", onClick: obFinish }, { label: "Finish", primary: true, onClick: obFinish }] };
      step.focus = paintTry();
      return step;
    }

    function tryBlocked() {
      return S.platform === "macos" && S.accessibility === false;
    }

    // repaints the Try it body for the current permission and download state; returns the node to focus
    function paintTry() {
      var el = OB.refs.try;
      clear(el);
      var keys = keycaps(slotParts("hold"));
      OB.tryBlocked = tryBlocked();
      if (OB.tryBlocked) {
        el.appendChild(h("div", { class: "card ob-perm" },
          h("h2", { class: "ob-choice-title", text: "Allow Accessibility first" }),
          h("p", { class: "ob-note", text: "The shortcut and paste need it." }),
          h("div", { class: "ob-perm-actions" }, h("button", { class: "btn btn-action", type: "button", text: "Open Settings", onclick: function () {
            Promise.resolve(invoke("open_accessibility_settings")).catch(function (err) { toast(errText(err)); });
          } })),
          h("div", { class: "ob-line" }, h("span", { class: "ob-waiting", text: "Waiting for you to turn on local-stt" }))
        ));
        return null;
      }
      var downloading = OB.dl ? OB.dl.status === "running" : !!S.downloading;
      var failed = !!OB.dl && OB.dl.status === "failed";
      var stopped = !!OB.dl && OB.dl.status === "stopped";
      var box = h("textarea", { class: "ob-box", id: "ob-box", rows: "4", placeholder: "Your words appear here", "aria-labelledby": "ob-title ob-prompt", disabled: downloading || failed || stopped });
      var prompt = h("p", { class: "ob-prompt", id: "ob-prompt" }, "Hold ", keys, " and say something.");
      var success = h("div", { class: "ob-success", role: "status", hidden: true }, icon("check"), h("span", {}, "That's it. Hold ", keycaps(slotParts("hold")), " in any app."));
      box.addEventListener("input", function () {
        var had = !success.hidden;
        success.hidden = box.value.trim() === "";
        if (!had && !success.hidden) announce("That's it. Hold " + slotParts("hold").join(" plus ") + " in any app.");
      });
      el.appendChild(prompt);
      el.appendChild(box);
      el.appendChild(success);
      OB.refs.box = box;
      if (failed) {
        el.appendChild(h("p", { class: "ob-note ob-error", role: "alert", text: "The speech model did not download. Pick a model in the Model tab once setup is done." }));
        return null;
      }
      if (stopped) {
        el.appendChild(h("p", { class: "ob-note", role: "status", text: OB.dl.error || "Download stopped. It resumes where it left off." }));
        var resume = h("button", { class: "btn btn-action", type: "button", text: "Resume Download", onclick: function () { retryRow(obRow("download")); } });
        el.appendChild(h("div", { class: "ob-perm-actions" }, resume));
        return resume;
      }
      if (downloading) {
        var track = h("div", { class: "track", role: "progressbar", "aria-label": "Download progress", "aria-valuemin": "0", "aria-valuemax": "100" }, h("i"));
        var line = h("div", { class: "progress-text", role: "status" });
        OB.refs.dl = { track: track, bar: track.firstChild, line: line };
        el.appendChild(h("div", { class: "ob-dl" }, h("p", { class: "ob-note", text: "The speech model is still downloading. You can try it as soon as it is ready." }),
          h("div", { class: "progress-bar-row" }, track, stopButton("ob-cancel-try", "Cancel the speech model download")), line));
        obTryDownload();
        return null;
      }
      return box;
    }

    function obTryDownload() {
      var ref = OB.refs.dl;
      var dl = OB.dl;
      if (OB.step !== OB_TRY || !OB.refs.try) return;
      if (!ref || dl.status !== "running") {
        // the download finished while this step was open
        var focus = paintTry();
        if (focus) focus.focus();
        return;
      }
      var info = dl.info;
      var known = info && typeof info.total === "number" && info.total > 0 && typeof info.downloaded === "number";
      ref.bar.style.transform = "scaleX(" + (known ? Math.min(1, info.downloaded / info.total) : 0).toFixed(4) + ")";
      ref.line.textContent = known ? dlText(info) : "Starting the download";
    }

    // permission changes arrive through get_state; repaint whatever depends on them
    function obSync() {
      if (!OB.on) return;
      var row = obRow("access");
      if (row && row.state === "needs" && S.accessibility === true) setRow(row, "done", "Allowed");
      if (OB.step === OB_PERMS) {
        paintAccess();
        paintFnKey();
      }
      if (OB.step === OB_TRY && OB.refs.try && OB.tryBlocked !== tryBlocked()) {
        var focus = paintTry();
        if (focus) focus.focus();
      }
    }

    // ---------- render ----------

    function renderAll() {
      if (!S.loaded) {
        [panels.history, panels.notes, panels.insights, panels.model, panels.settings].forEach(function (p) { clear(p); });
        if (S.loadError) {
          panels[S.tab].appendChild(emptyState("Couldn't load", S.loadError,
            h("button", { class: "btn", type: "button", text: "Try Again", onclick: refreshState })));
        }
        return;
      }
      if (!panels.history.contains(historyBar)) {
        clear(panels.history);
        panels.history.appendChild(historyBar);
        panels.history.appendChild(historyPick.bar);
        panels.history.appendChild(historyList);
      }
      if (!panels.notes.contains(notesListView)) {
        clear(panels.notes);
        panels.notes.appendChild(notesListView);
        panels.notes.appendChild(noteView);
      }
      renderNotesList();
      renderModels();
      buildSettings();
      renderHistoryList();
    }

    // ---------- events ----------

    function subscribe(name, handler) {
      if (!listen) return;
      Promise.resolve(listen(name, function (event) { handler(event.payload); })).then(function (fn) {
        if (typeof fn === "function") unlisten.push(fn);
      }).catch(function () {});
    }

    subscribe("model-progress", function (p) {
      if (!p || !p.id) return;
      S.progress[p.id] = { downloaded: p.downloaded, total: p.total };
      if (progressRefs[p.id]) paintProgress(p.id);
      else if (S.loaded) renderModels();
      obDownloadProgress(p);
    });

    // a finished download repaints the Model panel in place, so Settings keeps its focus and typed text
    function repaintAfterDownload() {
      settleStops();
      return reloadState().then(renderModels);
    }

    subscribe("model-done", function (p) {
      if (!p || !p.id) return;
      delete S.progress[p.id];
      if (S.loadingModel === p.id) S.loadingModel = "";
      delete S.modelErrors[p.id];
      delete S.modelNotes[p.id];
      if (p.ok === false && isStopped(p.error)) {
        S.modelNotes[p.id] = p.error;
        announce(p.error);
      } else if (p.ok === false) {
        S.modelErrors[p.id] = p.error || "The download failed. The previous model is still active.";
        toast(S.modelErrors[p.id]);
      }
      obDownloadDone(p);
      repaintAfterDownload();
    });

    subscribe("summary-model-progress", function (p) {
      if (!p || !p.id) return;
      S.progress[p.id] = { downloaded: p.downloaded, total: p.total };
      if (summaryRefs[p.id]) paintProgress(p.id);
      else if (S.loaded) renderModels();
    });

    subscribe("summary-model-done", function (p) {
      if (!p || !p.id) return;
      delete S.progress[p.id];
      delete S.modelErrors[p.id];
      delete S.modelNotes[p.id];
      if (p.ok === false && isStopped(p.error)) {
        S.modelNotes[p.id] = p.error;
        announce(p.error);
      } else if (p.ok === false) {
        S.modelErrors[p.id] = p.error || "The download failed.";
        toast(S.modelErrors[p.id]);
      } else {
        toast("Summary model ready.");
      }
      repaintAfterDownload();
    });

    subscribe("note-summary-progress", function (p) {
      if (!p || p.id !== S.summarizing) return;
      S.summaryStep = { done: p.done, total: p.total };
      var busy = noteView.querySelector(".sum-busy");
      if (busy && S.openNote && S.openNote.id === p.id && typeof p.total === "number" && p.total > 0) {
        busy.textContent = "Summarizing: step " + Math.min(p.done + 1, p.total) + " of " + p.total + "...";
      }
    });

    subscribe("note-summary", function (p) {
      if (!p || typeof p.id !== "string") return;
      var onStop = !!document.activeElement && !!document.activeElement.dataset && document.activeElement.dataset.focus === "stop-summary";
      S.summarizing = null;
      S.summaryStep = null;
      S.stoppingSummary = false;
      if (p.ok === false && isStopped(p.error)) toast(p.error);
      else if (p.ok === false) toast("Couldn't summarize: " + (p.error || "the model stopped."));
      else announce("Summary ready.");
      if (S.openNote && S.openNote.id === p.id) {
        openNote(p.id).then(function () {
          // Stop was the focused control, so hand focus to the button that replaced it
          var again = onStop ? noteView.querySelector(".note-summary .btn-action, .note-summary .sum-head .btn") : null;
          if (again) again.focus();
        });
      }
    });

    subscribe("mic-check-level", function (p) {
      if (!p || OB.mic.state !== "testing") return;
      OB.mic.level = typeof p.level === "number" ? p.level : 0;
      paintMicLevel();
    });

    // the app saves a captured shortcut itself, so this only repaints; "Cancelled" is Escape, not a failure
    subscribe("hotkey-captured", function (p) {
      S.capturingSlot = null;
      var slot = p && (p.slot === "toggle" || p.slot === "edit") ? p.slot : "hold";
      S.hotkeyErrors = noHotkeyErrors();
      if (p && p.error && p.error !== "Cancelled") S.hotkeyErrors[slot] = p.error;
      syncSettings();
      if (p && !p.error) reloadState();
    });

    // the screenshot demo drives the window through this; unknown names are ignored
    subscribe("show-tab", function (p) {
      var known = p && TABS.some(function (t) { return t.value === p.tab; });
      if (known) showTab(p.tab);
      if (known && p.tab === "notes" && p.newNote === true) newNote();
    });

    subscribe("note-state", onNoteState);
    subscribe("note-segment", onNoteSegment);
    subscribe("notes-changed", function () {
      if (S.tab === "notes") loadNotes();
      else S.noteListStale = true;
    });

    subscribe("notice", function (p) {
      if (p && p.kind === "update") finishCheck(); // a manual check ends with this notice when nothing is new
      if (p && typeof p.message === "string" && p.message !== "") toast(p.message);
    });

    subscribe("update-available", function (p) {
      if (!p || typeof p !== "object") return;
      S.update = p;
      S.hiddenUpdate = "";
      S.offeredUpdate = typeof p.latest === "string" ? p.latest : ""; // the app only sends this when it wants it shown
      S.updateError = "";
      finishCheck();
      renderBanner();
      if (updateVisible()) announce("local-stt " + p.latest + " is available.");
    });

    subscribe("show-update", showUpdate);

    subscribe("insights-changed", function () {
      if (S.tab === "insights") loadInsights();
    });
    // the app checks the Fn (Globe) key every few seconds and says when it starts or stops switching language
    subscribe("fn-key-conflict", function (on) {
      var was = S.fnKeyConflict;
      reloadState().then(function () {
        if (was === true && on === false) announce("Fn is free again. The shortcut works now.");
      });
    });

    // the app re-checks the system's own shortcuts every half minute and says when the list changes
    // the app pauses live text when passes here are slower than its cadence, and says so under the setting
    subscribe("live-paused", function () {
      reloadState();
    });

    subscribe("shortcut-clashes", function () {
      reloadState();
    });

    subscribe("permissions-changed", function (allowed) {
      reloadState();
      announce(allowed === false
        ? "Accessibility was switched off. The shortcut stops until you allow it again."
        : "Accessibility is allowed. The shortcut works now.");
    });

    subscribe("history-changed", function () {
      if (S.tab === "history") loadHistory();
      else S.historyStale = true;
    });

    subscribe("words-learned", function () {
      if (learnedRefresh) learnedRefresh();
    });

    // ---------- start ----------

    refreshState().then(function () {
      if (S.loaded) {
        loadHistory();
        loadNotes();
        if (S.config && S.config.setup_done === false && !S.demo) openOnboarding();
        Promise.resolve(invoke("take_update_notice")).then(function (updated) {
          if (updated === true) celebrateUpdate();
        }).catch(function () { /* an older app without the command */ });
      }
    });

    return {
      destroy: function () {
        unlisten.forEach(function (fn) { fn(); });
        unlisten = [];
        clearTimeout(toastTimer);
        clearTimeout(checkTimer);
        document.removeEventListener("keydown", onShortcut);
        document.removeEventListener("visibilitychange", onHidden);
        window.removeEventListener("pagehide", stopMoving);
      },
      showTab: showTab
    };
  }

  window.mountMain = mountMain;
  if (!window.__LSTT_PREVIEW__) mountMain(document.body, window.__TAURI__);
})();
