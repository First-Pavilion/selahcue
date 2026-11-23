// Remote Control surface (Design 2.0, Figma 359:124). Pair phones/tablets as controllers over the
// LAN, approve a pending pair request with a role, and manage paired devices (role · last seen ·
// status · revoke). Self-contained (the surface is registered in app.js's APP_SURFACES; nav +
// ⌘⇧R are handled there). Loaded after app.js.
//
// DATA: live Tauri commands to the host output window's pairing/session/RBAC service (86ajxer8n) —
// remote_snapshot / remote_approve / remote_deny / remote_revoke / remote_set_role / remote_new_code.
// A local model mirrors confirmed host snapshots; mutation controls wait for the host's answer
// before changing that model. A bounded poll picks up new pair attempts. With no host
// connected (the stand-alone demo, or an older host) the surface simply shows no devices.
// Roles are the REAL selahcue-lan RBAC roles; a remotely-paired device is capped at Producer
// (Operator is refused by the host), so the assignable roles are Producer/Assistant/Viewer.
(function () {
  "use strict";
  var root = document.getElementById("surface-remote");
  if (!root) return;

  // Every role (for labels/colours) + the subset a remote device may be assigned (no Operator —
  // the host clamps it, so we never offer it).
  var ROLES = [
    { id: "operator", label: "Operator", cls: "rc-role-operator" },
    { id: "producer", label: "Producer", cls: "rc-role-producer" },
    { id: "assistant", label: "Assistant", cls: "rc-role-assistant" },
    { id: "viewer", label: "Viewer", cls: "rc-role-viewer" },
  ];
  var ROLE_BY = {};
  ROLES.forEach(function (r) { ROLE_BY[r.id] = r; });
  var ASSIGNABLE = ROLES.filter(function (r) { return r.id !== "operator"; });
  var DEFAULT_ROLE = "producer";
  var STATUS = {
    online: { label: "Online", cls: "rc-status-online" },
    idle: { label: "Idle", cls: "rc-status-idle" },
    offline: { label: "Offline", cls: "rc-status-offline" },
  };
  var CODE_TTL = 120000; // fallback if the host doesn't report an expiry

  // Tauri IPC (absent when opened outside the shell — the surface then stays empty).
  var INVOKE =
    (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) || null;
  function invoke(cmd, args) {
    if (!INVOKE) return Promise.reject(new Error("no host connection"));
    return INVOKE(cmd, args || {});
  }

  // --- local model (mirrors the host snapshot) ---
  var state = { code: null, pending: [], devices: [] };
  var mutationPending = false;

  // ---------- helpers ----------
  function el(tag, cls, txt) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (txt != null) e.textContent = txt;
    return e;
  }
  function announce(msg) {
    var live = document.getElementById("rc-live");
    if (live) live.textContent = msg;
  }

  // Map the host's wire views onto the local rows/cards.
  function humanizeSeen(secs) {
    secs = secs || 0;
    if (secs < 5) return "just now";
    if (secs < 60) return secs + "s ago";
    if (secs < 3600) return Math.floor(secs / 60) + " min ago";
    return Math.floor(secs / 3600) + "h ago";
  }
  function statusFor(secs) {
    secs = secs || 0;
    if (secs < 30) return "online";
    if (secs < 300) return "idle";
    return "offline";
  }
  function mapDevice(d) {
    return {
      id: d.device_id,
      name: d.name || "(unnamed device)",
      meta: (d.platform || "controller") + (d.pinned ? " · pinned" : ""),
      role: d.role,
      seen: humanizeSeen(d.idle_secs),
      status: statusFor(d.idle_secs),
    };
  }
  function mapPending(p) {
    return {
      id: p.device_id,
      name: p.name || "(unnamed device)",
      platform: p.platform || "",
      role: DEFAULT_ROLE,
    };
  }
  // Replace the local model from a host snapshot, preserving the operator's in-progress role
  // choice for any request that is still pending.
  function applySnapshot(snap) {
    if (!snap) return;
    state.devices = (snap.devices || [])
      .filter(function (d) { return d.role !== "operator"; }) // hide operator consoles, not controllers
      .map(mapDevice);
    var prevRole = {};
    state.pending.forEach(function (p) { prevRole[p.id] = p.role; });
    state.pending = (snap.pending || []).map(function (p) {
      var m = mapPending(p);
      if (prevRole[m.id]) m.role = prevRole[m.id];
      return m;
    });
    var error = document.getElementById("rc-action-error");
    if (error) error.hidden = true;
    render();
  }
  function loadSnapshot() {
    return invoke("remote_snapshot").then(applySnapshot).catch(function () {
      /* no host / demo mode — leave the (empty) model as-is */
    });
  }
  // A transport error may mean the host applied the action but its reply was lost. Keep the
  // last confirmed model, visibly label the uncertainty and try one authoritative resync. The
  // warning survives a second failure; a later successful snapshot clears it. Never expose raw
  // IPC errors here (Tauri may reject with a string rather than an Error).
  function showUnconfirmed() {
    var error = document.getElementById("rc-action-error");
    if (error) error.hidden = false;
    announce("Change not confirmed by the host. Showing the last confirmed device state.");
  }
  function reconcile() {
    showUnconfirmed();
    return loadSnapshot();
  }
  // The host deliberately resolves snapshots for no-ops too (for example a full session
  // registry or a target another operator already removed). A reply alone is not a receipt.
  function mutationConfirmed(cmd, args, snap) {
    if (!snap || !Array.isArray(snap.devices) || !Array.isArray(snap.pending)) return false;
    var device = snap.devices.find(function (d) { return d.device_id === args.deviceId; });
    var pending = snap.pending.some(function (p) { return p.device_id === args.deviceId; });
    if (cmd === "remote_approve") return !pending && !!device && device.role === args.role;
    // A vanished request might have been approved elsewhere. Do not say Denied while paired.
    if (cmd === "remote_deny") return !pending && !device;
    if (cmd === "remote_revoke") return !device;
    if (cmd === "remote_set_role") return !!device && device.role === args.role;
    return false;
  }
  function mutate(cmd, args, success) {
    if (mutationPending) return;
    mutationPending = true;
    announce("Waiting for the host to confirm the change.");
    render();
    return invoke(cmd, args).then(function (snap) {
      applySnapshot(snap);
      if (mutationConfirmed(cmd, args, snap)) announce(success);
      else showUnconfirmed();
    }).catch(reconcile).finally(function () {
      mutationPending = false;
      render();
    });
  }

  // Paint the REAL, scannable pairing QR the host minted. `qr` is `{ side, modules }` — a row-major
  // side×side grid of dark-module flags produced by the backend's tested encoder (the same one the
  // native output window uses) over the `selahcue://pair?host=…&port=…&pin=…&code=…` invite. A quiet
  // zone is added here. When the host supplies no invite (an older host, or one bound only to
  // loopback with no LAN), we say so rather than draw a fake code that a phone can't scan.
  function drawQR(qr) {
    var cv = document.getElementById("rc-qr");
    if (!cv || !cv.getContext) return;
    var ctx = cv.getContext("2d");
    var W = cv.width;
    ctx.fillStyle = "#ffffff"; ctx.fillRect(0, 0, W, W);
    if (!qr || !qr.side || !qr.modules || qr.modules.length !== qr.side * qr.side) {
      ctx.fillStyle = "#6b7280";
      ctx.textAlign = "center"; ctx.textBaseline = "middle";
      ctx.font = "13px system-ui, -apple-system, sans-serif";
      ctx.fillText("Scan the code shown on the", W / 2, W / 2 - 9);
      ctx.fillText("output window to pair a device", W / 2, W / 2 + 9);
      return;
    }
    var quiet = 4, n = qr.side + quiet * 2, m = W / n;
    ctx.fillStyle = "#0b0d12";
    for (var y = 0; y < qr.side; y++) {
      for (var x = 0; x < qr.side; x++) {
        if (!qr.modules[y * qr.side + x]) continue;
        var px = Math.floor((x + quiet) * m), py = Math.floor((y + quiet) * m);
        // Overshoot to the next module's edge so anti-aliasing leaves no white seams between cells.
        ctx.fillRect(px, py, Math.ceil((x + quiet + 1) * m) - px, Math.ceil((y + quiet + 1) * m) - py);
      }
    }
  }

  // Ask the host to mint a fresh single-use code + fingerprint.
  function genCode() {
    return invoke("remote_new_code")
      .then(function (r) {
        var code = (r && r.code) || "";
        var fp = (r && r.fingerprint) || code;
        var ttl = r && r.expires_in_secs ? r.expires_in_secs * 1000 : CODE_TTL;
        state.code = { code: code, fp: fp, uri: (r && r.uri) || null, expiresAt: Date.now() + ttl };
        drawQR(r && r.qr);
        var fpEl = document.getElementById("rc-fp");
        if (fpEl) {
          // Show a readable prefix; the full host cert fingerprint is on hover. (The automatic
          // TLS-pin check is the real protection; this human check is belt-and-suspenders.)
          fpEl.textContent = fp.length > 23 ? fp.slice(0, 23) + "…" : fp;
          fpEl.setAttribute("title",
            "Host TLS-certificate fingerprint — approve a device only if it shows this same value:\n" + fp);
        }
        tickCountdown();
        renderPending();
      })
      .catch(function (e) { announce("Could not generate a pairing code — " + e.message); });
  }

  // ---------- countdown (single bounded interval) ----------
  var cdTimer = null;
  function tickCountdown() {
    var c = state.code; if (!c) return;
    var exp = document.getElementById("rc-expiry");
    var txt = document.getElementById("rc-expiry-txt");
    if (!exp || !txt) return;
    var ms = c.expiresAt - Date.now();
    if (ms <= 0) { exp.classList.add("rc-expired"); txt.textContent = "Single-use · code expired — generate a new one"; return; }
    exp.classList.remove("rc-expired");
    var s = Math.ceil(ms / 1000), mm = Math.floor(s / 60), ss = ("0" + (s % 60)).slice(-2);
    txt.textContent = "Single-use · expires in " + mm + ":" + ss;
  }

  // ---------- role picker (assignable roles only) ----------
  function roleSelect(current, ariaLabel, onChange) {
    var sel = document.createElement("select");
    sel.className = "rc-role " + (ROLE_BY[current] ? ROLE_BY[current].cls : "");
    sel.setAttribute("aria-label", ariaLabel);
    // Show the current role even if it is not assignable (defensive), then the assignable options.
    var opts = ASSIGNABLE.slice();
    if (current && !opts.some(function (r) { return r.id === current; }) && ROLE_BY[current]) {
      opts = [ROLE_BY[current]].concat(opts);
    }
    opts.forEach(function (r) {
      var o = document.createElement("option");
      o.value = r.id; o.textContent = r.label;
      if (r.id === current) o.selected = true;
      sel.appendChild(o);
    });
    sel.addEventListener("change", function () {
      sel.className = "rc-role " + (ROLE_BY[sel.value] ? ROLE_BY[sel.value].cls : "");
      onChange(sel.value);
    });
    return sel;
  }

  // ---------- render ----------
  function renderCount() {
    var n = document.getElementById("rc-count-n");
    if (n) n.textContent = String(state.devices.length);
  }

  function renderPending() {
    var host = document.getElementById("rc-pending");
    host.innerHTML = "";
    if (!state.pending.length) {
      host.appendChild(el("div", "rc-empty", "No pending requests. New pair attempts appear here for approval."));
      return;
    }
    state.pending.forEach(function (p) {
      var card = el("div", "rc-pending-card");
      card.appendChild(el("div", "rc-dev-ico", "📱"));
      var body = el("div", "rc-pending-body");
      body.appendChild(el("div", "rc-pending-name", p.name));
      body.appendChild(el("div", "rc-pending-sub",
        "wants to pair" + (p.platform ? " · " + p.platform : "") + " — approve only a device you recognize"));
      card.appendChild(body);
      var wrap = el("div", "rc-role-wrap");
      wrap.appendChild(el("span", "rc-role-lbl", "Role:"));
      wrap.appendChild(roleSelect(p.role, "Role for " + p.name, function (id) { p.role = id; }));
      card.appendChild(wrap);
      var ap = el("button", "rc-approve", "Approve");
      ap.type = "button";
      ap.setAttribute("aria-label", "Approve " + p.name);
      ap.addEventListener("click", function () { approve(p.id); });
      card.appendChild(ap);
      var dn = el("button", "rc-deny", "Deny");
      dn.type = "button";
      dn.setAttribute("aria-label", "Deny " + p.name);
      dn.addEventListener("click", function () { deny(p.id); });
      card.appendChild(dn);
      host.appendChild(card);
    });
  }

  // Revoking is a security action that disconnects a device at once, so it asks in the console's
  // modal confirm (pmConfirm, app.js) naming the device, like every other destructive action.
  function wireRevoke(btn, d) {
    btn.addEventListener("click", function () {
      if (typeof window.pmConfirm !== "function") return;
      window.pmConfirm({
        title: "Revoke “" + d.name + "”?",
        body: "The device is disconnected at once and has to be paired again to control this service.",
        confirmLabel: "Revoke",
        onConfirm: function () { removeDevice(d.id); },
      });
    });
  }

  function renderRows() {
    var host = document.getElementById("rc-rows");
    host.innerHTML = "";
    if (!state.devices.length) {
      host.appendChild(el("div", "rc-empty", "No devices paired yet — scan the code on a phone to add one."));
      renderCount();
      return;
    }
    state.devices.forEach(function (d) {
      var row = el("div", "rc-row"); row.setAttribute("role", "row");
      var c1 = el("div", "rc-cell rc-c-device rc-devcell"); c1.setAttribute("role", "cell");
      c1.appendChild(el("div", "rc-dev-ico", "📱"));
      var info = el("div", "rc-devinfo");
      info.appendChild(el("div", "rc-devname", d.name));
      info.appendChild(el("div", "rc-devmeta", d.meta));
      c1.appendChild(info); row.appendChild(c1);

      var c2 = el("div", "rc-cell rc-c-role"); c2.setAttribute("role", "cell");
      c2.appendChild(roleSelect(d.role, "Role for " + d.name, function (id) {
        setRole(d.id, id, d.name);
      }));
      row.appendChild(c2);

      var c3 = el("div", "rc-cell rc-c-seen"); c3.setAttribute("role", "cell");
      c3.appendChild(el("span", "rc-seen", d.seen)); row.appendChild(c3);

      var c4 = el("div", "rc-cell rc-c-status"); c4.setAttribute("role", "cell");
      var st = STATUS[d.status] || STATUS.offline;
      var pill = el("span", "rc-status " + st.cls);
      pill.appendChild(el("span", "rc-status-dot"));
      pill.appendChild(document.createTextNode(st.label));
      c4.appendChild(pill); row.appendChild(c4);

      var c5 = el("div", "rc-cell rc-c-act"); c5.setAttribute("role", "cell");
      var rv = el("button", "rc-revoke", "Revoke");
      rv.type = "button"; rv.setAttribute("aria-label", "Revoke " + d.name);
      wireRevoke(rv, d); c5.appendChild(rv); row.appendChild(c5);

      host.appendChild(row);
    });
    renderCount();
  }

  function render() {
    renderPending(); renderRows();
    root.setAttribute("aria-busy", mutationPending ? "true" : "false");
    root.querySelectorAll("#rc-pending button, #rc-pending select, #rc-rows button, #rc-rows select")
      .forEach(function (control) { control.disabled = mutationPending; });
  }

  // ---------- actions (keep confirmed state → host snapshot or visible uncertainty) ----------
  function approve(pendingId) {
    var i = state.pending.findIndex(function (p) { return p.id === pendingId; });
    if (i < 0) return;
    var p = state.pending[i];
    mutate("remote_approve", { deviceId: p.id, role: p.role },
      "Approved " + p.name + " as " + (ROLE_BY[p.role] ? ROLE_BY[p.role].label : p.role));
  }
  function deny(pendingId) {
    var i = state.pending.findIndex(function (p) { return p.id === pendingId; });
    if (i < 0) return;
    var p = state.pending[i];
    mutate("remote_deny", { deviceId: p.id }, "Denied " + p.name);
  }
  function removeDevice(id) {
    var i = state.devices.findIndex(function (d) { return d.id === id; });
    if (i < 0) return;
    var name = state.devices[i].name;
    mutate("remote_revoke", { deviceId: id }, "Revoked " + name);
  }
  function setRole(id, role, name) {
    mutate("remote_set_role", { deviceId: id, role: role },
      name + " is now " + (ROLE_BY[role] ? ROLE_BY[role].label : role));
  }

  // ---------- host-connection banner (RCD-008) ----------
  // Polls link_status (Tier 2 control-link state), NOT host_connected — Vera's performance review
  // (PR #98) found host_connected is a one-shot boolean over Backend::is_remote(), set once in
  // .setup() and never updated (main.rs: Backend has no interior mutability, build_backend() never
  // re-dials, AppState.backend is an immutable field). Polling it every 3s was a functional dead
  // end: the banner could show at boot and then NEVER change for the rest of the session, and it
  // could never react to a real mid-service disconnect. link_status IS genuinely live — app.js's
  // own #rcv-link control-link-loss card already polls it the same way (see currentLinkState()) —
  // driven by the real per-poll outcome of the 1Hz `view()` call (main.rs's `view` command records
  // link_error on every call). "connected" is the only state that hides the banner; "local" (no
  // host at all — the stand-alone/demo backend) and "disconnected" (a host that WAS linked and
  // dropped) both mean "pairing/device data can't be trusted right now", matching the banner's own
  // copy in index.html.
  function syncHostBanner(connected) {
    var banner = document.getElementById("rc-host-banner");
    // Fail SAFE, not open: only an explicit `true` hides the warning. Both existing call sites
    // already pass a strict boolean (`r === true` / `false`), so this is behaviorally identical
    // for them — but a future caller forwarding a raw, non-normalized value (undefined, null)
    // now shows the banner instead of silently hiding it (Sana, security review round 1).
    if (banner) banner.hidden = connected === true;
  }
  function checkHostConnection() {
    return invoke("link_status")
      .then(function (r) { syncHostBanner(!!r && r.state === "connected"); })
      .catch(function () { syncHostBanner(false); });
  }
  // Test-only hook (mirrors window.__resetSettingsAboutForTest/__resetSermonNoteDraftForTest):
  // lets a headless driver force an immediate recheck instead of waiting out the real 3s poll.
  window.__rcRecheckHostForTest = checkHostConnection;

  // ---------- link poll (single bounded interval, visible-surface only) ----------
  // Vera's review also found this interval had no visibility guard anywhere in the bundle (unlike
  // preservice.js's own tick(), which only does its work while `root.classList.contains("active")`
  // — the established pattern for a surface-scoped background poll in this codebase). Mirrors that
  // exact pattern: the timer itself is unconditional and cheap (one closure call every 3s for the
  // whole app lifetime), but the real work — loadSnapshot() and checkHostConnection() — only runs
  // while this surface is the one on screen.
  var pollTimer = null;
  var polling = false;
  // The settle promise of the most recent rcPoll() run that actually did its real work (null
  // until the first one). Production callers (rcActivate/pollTimer below) ignore rcPoll's return
  // value, so recording it here is purely additive. Exists so a headless driver can await the
  // EXACT async effect an indirectly-triggered activation kicked off (17tnw2ayz0m) — see
  // __rcActivationSettleForTest below.
  var lastPollSettle = null;
  function rcPoll() {
    if (!root.classList.contains("active")) return;
    // Re-entrancy guard (mirrors preservice.js's own `running` at preservice.js:330): without it,
    // activation (rcActivate, below) and the 3s tick landing near the same moment could both have
    // a loadSnapshot()/checkHostConnection() pair in flight at once, and an OLDER response settling
    // AFTER a newer one would silently overwrite fresher state with stale data. Reachable and
    // measured live, not theoretical (Vera, PR #98 review round 3). Self-clears once both calls
    // settle — neither currently rejects (both .catch internally), but allSettled stays correct if
    // that ever changes.
    if (polling) return;
    polling = true;
    lastPollSettle = Promise.allSettled([loadSnapshot(), checkHostConnection()]).then(function () { polling = false; });
    return lastPollSettle;
  }
  // Test-only hook (mirrors __rcRecheckHostForTest): lets a headless driver invoke the interval's
  // own callback directly, so the visibility guard above can be proven WITHOUT waiting out a real
  // 3s tick — call it while this surface is inactive and confirm no remote_snapshot/link_status
  // call follows.
  window.__rcPollForTest = rcPoll;
  // Real production wiring (Sana, PR #98 review): without this, the poll's real work only ran on
  // the next 3s tick — so a link that dropped while the operator was on another surface could
  // arrive at Remote Control to a populated (frozen) device table with no banner for up to 3s.
  // app.js's showSurface("remote") calls this on activation (mirrors pmActivate/psActivate/
  // planActivate/trActivate's own on-activation-refresh pattern for their surfaces). rcPoll's own
  // guard passes trivially here — app.js toggles the "active" class before calling any
  // surface-specific activation hook — so this reuses the exact same function rather than
  // duplicating "loadSnapshot(); checkHostConnection();" a third time.
  window.rcActivate = rcPoll;
  // Test-only hook (17tnw2ayz0m): the driver triggers this activation-on-nav-click INDIRECTLY (a
  // real click on a nav link, not a direct call to rcActivate/__rcPollForTest), so it has no
  // promise of its own to await for the visible effect (the host-link banner) to actually land.
  // Polling the banner's resulting DOM state against a fixed sleep budget instead (the file's own
  // `waitFor`) was found flaky on ubuntu-latest CI (~1-in-6) — the exact class of real/virtual-
  // time-alignment dependency this ticket's OWN earlier round (PR #98) already removed once for
  // checkHostConnection's real-3s-poll wait. This exposes the concrete promise instead, so the
  // driver can await the actual async effect rather than guess how long it takes.
  window.__rcActivationSettleForTest = function () { return lastPollSettle; };

  // ---------- init ----------
  var nc = document.getElementById("rc-newcode");
  if (nc) nc.addEventListener("click", function () { genCode().then(function () { announce("New pairing code generated"); }); });
  checkHostConnection();
  genCode();
  loadSnapshot();
  render();
  if (!cdTimer) cdTimer = setInterval(tickCountdown, 1000);
  // Poll for new pair attempts AND recheck the host link (bounded single interval — the banner
  // above needs to clear on its own once the output window comes up, with no manual refresh).
  if (!pollTimer) pollTimer = setInterval(rcPoll, 3000);
})();
