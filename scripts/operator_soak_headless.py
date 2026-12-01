#!/usr/bin/env python3
"""Bounded-memory gate for the operator webview under a soak-shaped drive (W8, 17tnw2bmxd7).

WHY THIS EXISTS. The W8 container soak of the installed Ubuntu .deb (scripts/soak.py, on main since
PR #484) drives the app over the LAN protocol about every 10 s: next/prev
slides, scripture, timers, clear/blackout, theme and stage changes. Over 5h15m the operator's
WebKitGTK web content process grew about +9.9 MiB/h after warm-up, while the operator's Rust
process and the output host stayed flat. The operator UI sees that drive only through its own 1 Hz
`view` poll (plus `detection_health` and `link_status`) and the `render_console` readback it
requests whenever a render-affecting field changes, so this gate reproduces that shape: the real
`dist/index.html` + `dist/*.js`, a mock host whose `view` follows the same command cycle as
soak.py, the app's own poll timers, and many thousands of updates in Chrome's virtual time.

WHAT IT ASSERTS, after a warm-up and a forced GC on both sides of the measured span:
  * the element count of the document stays within a small slack of the baseline (a DOM node
    appended per update and never removed);
  * listeners registered on the never-collected targets (window, document, documentElement, body)
    do not grow (a listener added per render);
  * live setInterval handles and pending setTimeout handles do not grow (a loop that multiplies);
  * the JS heap (`performance.memory.usedJSHeapSize`, precise, after `gc()`) grows by at most
    HEAP_GROWTH_LIMIT_BYTES across the span (an array, Map, log or closure cache that grows per
    update, which no DOM count sees);
and, as POSITIVE CONTROLS (so "flat" cannot mean "nothing ran"), that the poll really ran
(`view` calls), the console readback really ran and blitted (`render_console` calls, a canvas
whose pixels changed), the plan list was really rebuilt, and the soak's own visible changes
reached the DOM (a stage message, the stream screen card appearing and going again).

FIDELITY. This is Blink/V8, not WebKitGTK/JSC. A leak in the operator's own JS or DOM shows up in
both engines, so it is caught here; growth inside the engine (allocator, compositing, canvas
backing stores, the custom-scheme IPC transport) is not visible to it.

WHAT THE W8 INVESTIGATION FOUND (so the next reader does not redo it). The real web content
process reached ~330 MiB within 30 s of launch (that is start-up, not growth: the "8 MiB" first
sample predates page load), then grew ~9.8 MiB/h for five hours. The same dist/ and the same mock
host, run in a real WebKitGTK 2.52 webview under Xvfb at 8x speed for 30 min each:
  * accelerated compositing on (the default; GL through Mesa llvmpipe in a GPU-less container):
    +14 to +20 MiB per 1000 soak steps, with or without canvas blits;
  * WEBKIT_DISABLE_COMPOSITING_MODE=1: about 57 MiB total instead of ~270, and +0.6 +- 0.5 MiB per
    1000 steps, i.e. flat for the identical JS workload;
  * compositing on, NO driven updates at all (1 Hz poll only): still +11 MiB/h of wall clock.
The compositing-off A/B is the evidence: the same JS workload is flat without accelerated
compositing. Conclusion, and no more than that: the growth is in WebKitGTK's accelerated-compositing
path on software GL. It is NOT proven GPU-independent (no run on a real GPU), and it is not fixed:
installed apps on GPU-less Linux still grow ~10 MiB/h until a mitigation lands (W8 follow-up
17tnw2bmxd7; e.g. WEBKIT_DISABLE_COMPOSITING_MODE=1 when GL is software). The harness and data of
that A/B are not in the repo. This gate keeps only the UI side of the statement true.

LIMITS. The mock host answers `invoke` synchronously, so the slow-host / overlapping-poll path
is not exercised; readback frames are capped at 160 px wide (the app asks for up to 640 px);
SOAK-2 counts listeners only on window/document/documentElement/body (a per-render listener on a
persistent element is caught through the heap bound). The heap bound's detection floor is about
40 bytes per poll (1 MiB minus the ~230 KB engine residue, over ~20k polls).

Exit codes: 0 pass, 1 a check FAILed, 2 infra (Chrome crashed/timed out/no results), 3 Chrome
missing under SELAHCUE_HEADLESS_REQUIRE=1. A missing Chrome without REQUIRE is a LOUD skip (0).
SELAHCUE_OPERATOR_DIST points it at another dist/ (a mutated copy, for mutation testing).
SELAHCUE_SOAK_STEPS overrides the measured step count (default MEASURED_STEPS).
"""
import html
import json
import os
import re
import shutil
import sys

import headless_chrome

_REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DIST = os.environ.get("SELAHCUE_OPERATOR_DIST") or os.path.join(
    _REPO, "implementation", "desktop", "crates", "selahcue-operator", "dist"
)

# One soak.py step every STEP_SECONDS of (virtual) time, as in the real soak; the app's own 1 s
# poll runs about ten times between steps. 2000 measured steps is about 5h33m of soak time, a
# little more than the 5h15m (1893 steps) run that reported the growth.
STEP_SECONDS = 10
WARMUP_STEPS = 320  # about ten soak cycles: every path has run, been JIT-compiled and cached
MEASURED_STEPS = int(os.environ.get("SELAHCUE_SOAK_STEPS") or 2000)
# Bounds. Measured on a clean run (Chrome 153, this mock, 2000 steps = 20 060 polls and 1 333
# console readbacks): element delta 0 (+18 while the stream screen card is up; both samples are
# taken at a cycle boundary, with it removed), global listeners 0, intervals 0, pending timeouts
# 0, heap +230 KB. A heap snapshot diff of that residue (CDP, 1 000 -> 10 000 steps) is engine
# caches only: compiled code, V8's smi_string_cache (a fixed 64 KiB array) and the inspector's
# bounded console-message buffer — no object the app owns. The 1 MiB limit therefore catches any
# retention of about 40 bytes or more per poll (20 000 polls); the real webview grew about
# 1 KiB per poll. One retained 160x90 readback frame per change is 100+ MiB, far over it.
DOM_NODE_SLACK = 32
HEAP_GROWTH_LIMIT_BYTES = 1024 * 1024
_CHROME_TIMEOUT_S = 240

_RESULTS_RE = re.compile(r"RESULTS\n(.*?)\nDONE\((\d+)\)", re.S)


def find_chrome():
    env = os.environ.get("CHROME_BIN")
    if env is not None:
        if not env or not os.path.isfile(env) or not os.access(env, os.X_OK):
            raise ValueError("CHROME_BIN=%r must name an executable file" % env)
        return env
    for name in ("google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "chrome"):
        found = shutil.which(name)
        if found:
            return found
    for path in (
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ):
        if os.path.exists(path):
            return path
    return None


# The mock host. Installed in <head> BEFORE app.js, so the accounting wrappers see every
# registration the app makes. The host model follows soak.py's `Service.cycle_steps` command for
# command (same plan, same themes, stage templates, scriptures and per-cycle stage message text).
STUB = r"""
<script>
(function () {
  // ---- accounting: listeners on never-collected targets, intervals, pending timeouts ----
  var GLOBAL_LISTENERS = { live: 0 };
  window.__globalListeners = GLOBAL_LISTENERS;
  var origAdd = EventTarget.prototype.addEventListener;
  var origRem = EventTarget.prototype.removeEventListener;
  var reg = new WeakMap();
  function isGlobal(t) {
    return t === window || t === document || t === document.documentElement || t === document.body;
  }
  function key(type, opts) { return type + "|" + !!(opts === true || (opts && opts.capture)); }
  EventTarget.prototype.addEventListener = function (type, fn, opts) {
    if (fn && isGlobal(this)) {
      var m = reg.get(this); if (!m) { m = new Map(); reg.set(this, m); }
      var s = m.get(key(type, opts)); if (!s) { s = new Set(); m.set(key(type, opts), s); }
      if (!s.has(fn)) { s.add(fn); GLOBAL_LISTENERS.live++; }
    }
    return origAdd.call(this, type, fn, opts);
  };
  EventTarget.prototype.removeEventListener = function (type, fn, opts) {
    var m = reg.get(this);
    if (m) { var s = m.get(key(type, opts)); if (s && s.delete(fn)) GLOBAL_LISTENERS.live--; }
    return origRem.call(this, type, fn, opts);
  };
  var TIMERS = { intervals: 0, timeouts: 0 };
  window.__timers = TIMERS;
  var oSI = window.setInterval, oCI = window.clearInterval, oST = window.setTimeout, oCT = window.clearTimeout;
  var ivs = new Set(), tos = new Set();
  window.setInterval = function () { var id = oSI.apply(window, arguments); ivs.add(id); TIMERS.intervals = ivs.size; return id; };
  window.clearInterval = function (id) { ivs.delete(id); TIMERS.intervals = ivs.size; return oCI.call(window, id); };
  window.setTimeout = function (fn) {
    var rest = Array.prototype.slice.call(arguments, 1), id;
    var wrapped = typeof fn === "function"
      ? function () { tos.delete(id); TIMERS.timeouts = tos.size; return fn.apply(this, arguments); }
      : fn;
    id = oST.apply(window, [wrapped].concat(rest)); tos.add(id); TIMERS.timeouts = tos.size; return id;
  };
  window.clearTimeout = function (id) { tos.delete(id); TIMERS.timeouts = tos.size; return oCT.call(window, id); };

  // ---- the soak-shaped host ----
  var ITEMS = [
    { id: 1, kind: "song", title: "Amazing Grace", slide_count: 4 },
    { id: 2, kind: "scripture", title: "Reading: John 3:16-18", slide_count: 3, link: { kind: "scripture", reference: "John 3:16-18" } },
    { id: 3, kind: "announcement", title: "Welcome to our soak service", slide_count: 1 },
    { id: 4, kind: "announcement", title: "Pastor Jane Doe - Lead Pastor", slide_count: 1, theme: "lower-third" },
    { id: 5, kind: "song", title: "Holy, Holy, Holy", slide_count: 3 },
    { id: 6, kind: "media", title: "Offering video (placeholder, no file)", slide_count: 1 },
  ];
  var THEMES = ["classic", "high-contrast", "scripture-full", "song-center", "lower-third"];
  var STAGE_TEMPLATES = ["worship", "scripture", "timer-only"];
  var SCRIPTURE_STAGES = ["Psalm 23:1-3", "Romans 8:28", "Isaiah 40:31"];
  var H = {
    staged: null, stagedSlide: 0, live: null, liveSlide: 0, blackout: false,
    stagedScripture: null, liveScripture: null, timer: null, theme: "classic",
    stageTemplate: "worship", stageMessage: null, nextScreen: 1,
    screens: [
      { screen: "main", role: "main", enabled: true, deletable: false, theme: null },
      { screen: "stage", role: "stage", enabled: true, deletable: false, theme: null },
    ],
  };
  function now() { return Date.now() / 1000; }
  function timerSnap() {
    var t = H.timer; if (!t) return null;
    var el = t.elapsed + (t.running ? now() - t.since : 0);
    var rem = Math.max(0, Math.round(t.total - el));
    return { remaining_secs: rem, elapsed_secs: Math.round(el), total_secs: Math.round(t.total),
      time_up: rem === 0, warn: rem < 60, paused: !t.running, running: t.running };
  }
  function view() {
    return {
      plan_name: "Soak service",
      items: ITEMS.map(function (it, i) {
        var o = { id: it.id, kind: it.kind, title: it.title, slide_count: it.slide_count, is_live: H.live === i, is_staged: H.staged === i };
        if (it.link) o.link = it.link;
        if (it.theme) o.theme = it.theme;
        if (H.live === i) o.slide_index = H.liveSlide; else if (H.staged === i) o.slide_index = H.stagedSlide;
        return o;
      }),
      live_index: H.live, staged_index: H.staged, blackout: H.blackout, timer: timerSnap(),
      staged_scripture: H.stagedScripture, live_scripture: H.liveScripture, live_free_text: null,
      live_authored_id: null, cleared_layers: [],
      outputs: [{ role: "main", assigned: true, assigned_key: "d1", display: "Main", width: 1920, height: 1080 }],
      displays: [{ key: "d1", name: "Main", width: 1920, height: 1080 }],
      translations: ["KJV", "WEB", "ASV", "WEBBE", "DBY"],
      theme: H.theme, themes: THEMES.slice(), saved_themes: [], screen_themes: [],
      screens: JSON.parse(JSON.stringify(H.screens)),
      transcript: [], transcript_storage_health: null, partial_transcript: null, detections: [],
      stage_template: H.stageTemplate, stage_message: H.stageMessage,
      output_health: { held: false }, storage: null, session: null, ndi_available: false,
      publish: null, viewer: { role: "operator", can_edit_plan: true }, plan_templates: [],
      timers: [{ id: 1, name: "Sermon (main)", time_up_message: "TIME UP", time_up_behaviour: "show_message", selected: true }],
    };
  }
  // A small deterministic RGBA frame per (size, content) - the host's readback is a fresh string
  // on every call in the real app, so hand out a fresh copy each time too.
  function frame(w, h, seed) {
    var n = w * h * 4, b = new Uint8Array(n);
    for (var i = 0; i < n; i += 4) { b[i] = (seed * 37) & 255; b[i + 1] = (seed * 91 + (i >> 10)) & 255; b[i + 2] = 80; b[i + 3] = 255; }
    var s = ""; for (var j = 0; j < n; j += 8192) s += String.fromCharCode.apply(null, b.subarray(j, j + 8192));
    return { w: w, h: h, rgba: btoa(s) };
  }
  function seed() { return ((H.live || 0) * 7 + H.liveSlide * 3 + (H.blackout ? 11 : 0) + THEMES.indexOf(H.theme)) % 16; }
  function apply(c) {
    switch (c.cmd) {
      case "select_item": H.staged = ITEMS.findIndex(function (i) { return i.id === c.item_id; }); H.stagedSlide = 0; H.stagedScripture = null; break;
      case "go_live":
        if (H.stagedScripture) { H.liveScripture = H.stagedScripture; H.live = null; }
        else if (H.staged != null) { H.live = H.staged; H.liveSlide = H.stagedSlide; H.liveScripture = null; }
        break;
      case "stop_timer": H.timer = null; break;
      case "start_timer": H.timer = { total: c.seconds, elapsed: 0, since: now(), running: true }; break;
      case "pause_timer": if (H.timer && H.timer.running) { H.timer.elapsed += now() - H.timer.since; H.timer.running = false; } break;
      case "resume_timer": if (H.timer && !H.timer.running) { H.timer.since = now(); H.timer.running = true; } break;
      case "adjust_timer": if (H.timer) H.timer.total += c.delta_secs; break;
      case "set_theme": H.theme = c.name; break;
      case "set_stage_template": H.stageTemplate = c.template; break;
      case "set_stage_message": H.stageMessage = c.text || null; break;
      case "next":
        if (H.staged == null) H.staged = 0;
        if (H.stagedSlide + 1 < ITEMS[H.staged].slide_count) H.stagedSlide++;
        else if (H.staged + 1 < ITEMS.length) { H.staged++; H.stagedSlide = 0; }
        H.stagedScripture = null; break;
      case "previous":
        if (H.stagedSlide > 0) H.stagedSlide--;
        else if (H.staged > 0) { H.staged--; H.stagedSlide = ITEMS[H.staged].slide_count - 1; }
        H.stagedScripture = null; break;
      case "add_screen": H.screens.push({ screen: "stream-" + (H.nextScreen++), role: c.role, enabled: true, deletable: true, theme: null }); break;
      case "remove_screen": H.screens = H.screens.filter(function (s) { return s.screen !== c.screen; }); break;
      case "blackout": H.blackout = !!c.on; break;
      case "clear": H.live = null; H.liveScripture = null; break;
      case "stage_scripture": H.stagedScripture = c.reference; break;
    }
  }
  // soak.py `Service.cycle_steps`, command for command.
  function cycleSteps(c) {
    var steps = [[{ cmd: "select_item", item_id: 1 }], [{ cmd: "go_live" }],
      [{ cmd: "stop_timer" }, { cmd: "start_timer", seconds: 600 }]];
    var extras = {
      1: [{ cmd: "pause_timer" }], 2: [{ cmd: "resume_timer" }], 3: [{ cmd: "adjust_timer", delta_secs: 60 }],
      4: [{ cmd: "set_theme", name: THEMES[c % THEMES.length] }],
      5: [{ cmd: "set_stage_template", template: STAGE_TEMPLATES[c % STAGE_TEMPLATES.length] }],
      6: [{ cmd: "set_stage_message", text: "Soak cycle " + c + ": 5 minutes" }],
      7: [{ cmd: "adjust_timer", delta_secs: -30 }],
    };
    var total = ITEMS.reduce(function (a, i) { return a + i.slide_count; }, 0);
    for (var n = 1; n < total; n++) { steps.push([{ cmd: "next" }, { cmd: "go_live" }]); if (extras[n]) steps.push(extras[n]); }
    steps.push([{ cmd: "add_screen", role: "stream" }], [{ cmd: "blackout", on: true }], [{ cmd: "blackout", on: false }],
      [{ cmd: "clear" }], [{ cmd: "go_live" }], [{ cmd: "previous" }, { cmd: "go_live" }], [{ cmd: "previous" }, { cmd: "go_live" }],
      [{ cmd: "stage_scripture", reference: SCRIPTURE_STAGES[c % SCRIPTURE_STAGES.length] }, { cmd: "go_live" }],
      [{ cmd: "set_stage_message", text: "" }], [{ cmd: "_remove_virtual_screens" }], [{ cmd: "stop_timer" }],
      [{ cmd: "set_theme", name: "classic" }]);
    return steps;
  }
  var cycle = 0, queue = [], steps = 0;
  window.__soak = {
    step: function () {
      if (!queue.length) queue = cycleSteps(cycle++);
      queue.shift().forEach(function (c) {
        if (c.cmd === "_remove_virtual_screens") {
          H.screens.filter(function (s) { return s.deletable; }).forEach(function (s) { apply({ cmd: "remove_screen", screen: s.screen }); });
        } else apply(c);
      });
      steps++;
    },
    steps: function () { return steps; },
    atCycleStart: function () { return queue.length === 0; },
    host: H,
  };
  // Call counts only (never a log of calls: a gate for unbounded growth must not grow itself).
  var calls = {};
  window.__callCounts = calls;
  function answer(cmd, args) {
    switch (cmd) {
      case "view": return view();
      case "host_connected": return true;
      case "link_status": return { state: "connected" };
      case "detection_health": return { state: "idle" };
      case "render_console": {
        var w = Math.min((args && args.maxW) || 160, 160), h = Math.round((w * 9) / 16), s = seed();
        return { available: true, preview: frame(w, h, s + 1), live: frame(w, h, H.blackout ? 0 : s) };
      }
      case "render_screen": return { available: true, frame: frame(96, 54, seed()) };
      case "builtin_themes": return [];
      case "system_fonts": return ["Arial"];
      case "list_scripture_recall": return { history: [], favourites: [] };
      case "list_translations": return { translations: [{ code: "KJV", name: "King James Version", downloadable: false, available: true }] };
      case "deck_list": return [];
      case "remote_snapshot": return { devices: [], pending: [] };
      default: return null;
    }
  }
  window.__TAURI__ = {
    core: {
      // Every answer crosses a JSON round trip, as the real IPC response does (Tauri parses the
      // reply body): the app gets fresh objects and ordinary V8 heap strings on every call. A
      // string handed over directly (btoa's result) would be an EXTERNAL string that
      // usedJSHeapSize does not count, which made a retained-frame leak invisible to SOAK-5.
      invoke: function (cmd, args) {
        calls[cmd] = (calls[cmd] || 0) + 1;
        var v = answer(cmd, args);
        return Promise.resolve(JSON.parse(JSON.stringify(v === undefined ? null : v)));
      },
    },
    event: { listen: function () { return Promise.resolve(function () {}); } },
  };
})();
</script>
"""

DRIVER = r"""
<pre id="__soak_r"></pre>
<script>
(function () {
  var CFG = __CFG__;
  var R = [];
  function ok(c, m) { R.push((c ? "PASS: " : "FAIL: ") + m); }
  function elements() { return document.getElementsByTagName("*").length; }
  function heap() { return performance.memory ? performance.memory.usedJSHeapSize : null; }
  function sample() {
    if (typeof gc === "function") { gc(); gc(); }
    return { nodes: elements(), heap: heap(), listeners: window.__globalListeners.live,
             intervals: window.__timers.intervals, timeouts: window.__timers.timeouts };
  }
  function liveCanvasSig() {
    var cv = document.getElementById("live-canvas");
    if (!cv || !cv.width) return null;
    var d = cv.getContext("2d").getImageData(0, 0, 1, 1).data;
    return d[0] + "," + d[1] + "," + d[2];
  }
  // Positive-control observations, sampled after each step (cheap reads only).
  var seen = { stageMsg: false, streamCard: false, streamGone: false, canvasSigs: {}, planRebuilds: 0 };
  var planFirst = null;
  function observe() {
    var a = document.getElementById("stage-msg-active");
    if (a && !a.hidden && /Soak cycle \d+/.test(a.textContent)) seen.stageMsg = true;
    var stream = document.querySelector('#screens-list [data-screen^="stream-"]');
    if (stream) seen.streamCard = true; else if (seen.streamCard) seen.streamGone = true;
    var sig = liveCanvasSig(); if (sig) seen.canvasSigs[sig] = 1;
    var row = document.querySelector("#plan .item");
    if (row && row !== planFirst) { planFirst = row; seen.planRebuilds++; }
  }
  function waitForCycleStart(then) {
    // Measure only at a cycle boundary (the stream screen is removed, no blackout), so the two
    // samples compare the same visible state.
    if (window.__soak.atCycleStart()) then();
    else { window.__soak.step(); observe(); setTimeout(function () { waitForCycleStart(then); }, CFG.stepMs); }
  }
  function run(n, then) {
    var i = 0;
    (function next() {
      if (i >= n) return waitForCycleStart(then);
      window.__soak.step(); observe(); i++;
      setTimeout(next, CFG.stepMs);
    })();
  }
  function finish(base, end, calls0) {
    var calls = window.__callCounts;
    var d = function (k) { return (calls[k] || 0) - (calls0[k] || 0); };
    var steps = end.steps - base.steps;
    R.push("INFO: measured " + steps + " soak steps (" + (steps * CFG.stepMs / 1000 / 3600).toFixed(2) + " h of soak time); " +
      "view polls " + d("view") + ", render_console " + d("render_console") + ", plan rebuilds seen " + seen.planRebuilds);
    R.push("INFO: before to after: elements " + base.nodes + " to " + end.nodes + ", heap " + base.heap + " to " + end.heap +
      " bytes (" + (end.heap - base.heap) + "), global listeners " + base.listeners + " to " + end.listeners +
      ", intervals " + base.intervals + " to " + end.intervals + ", pending timeouts " + base.timeouts + " to " + end.timeouts);
    // Positive controls first: a flat reading means nothing unless the paths really ran.
    ok(steps >= CFG.steps, "SOAK-PC1: the driver ran " + steps + " soak steps (wanted >= " + CFG.steps + ")");
    ok(d("view") >= steps * 8, "SOAK-PC2: the app's own 1 Hz view poll ran (" + d("view") + " polls for " + steps + " steps)");
    ok(d("render_console") >= steps / 2, "SOAK-PC3: the console readback ran on content changes (" + d("render_console") + " render_console calls)");
    ok(Object.keys(seen.canvasSigs).length >= 3, "SOAK-PC4: the Live canvas was really blitted with changing frames (" + Object.keys(seen.canvasSigs).length + " distinct pixels)");
    ok(seen.planRebuilds >= steps / 4, "SOAK-PC5: the plan list was rebuilt as live/staged moved (" + seen.planRebuilds + " rebuilds)");
    ok(seen.stageMsg && seen.streamCard && seen.streamGone, "SOAK-PC6: soak changes reached the DOM (stage message " + seen.stageMsg + ", stream screen card added " + seen.streamCard + " and removed " + seen.streamGone + ")");
    ok(base.heap != null && typeof gc === "function", "SOAK-PC7: precise heap size and gc() are available (Chrome flags), so the heap bound is real");
    // The bounds.
    ok(end.nodes <= base.nodes + CFG.nodeSlack, "SOAK-1: element count bounded (" + base.nodes + " to " + end.nodes + ", slack " + CFG.nodeSlack + ")");
    ok(end.listeners <= base.listeners, "SOAK-2: no listener accumulates on window/document/body (" + base.listeners + " to " + end.listeners + ")");
    ok(end.intervals <= base.intervals, "SOAK-3: no setInterval loop multiplies (" + base.intervals + " to " + end.intervals + ")");
    ok(end.timeouts <= base.timeouts + 4, "SOAK-4: pending setTimeouts do not pile up (" + base.timeouts + " to " + end.timeouts + ")");
    ok(end.heap - base.heap <= CFG.heapLimit, "SOAK-5: JS heap growth bounded (" + (end.heap - base.heap) + " bytes over " + steps + " steps, limit " + CFG.heapLimit + ")");
    document.getElementById("__soak_r").textContent = "RESULTS\n" + R.join("\n") + "\nDONE(" + R.filter(function (l) { return !/^INFO/.test(l); }).length + ")";
  }
  var tries = 0;
  var boot = setInterval(function () {
    tries++;
    if ((window.__callCounts.view || 0) >= 2 && document.getElementById("live-canvas")) {
      clearInterval(boot);
      run(CFG.warmup, function () {
        var base = sample(); base.steps = window.__soak.steps();
        var calls0 = JSON.parse(JSON.stringify(window.__callCounts));
        // Re-arm the observations so the controls describe the measured span only.
        seen = { stageMsg: false, streamCard: false, streamGone: false, canvasSigs: {}, planRebuilds: 0 };
        run(CFG.steps, function () {
          var end = sample(); end.steps = window.__soak.steps();
          finish(base, end, calls0);
        });
      });
    } else if (tries > 200) {
      clearInterval(boot);
      document.getElementById("__soak_r").textContent = "RESULTS\nFAIL: app never booted\nDONE(1)";
    }
  }, 50);
})();
</script>
"""


def build_page():
    html = open(os.path.join(DIST, "index.html"), encoding="utf-8").read()
    cfg = {
        "stepMs": STEP_SECONDS * 1000, "warmup": WARMUP_STEPS, "steps": MEASURED_STEPS,
        "nodeSlack": DOM_NODE_SLACK, "heapLimit": HEAP_GROWTH_LIMIT_BYTES,
    }
    html = html.replace("<head>", '<head><base href="file://' + DIST + '/">', 1)
    html = html.replace("</head>", STUB + "</head>", 1)
    html = html.replace("</body>", DRIVER.replace("__CFG__", json.dumps(cfg)) + "</body>", 1)
    return html


def main():
    try:
        chrome = find_chrome()
    except ValueError as error:
        code = 3 if os.environ.get("SELAHCUE_HEADLESS_REQUIRE") == "1" else 2
        print("FAIL: %s (exit %d)" % (error, code))
        return code
    if chrome is None:
        msg = "no Chrome/Chromium found (set CHROME_BIN or install google-chrome)"
        if os.environ.get("SELAHCUE_HEADLESS_REQUIRE") == "1":
            print("FAIL: SELAHCUE_HEADLESS_REQUIRE=1 but " + msg)
            return 3
        print("=" * 68)
        print("!! WEBVIEW SOAK GATE SKIPPED — " + msg)
        print("!! (install Chrome or set CHROME_BIN to run it; CI runs it with REQUIRE=1)")
        print("=" * 68)
        return 0
    # Virtual time: the warm-up, the measured span and the cycle-boundary tails, plus margin.
    budget_ms = (WARMUP_STEPS + MEASURED_STEPS + 2 * 32 + 30) * STEP_SECONDS * 1000
    try:
        run = headless_chrome.run_headless_chrome(
            chrome, build_page(),
            ["--headless=new", "--disable-gpu", "--no-sandbox", "--window-size=1440,900",
             "--js-flags=--expose-gc", "--enable-precise-memory-info",
             "--virtual-time-budget=%d" % budget_ms],
            timeout=_CHROME_TIMEOUT_S)
    except OSError as error:
        print(headless_chrome.environment_error("headless Chrome using %r" % chrome, error))
        return 2
    if run.timed_out:
        print("FAIL: headless Chrome timed out (infra) after %.0fs" % run.elapsed)
        return 2
    m = _RESULTS_RE.search(run.stdout)
    if not m:
        print("NO RESULTS BLOCK (infra) — chrome exit %s" % headless_chrome.describe_exit(run.returncode))
        if run.stderr_tail.strip():
            print("  chrome stderr (tail):\n%s" % run.stderr_tail.strip())
        return 2
    body = html.unescape(m.group(1))
    print(body)
    fails = [line for line in body.splitlines() if line.startswith("FAIL")]
    print("\n=== webview soak gate: %s checks, %d FAIL ===" % (m.group(2), len(fails)))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
