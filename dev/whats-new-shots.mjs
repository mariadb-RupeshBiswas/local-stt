// Captures the browser preview of the real UI and draws the annotated shots for docs/whats-new.html.
// Usage: node dev/whats-new-shots.mjs [shot-id ...]   (needs dev/ui-tests/node_modules: cd dev/ui-tests && npm ci --ignore-scripts)
// A shot whose feature is missing from dev/preview.html is skipped with a message, never faked.
import { chromium } from "./ui-tests/node_modules/playwright-core/index.mjs";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const PREVIEW = "file://" + ROOT + "/dev/preview.html";
const OUT = path.join(ROOT, "docs/site/whats-new");
const CHROME = process.env.CHROME_PATH || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const ACCENT = "#0C66E4";

// Real strings from src/, so a shot shows what the app sends (src/app.rs, src/download.rs).
const COPY_FAILED = "Copy failed. Text saved in History";
const PILL_MESSAGES = [
  ["Still transcribing", "transcribing"],
  ["Mic not connected. Pick one in Settings", "error"],
  ["No sound. Check the mic and its permission", "error"],
  ["Done, but not saved to History", "warning"],
];
const DOWNLOAD_FAILED = "Can't reach the download server. Check your connection and try again. It resumes where it stopped.";

// Mounts the real overlay.js once per pill, each on its own mock bus, and sends it the states the app sends.
async function pillShot(page, pills, wallCss = "width:560px;height:120px") {
  await page.evaluate(({ pills, wallCss }) => {
    document.getElementById("pv-nav").remove();
    document.querySelector("h1").remove();
    const root = document.getElementById("pv-root");
    root.textContent = "";
    const wall = document.createElement("div");
    wall.className = "pv-wall";
    wall.id = "wn-wall";
    wall.style.cssText = wallCss;
    root.appendChild(wall);
    pills.forEach(([label, state], i) => {
      const handlers = {};
      const tauri = {
        event: { listen: (n, fn) => { (handlers[n] = handlers[n] || []).push(fn); return Promise.resolve(() => {}); } },
        core: { invoke: () => Promise.resolve(null) },
      };
      const emit = (n, payload) => (handlers[n] || []).forEach((fn) => fn({ payload }));
      const glass = document.createElement("div");
      glass.className = "pv-glass theme-pill";
      glass.id = "wn-pill-" + i;
      const mount = document.createElement("div");
      mount.className = "pv-ov";
      glass.appendChild(mount);
      wall.appendChild(glass);
      window.mountOverlay(mount, tauri, { autoHide: false });
      emit("overlay-theme", { theme: "pill", reducedMotion: true, solid: false });
      emit("overlay-state", { state, label, model: "Whisper Small" });
    });
  }, { pills, wallCss });
  await page.waitForTimeout(700);
}

// Scrolls a target to the middle of its pane so the capture shows it with context.
async function centre(page, selector, block = "center") {
  await page.locator(selector).first().evaluate((el, block) => {
    el.scrollIntoView({ block });
    // the tab bar stays pinned on top, so a target scrolled to the start needs room below it
    if (block === "start") { let p = el.parentElement; while (p && p.scrollTop === 0) p = p.parentElement; if (p) p.scrollTop -= 70; }
  }, block);
  await page.waitForTimeout(300);
}

// Each shot: where to load, what must exist, what to do, what to box. Targets are Playwright selectors.
const SHOTS = [
  {
    id: "pill-messages",
    alt: "Four messages on the pill: Still transcribing, Mic not connected, No sound, and Done but not saved to History",
    url: "?view=overlays&scheme=light",
    prepare: (page) => pillShot(page, PILL_MESSAGES, "width:546px;height:380px;display:flex;flex-direction:column;align-items:flex-start;justify-content:space-evenly;padding-left:44px"),
    needs: ["#wn-pill-3 .ov-label"],
    clip: "#wn-wall",
    marks: [
      { target: "#wn-pill-0 .ov-capsule", title: "You pressed too early", sub: "The last dictation is not finished yet", side: "right" },
      { target: "#wn-pill-1 .ov-capsule", title: "Your microphone is unplugged", sub: "The pill names the next step", side: "right" },
      { target: "#wn-pill-2 .ov-capsule", title: "The microphone gives no sound", sub: "No longer called \"No speech heard\"", side: "right" },
      { target: "#wn-pill-3 .ov-capsule", title: "Your text was pasted", sub: "Only History could not save it", side: "right" },
    ],
  },
  {
    id: "mic-lost-pill",
    alt: "The pill after a microphone drop: it says the speech heard so far is being transcribed",
    url: "?view=overlays&scheme=light",
    prepare: (page) => pillShot(page, [["Mic lost. Saving it", "transcribing"]]),
    // the transcribing label is one line with an ellipsis, so a 44-character label is cut in the 220 pt pill; ships once it fits
    needs: [".ov-label", (page) => page.evaluate(() => { const l = document.querySelector(".ov-label"); return l.scrollWidth <= l.clientWidth + 1 || "label is cut off (" + l.scrollWidth + " > " + l.clientWidth + " px)"; })],
    clip: "#wn-wall",
    marks: [{ target: ".ov-capsule", title: "Your words are kept", sub: "A dropped microphone no longer loses the sentence", side: "below" }],
    pad: { bottom: 80 },
  },
  {
    id: "copy-failed-pill",
    alt: "The pill after a failed copy: it says the text was saved in History",
    url: "?view=overlays&scheme=light",
    prepare: (page) => pillShot(page, [[COPY_FAILED, "error"]]),
    needs: [".ov-label"],
    clip: "#wn-wall",
    marks: [{ target: ".ov-capsule", title: "A busy clipboard no longer loses text", sub: "With History on, it is saved there to copy", side: "below" }],
    pad: { bottom: 80 },
  },
  {
    id: "download-error",
    alt: "The Model tab after a failed download: a plain sentence says what happened and what to do",
    url: "?view=main&tab=model&scheme=light&h=680",
    prepare: async (page) => {
      await page.waitForFunction(() => typeof window.__emit === "function");
      await page.evaluate((error) => window.__emit("model-done", { id: "medium", ok: false, error }), DOWNLOAD_FAILED);
      // the toast repeats the sentence and covers the row; wait it out, then bring the row's own error into view
      await page.locator(".toast").waitFor({ state: "detached", timeout: 12000 });
      await page.locator(".model-error").scrollIntoViewIfNeeded();
      await page.locator(".model-error").evaluate((e) => e.scrollIntoView({ block: "center" }));
      await page.waitForTimeout(400);
    },
    needs: [".model-error"],
    clip: ".pv-window",
    marks: [{ target: ".model-error", title: "A sentence, then a next step", sub: "The saved part is kept, so a retry continues", side: "above" }],
  },
  // The three below wait for the UI lane; their selectors are the contract it must meet (adjust here if it names them differently).
  {
    id: "words",
    alt: "Settings, Words: replace what you say with how you want it written, and teach Whisper your names",
    url: "?view=main&tab=settings&scheme=light",
    prepare: async (page) => {
      await page.locator("text=Replacements").first().evaluate((el) => el.scrollIntoView({ block: "center" }));
      await page.waitForTimeout(300);
    },
    needs: ["text=Replacements"],
    clip: ".pv-window",
    marks: [{ target: "text=Replacements", title: "Say it, get it spelled your way", sub: "Names and terms come out right every time", side: "right" }],
  },
  {
    id: "notes-search",
    alt: "Notes search showing a snippet of the line that matched, so you find a note by what was said",
    url: "?view=main&tab=notes&scheme=light",
    prepare: async (page) => {
      await page.locator("input[aria-label='Search notes']").fill("region");
      await page.waitForTimeout(600);
    },
    needs: ["[class*=snippet]"],
    clip: ".pv-window",
    marks: [{ target: "[class*=snippet]", title: "Find a note by what was said", sub: "The matching line is shown under the title", side: "below" }],
  },
  {
    id: "download-cancel",
    alt: "A model download in progress with a Cancel button: stop it and resume later where it left off",
    url: "?view=main&tab=model&scheme=light&download=medium",
    prepare: async (page) => {
      await page.locator("button:text-is('Cancel')").first().evaluate((el) => el.scrollIntoView({ block: "center" }));
      await page.waitForTimeout(300);
    },
    needs: ["button:text-is('Cancel')"],
    clip: ".pv-window",
    marks: [{ target: "button:text-is('Cancel')", title: "Stop a download you started by mistake", sub: "It resumes later where it left off", side: "left" }],
  },
  {
    id: "whisper-base",
    alt: "The Model tab with Whisper Base, a 56 MB model for older or low-memory PCs",
    url: "?view=main&tab=model&scheme=light&version=0.16.0",
    prepare: (page) => centre(page, ".mrow:has-text('Base')"),
    needs: [".mrow:has-text('Base')"],
    clip: ".pv-window",
    marks: [{ target: ".mrow:has-text('Base')", title: "Whisper Base for older PCs", sub: "56 MB, runs on 2 GB of memory", side: "below" }],
  },
  {
    id: "insights-month",
    alt: "Insights: this month's words, active days and best day, with the change against last month, above a calendar of words per day",
    url: "?view=main&tab=insights&scheme=light&version=0.16.0",
    prepare: (page) => centre(page, ".group-title:has-text('so far')", "start"),
    needs: [".ins-card:has-text('Active days')", ".cal"],
    clip: ".pv-window",
    marks: [
      { target: ".ins-card:has-text('Active days')", title: "Your month so far", sub: "Compared with last month", side: "below" },
      { target: ".cal", title: "Every day for 26 weeks", sub: "Darker means more words", side: "below" },
    ],
  },
  {
    id: "where-you-dictate",
    alt: "Insights, Where you dictate: the five apps you dictate into most, by words",
    url: "?view=main&tab=insights&scheme=light&version=0.16.0",
    prepare: (page) => centre(page, ".apps-list"),
    needs: [".apps-list"],
    clip: ".pv-window",
    marks: [{ target: ".apps-list", title: "Where your words go", sub: "Only app names are kept; switch it off any time", side: "below" }],
  },
  {
    id: "notes-folders",
    alt: "Notes with folder chips above the list: pick a folder to see only its notes",
    url: "?view=main&tab=notes&scheme=light&folders=1&version=0.16.0",
    prepare: (page) => centre(page, ".note-folders"),
    needs: [".note-folders"],
    clip: ".pv-window",
    marks: [{ target: ".note-folders", title: "Folders for your notes", sub: "Pick one to see only its notes", side: "below" }],
  },
  {
    id: "edit-selection",
    alt: "Settings: the Edit selection shortcut. Select text anywhere, hold it and say how to change it",
    url: "?view=main&tab=settings&scheme=light&edit=on&summary=granite&version=0.17.0",
    prepare: (page) => centre(page, ".srow:has-text('Edit selection')"),
    needs: [".srow:has-text('Edit selection')"],
    clip: ".pv-window",
    marks: [{ target: ".srow:has-text('Edit selection')", title: "Rewrite any text by voice", sub: "\"Make this friendlier\", on your computer", side: "below" }],
  },
  {
    id: "spoken-commands",
    alt: "Settings: Spoken commands for new line, new paragraph and scratch that, and Say press enter to send",
    url: "?view=main&tab=settings&scheme=light&version=0.17.0",
    prepare: (page) => centre(page, ".srow:has-text('Spoken commands')"),
    needs: [".srow:has-text('Spoken commands')"],
    clip: ".pv-window",
    marks: [{ target: ".srow:has-text('Spoken commands')", title: "Say \"new line\" or \"scratch that\"", sub: "And \"press enter\" to send, if you turn it on", side: "below" }],
  },
  {
    id: "note-mute",
    alt: "A running note with Mute my mic: your side goes silent while the call keeps recording",
    url: "?view=main&tab=notes&scheme=light&version=0.17.0",
    prepare: async (page) => {
      await page.locator(".history-bar .btn-action", { hasText: "New Note" }).click();
      await page.waitForTimeout(250);
      await page.locator("dialog.dlg .btn-action", { hasText: "Continue" }).click();
      await page.waitForTimeout(500);
    },
    needs: [".note-live .note-mute"],
    clip: ".pv-window",
    marks: [{ target: ".note-live .note-mute", title: "Mute your side of a note", sub: "The call keeps recording", side: "below" }],
  },
  {
    id: "year-recap",
    alt: "Insights: Your 2026 in words, with words, active days, best month, longest streak and a bar for each month",
    url: "?view=main&tab=insights&scheme=light&insights=year&version=0.17.0",
    prepare: (page) => centre(page, ".year-card"),
    needs: [".year-card"],
    clip: ".pv-window",
    marks: [{ target: ".year-card", title: "Your year in words", sub: "December and January only", side: "below" }],
  },
  {
    id: "learn-from-fixes",
    alt: "Settings: Learn from my fixes is on, and Learned from your fixes lists cooper netties written as Kubernetes, with a trash button to forget it",
    url: "?view=main&tab=settings&scheme=light&learned=1&version=0.18.0",
    prepare: async (page) => {
      // the preview seeds a markup row for the escaping check; Forget it as a user would
      await page.locator(".learned-row:has-text('pria') button").click();
      await page.waitForTimeout(300);
      await centre(page, ".srow:has-text('Learn from my fixes')");
    },
    needs: [".srow:has-text('Learn from my fixes')", ".learned-row:has-text('Kubernetes')", (page) => page.locator(".learned-row").count().then((n) => n === 1 || n + " learned rows, expected 1")],
    clip: ".pv-window",
    marks: [
      { target: ".srow:has-text('Learn from my fixes')", title: "Fix a misheard word in two dictations", sub: "From then on it comes out right", side: "above" },
      { target: ".learned-row", title: "See what it learned", sub: "Forget one and it won't be learned again", side: "below" },
    ],
  },
];

// Draws the focus veil, outlines and label pills on the capture, in the page's own CSS pixels.
function annotationPage(dataUri, width, height, pad, marks) {
  const W = width + (pad.right || 0);
  const H = height + (pad.bottom || 0);
  return `<!doctype html><html><head><meta charset="utf-8"><style>
    html,body{margin:0;background:transparent}
    #c{position:relative;width:${W}px;height:${H}px;background:#f5f5f7;overflow:hidden;font-family:-apple-system,"SF Pro Text","Segoe UI",system-ui,sans-serif}
    #c img{position:absolute;left:0;top:0;width:${width}px;height:${height}px}
    svg{position:absolute;left:0;top:0}
    .pill{position:absolute;display:flex;align-items:center;gap:10px;padding:8px 14px 8px 8px;background:#fff;border:1px solid #d2d2d7;border-radius:999px;box-shadow:0 4px 14px rgba(0,0,0,.18);max-width:${Math.max(280, W - 24)}px}
    .num{flex:none;width:24px;height:24px;border-radius:50%;background:${ACCENT};color:#fff;font:700 13px/24px sans-serif;text-align:center}
    .t{font-size:14px;font-weight:600;line-height:1.25;color:#1d1d1f;white-space:nowrap}.s{font-size:12.5px;line-height:1.25;color:#515154;white-space:nowrap}
  </style></head><body><div id="c"><img src="${dataUri}"><svg id="sv" width="${W}" height="${H}"></svg>
  ${marks.map((m, i) => `<div class="pill" id="p${i}"><span class="num">${i + 1}</span><span><div class="t"></div>${m.sub ? '<div class="s"></div>' : ""}</span></div>`).join("")}
  <script>
    const marks = ${JSON.stringify(marks)};
    const sv = document.getElementById("sv");
    const NS = "http://www.w3.org/2000/svg";
    const rr = (r, p) => ({ x: r.x - p, y: r.y - p, w: r.w + 2 * p, h: r.h + 2 * p });
    // veil everything but the outlined boxes
    const boxes = marks.map((m) => rr(m.box, 6));
    let d = "M0 0H${W}V${H}H0Z";
    boxes.forEach((b) => { d += "M" + (b.x + 10) + " " + b.y + "H" + (b.x + b.w - 10) + "Q" + (b.x + b.w) + " " + b.y + " " + (b.x + b.w) + " " + (b.y + 10) + "V" + (b.y + b.h - 10) + "Q" + (b.x + b.w) + " " + (b.y + b.h) + " " + (b.x + b.w - 10) + " " + (b.y + b.h) + "H" + (b.x + 10) + "Q" + b.x + " " + (b.y + b.h) + " " + b.x + " " + (b.y + b.h - 10) + "V" + (b.y + 10) + "Q" + b.x + " " + b.y + " " + (b.x + 10) + " " + b.y + "Z"; });
    const veil = document.createElementNS(NS, "path");
    veil.setAttribute("d", d); veil.setAttribute("fill-rule", "evenodd"); veil.setAttribute("fill", "rgba(255,255,255,0.6)");
    // the veil covers the capture only, not the padded strip
    veil.setAttribute("clip-path", "inset(0 ${pad.right || 0}px ${pad.bottom || 0}px 0)");
    sv.appendChild(veil);
    marks.forEach((m, i) => {
      const b = boxes[i];
      const o = document.createElementNS(NS, "rect");
      o.setAttribute("x", b.x); o.setAttribute("y", b.y); o.setAttribute("width", b.w); o.setAttribute("height", b.h);
      o.setAttribute("rx", 10); o.setAttribute("fill", "none"); o.setAttribute("stroke", "${ACCENT}"); o.setAttribute("stroke-width", 2.5);
      sv.appendChild(o);
      const p = document.getElementById("p" + i);
      p.querySelector(".t").textContent = m.title;
      if (m.sub) p.querySelector(".s").textContent = m.sub;
      const pw = p.offsetWidth, ph = p.offsetHeight, gap = 14;
      let x = b.x, y = b.y;
      if (m.side === "below") { y = b.y + b.h + gap; x = b.x + b.w / 2 - pw / 2; }
      if (m.side === "above") { y = b.y - ph - gap; x = b.x + b.w / 2 - pw / 2; }
      if (m.side === "right") { x = b.x + b.w + gap; y = b.y + b.h / 2 - ph / 2; }
      if (m.side === "left") { x = b.x - pw - gap; y = b.y + b.h / 2 - ph / 2; }
      x = Math.max(8, Math.min(${W} - pw - 8, x));
      y = Math.max(8, Math.min(${H} - ph - 8, y));
      p.style.left = x + "px"; p.style.top = y + "px";
    });
  </script></div></body></html>`;
}

const only = new Set(process.argv.slice(2));
fs.mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ executablePath: CHROME, headless: true });
const done = [];
const pending = [];
for (const shot of SHOTS) {
  if (only.size && !only.has(shot.id)) continue;
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2, colorScheme: "light", reducedMotion: "reduce" });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(PREVIEW + shot.url);
  await page.waitForTimeout(500);
  if (shot.prepare) await shot.prepare(page);
  const missing = [];
  for (const need of shot.needs) {
    if (typeof need === "function") {
      const verdict = await need(page);
      if (verdict !== true) missing.push(verdict);
    } else if (!(await page.locator(need).first().isVisible().catch(() => false))) missing.push(need);
  }
  if (missing.length) {
    console.log(`pending ${shot.id}: not ready (${missing.join(", ")})`);
    pending.push(shot.id);
    await ctx.close();
    continue;
  }
  const clipBox = await page.locator(shot.clip).first().boundingBox();
  const marks = [];
  for (const m of shot.marks) {
    const box = await page.locator(m.target).first().boundingBox();
    marks.push({ ...m, box: { x: box.x - clipBox.x, y: box.y - clipBox.y, w: box.width, h: box.height } });
  }
  const raw = await page.locator(shot.clip).first().screenshot();
  const pad = shot.pad || {};
  const html = annotationPage("data:image/png;base64," + raw.toString("base64"), clipBox.width, clipBox.height, pad, marks);
  const out = await ctx.newPage();
  await out.setContent(html);
  await out.waitForTimeout(200);
  fs.writeFileSync(path.join(OUT, shot.id + ".png"), await out.locator("#c").screenshot());
  console.log(`wrote docs/site/whats-new/${shot.id}.png` + (errors.length ? "  page errors: " + errors.join("; ") : ""));
  done.push(shot.id);
  await ctx.close();
}
await browser.close();
console.log(`done: ${done.join(", ") || "none"}; pending: ${pending.join(", ") || "none"}`);
