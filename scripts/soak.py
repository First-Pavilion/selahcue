#!/usr/bin/env python3
"""SelahCue long-run soak harness: METRIC-003 (memory growth) and METRIC-001 (unintended blanks).

Standard library only. Runs on Windows, macOS and Linux against an INSTALLED app or a release
build. It drives the app through its real control surface (the pinned-TLS WebSocket LAN protocol
the operator console, the mobile controller and `make remote` use; credentials come from the
owner-only endpoint descriptor the output host publishes), samples every SelahCue process, and
checks the live output after every step that should show content.

Typical use (see docs/delivery/evidence/soak-runbook.md):

    python3 scripts/soak.py --app /usr/bin/selahcue-operator --duration 12h \
        --checkpoint soak.jsonl --report soak-report.json
    python3 scripts/soak.py --resume soak.jsonl            # continue after an interruption
    python3 scripts/soak.py --summarize soak.jsonl         # rebuild the report from a checkpoint
    python3 scripts/soak.py --self-test                    # maths + blank detection, with mutants

What it measures
----------------
* Memory, every --interval seconds, for every SelahCue process (the operator, the output host and
  the webview helpers the operator owns): resident set, private bytes (Linux: Private_Clean +
  Private_Dirty from smaps_rollup; Windows: PrivateUsage; macOS: physical footprint from vmmap),
  open file descriptors / handles and threads.
* Growth, per the ticket's definition of METRIC-003: (median of the LAST window - median of the
  SECOND window) / median of the SECOND window. The window is one hour for a run of 12 hours or
  longer; a shorter run scales it to duration/12 so the same shape (skip a warm-up window, compare
  the second with the last) applies, and the report says which window was used. The first window
  is warm-up and never enters the calculation.
* A least-squares slope over everything after the warm-up window, and the growth that slope implies
  over the measured span ("fitted growth"). A slow, steady leak that the two medians happen to
  miss still fails here.
* METRIC-001: after each step that should leave content on air, the harness reads the host's
  State (blackout flag) and the host's composited Live frame (GetConsoleThumbnails: the same
  pixels the operator's Live monitor shows) and counts a violation if the frame is blank. Clear
  and blackout are the only steps allowed to leave the output blank.

Exit status: 0 every target met; 1 a target failed; 2 usage or harness error; 3 inconclusive
(run shorter than asked, or the app restarted so there is no continuous series).
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import os
import platform
import re
import shutil
import signal
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCHEMA = "selahcue-soak/1"
PROTOCOL_VERSION = 2
GROWTH_TARGET_PCT = 5.0
# A thread or handle count whose last-window median exceeds the second-window median by more than
# this factor PLUS this absolute slack is reported as a leak (counts are small integers, so a pure
# ratio would trip on 4 -> 6 threads).
COUNT_LEAK_RATIO = 1.25
COUNT_LEAK_SLACK = 8
# Blank detection on the downscaled Live frame (96x54 by default).
THUMB_W, THUMB_H = 96, 54
DETAIL_DELTA = 24          # luminance distance from the dominant level that counts as "detail"
BLANK_DETAIL_FRACTION = 0.003  # below this share of detail pixels the frame is blank
BLACK_MEAN = 10            # mean luminance below this, with no detail, is black
MAX_EVIDENCE_PNGS = 25
PROCESS_PREFIXES = ("selahcue-operator", "selahcue-output", "SelahCue Operator")


class HarnessError(RuntimeError):
    pass


# ----------------------------------------------------------------------------------------------
# Pure maths (exercised by --self-test; keep these free of I/O)
# ----------------------------------------------------------------------------------------------

def median(values):
    data = sorted(values)
    n = len(data)
    if n == 0:
        raise ValueError("median of an empty series")
    mid = n // 2
    return float(data[mid]) if n % 2 else (data[mid - 1] + data[mid]) / 2.0


def window_seconds(duration_s):
    """One hour for a run of 12 hours or more; duration/12 for a shorter run (never under 1 s)."""
    return 3600.0 if duration_s >= 12 * 3600 else max(1.0, duration_s / 12.0)


def window_values(series, start, end):
    """Values whose elapsed time t satisfies start <= t < end. `series` is [(t, value), ...]."""
    return [v for t, v in series if start <= t < end and v is not None]


def growth_pct(series, span_s, window_s):
    """PRD/ticket growth: (median(last window) - median(second window)) / median(second window).

    `series` is [(elapsed_seconds, value)], `span_s` the measured span (the last window is
    [span - window, span]). Returns None when either window is empty or the run is too short for
    three windows (warm-up, second, last) to exist without overlapping the second.
    """
    if span_s < 3 * window_s:
        return None
    second = window_values(series, window_s, 2 * window_s)
    last = window_values(series, span_s - window_s, span_s + 1e-9)
    if not second or not last:
        return None
    base = median(second)
    if base <= 0:
        return None
    return (median(last) - base) / base * 100.0


def linear_slope(points):
    """Least-squares slope of [(x, y)]; None for fewer than two distinct x."""
    pts = [(float(x), float(y)) for x, y in points if y is not None]
    n = len(pts)
    if n < 2:
        return None
    mx = sum(x for x, _ in pts) / n
    my = sum(y for _, y in pts) / n
    sxx = sum((x - mx) ** 2 for x, _ in pts)
    if sxx == 0:
        return None
    return sum((x - mx) * (y - my) for x, y in pts) / sxx


def fitted_growth_pct(series, span_s, window_s):
    """Growth the post-warm-up linear fit implies across the post-warm-up span, as % of the
    second-window median. Catches a steady leak independently of the two medians."""
    after = [(t, v) for t, v in series if t >= window_s and v is not None]
    slope = linear_slope(after)
    second = window_values(series, window_s, 2 * window_s)
    if slope is None or not second or span_s <= window_s:
        return None, slope
    base = median(second)
    if base <= 0:
        return None, slope
    return slope * (span_s - window_s) / base * 100.0, slope


def count_leak(series, span_s, window_s):
    """True when a handle/thread count's last-window median outgrew the second window's."""
    if span_s < 3 * window_s:
        return None
    second = window_values(series, window_s, 2 * window_s)
    last = window_values(series, span_s - window_s, span_s + 1e-9)
    if not second or not last:
        return None
    return median(last) > median(second) * COUNT_LEAK_RATIO + COUNT_LEAK_SLACK


def luminance(r, g, b):
    return (299 * r + 587 * g + 114 * b) // 1000


def frame_stats(rgba, w, h):
    """Detail share, mean luminance, dominant level of an RGBA8 frame."""
    n = w * h
    if n <= 0 or len(rgba) < 4 * n:
        raise ValueError("frame is smaller than its stated size")
    hist = [0] * 256
    lums = bytearray(n)
    total = 0
    for i in range(n):
        o = 4 * i
        lum = luminance(rgba[o], rgba[o + 1], rgba[o + 2])
        lums[i] = lum
        hist[lum] += 1
        total += lum
    dominant = max(range(256), key=lambda k: hist[k])
    detail = sum(1 for lum in lums if abs(lum - dominant) > DETAIL_DELTA)
    return {"detail_fraction": detail / n, "mean_luma": total / n, "dominant_luma": dominant,
            "w": w, "h": h}


def is_blank(stats):
    return stats["detail_fraction"] < BLANK_DETAIL_FRACTION


def is_black(stats):
    return is_blank(stats) and stats["mean_luma"] < BLACK_MEAN


def classify_check(expect, stats, blackout_flag):
    """Verdict for one output check.

    expect: "content" (a step that must leave content on air), "black" (blackout), or "any"
    (clear, or a step that makes no promise about the frame). Returns one of
    "ok", "unintended_blank" (METRIC-001 violation), "blackout_not_black" (functional failure,
    not a blank), "unexpected_blackout" (content expected but the host reports blackout: an
    unintended blank as far as the audience is concerned).
    """
    if expect == "content":
        if blackout_flag:
            return "unexpected_blackout"
        return "unintended_blank" if is_blank(stats) else "ok"
    if expect == "black":
        return "ok" if (blackout_flag and is_black(stats)) else "blackout_not_black"
    return "ok"


METRIC_001_VERDICTS = ("unintended_blank", "unexpected_blackout")


def summarize_checks(checks):
    out = {"checks": 0, "content_checks": 0, "violations": 0, "blackout_failures": 0}
    for check in checks:
        out["checks"] += 1
        if check.get("expect") == "content":
            out["content_checks"] += 1
        verdict = check.get("verdict")
        if verdict in METRIC_001_VERDICTS:
            out["violations"] += 1
        elif verdict == "blackout_not_black":
            out["blackout_failures"] += 1
    return out


# ----------------------------------------------------------------------------------------------
# Checkpoint and report
# ----------------------------------------------------------------------------------------------

def load_checkpoint(path):
    records = []
    with open(path, "r", encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if not line:
                continue
            try:
                records.append(json.loads(line))
            except ValueError:
                # A line cut off by a crash or power loss: everything before it is still valid.
                continue
    if not records or records[0].get("type") != "meta" or records[0].get("schema") != SCHEMA:
        raise HarnessError(f"{path} is not a {SCHEMA} checkpoint")
    return records


def series_from(samples, key, role=None):
    """[(elapsed, value)] for one metric, either one role's value or the sum over all processes."""
    out = []
    for sample in samples:
        procs = sample.get("procs", [])
        chosen = [p for p in procs if role is None or p.get("role") == role]
        values = [p.get(key) for p in chosen]
        if not chosen or any(v is None for v in values):
            out.append((sample["elapsed"], None))
        else:
            out.append((sample["elapsed"], sum(values)))
    return out


def build_report(records):
    meta = records[0]
    samples = [r for r in records if r.get("type") == "sample"]
    checks = [r for r in records if r.get("type") == "check"]
    steps = [r for r in records if r.get("type") == "step"]
    events = [r for r in records if r.get("type") == "event"]
    segments = sorted({s.get("segment", 0) for s in samples}) or [0]
    last_segment = segments[-1]
    seg_samples = [s for s in samples if s.get("segment", 0) == last_segment]
    requested = float(meta["duration_s"])
    span = seg_samples[-1]["elapsed"] if seg_samples else 0.0
    total_elapsed = sum(max((s["elapsed"] for s in samples if s.get("segment", 0) == seg), default=0.0)
                        for seg in segments)
    window = window_seconds(requested)
    roles = sorted({p["role"] for s in seg_samples for p in s.get("procs", [])})
    primary = meta.get("primary_metric", "private")

    def metric_block(role):
        block = {}
        for key in ("rss", "private"):
            series = series_from(seg_samples, key, role)
            fitted, slope = fitted_growth_pct(series, span, window)
            values = [v for _, v in series if v is not None]
            block[key] = {
                "growth_pct": growth_pct(series, span, window),
                "fitted_growth_pct": fitted,
                "slope_bytes_per_hour": None if slope is None else slope * 3600.0,
                "first": values[0] if values else None, "last": values[-1] if values else None,
                "max": max(values) if values else None,
            }
        for key in ("fds", "threads"):
            series = series_from(seg_samples, key, role)
            values = [v for _, v in series if v is not None]
            block[key] = {"first": values[0] if values else None, "last": values[-1] if values else None,
                          "max": max(values) if values else None,
                          "leak": count_leak(series, span, window)}
        return block

    memory = {"total": metric_block(None)}
    for role in roles:
        memory[role] = metric_block(role)

    check_summary = summarize_checks(checks)
    controls = [r for r in records if r.get("type") == "control"]
    check_summary["detector_controls"] = len(controls)
    check_summary["detector_controls_detected"] = sum(1 for r in controls if r.get("detected"))
    crashes = [e for e in events if e.get("event") == "process_lost"]
    restarts = [e for e in events if e.get("event") == "app_launched" and e.get("segment", 0) > 0]
    step_errors = [s for s in steps if not s.get("ok")]

    reasons_fail, reasons_inconclusive = [], []
    metric3 = "pass"
    growth_fail = []
    gated = ["total"] + [r for r in ("operator", "output") if r in memory]
    for role in gated:
        block = memory[role][primary] if memory[role][primary]["growth_pct"] is not None else memory[role]["rss"]
        g, fg = block["growth_pct"], block["fitted_growth_pct"]
        if g is None:
            metric3 = "inconclusive"
            reasons_inconclusive.append(f"{role}: run too short for warm-up, second and last windows")
            continue
        if g >= GROWTH_TARGET_PCT:
            growth_fail.append(f"{role}: growth {g:.2f}% >= {GROWTH_TARGET_PCT}%")
        if fg is not None and fg >= GROWTH_TARGET_PCT:
            growth_fail.append(f"{role}: fitted growth {fg:.2f}% >= {GROWTH_TARGET_PCT}% (steady leak)")
        for key in ("fds", "threads"):
            if memory[role][key]["leak"]:
                growth_fail.append(f"{role}: {key} count grew between the second and last windows")
    # METRIC-003 is defined over 12 hours. A shorter run uses windows scaled to duration/12, whose
    # "second window" can still sit inside warm-up (caches, fonts, the scripture index filling), so
    # its numbers are indicative only and never decide the metric either way.
    if requested < float(meta.get("metric_min_duration_s", 12 * 3600)):
        metric3 = "inconclusive"
        reasons_inconclusive.append(
            f"run of {requested:.0f}s is shorter than the 12 h METRIC-003 definition: scaled-window growth is "
            "indicative only" + (f" (it would read: {'; '.join(growth_fail)})" if growth_fail else ""))
    elif growth_fail:
        metric3 = "fail"
        reasons_fail.extend(growth_fail)
    if metric3 == "pass" and span + window * 0.5 < requested:
        metric3 = "inconclusive"
        reasons_inconclusive.append(f"continuous span {span:.0f}s is shorter than the requested {requested:.0f}s")
    if len(segments) > 1:
        reasons_inconclusive.append("the app was relaunched during the run; growth uses the last continuous segment only")
        if metric3 == "pass":
            metric3 = "inconclusive"

    metric1 = "pass"
    if check_summary["violations"]:
        metric1 = "fail"
        reasons_fail.append(f"{check_summary['violations']} unintended output blank(s)")
    if check_summary["content_checks"] == 0:
        metric1 = "inconclusive"
        reasons_inconclusive.append("no content check ran, so the absence of blanks proves nothing")
    if controls and check_summary["detector_controls_detected"] < len(controls):
        metric1 = "inconclusive" if metric1 == "pass" else metric1
        reasons_inconclusive.append("a cleared output was not seen as blank: the blank detector is not reading the real frame")
    if crashes:
        metric1 = metric3 = "fail"
        reasons_fail.append(f"{len(crashes)} SelahCue process(es) disappeared during the run")
    if check_summary["blackout_failures"]:
        reasons_fail.append(f"{check_summary['blackout_failures']} blackout step(s) left the output visible")

    if reasons_fail:
        verdict = "fail"
    elif metric1 == "inconclusive" or metric3 == "inconclusive":
        verdict = "inconclusive"
    else:
        verdict = "pass"
    return {
        "schema": SCHEMA, "verdict": verdict,
        "metric_003": metric3, "metric_001": metric1,
        "reasons_fail": reasons_fail, "reasons_inconclusive": reasons_inconclusive,
        "requested_duration_s": requested, "continuous_span_s": span, "total_elapsed_s": total_elapsed,
        "segments": len(segments), "window_s": window,
        "window_definition": ("PRD hour windows" if window == 3600.0 else
                              f"scaled: duration/12 = {window:.1f}s (run shorter than 12 h)"),
        "primary_metric": primary, "samples": len(seg_samples), "memory": memory,
        "output_checks": check_summary, "steps": len(steps), "step_errors": len(step_errors),
        "step_error_examples": [{"step": s.get("step"), "error": s.get("error")} for s in step_errors[:10]],
        "events": [e for e in events if e.get("event") not in ("sample_skipped",)][:200],
        "host": meta.get("host"), "app": meta.get("app"), "started": meta.get("started"),
    }


def exit_code_for(report):
    return {"pass": 0, "fail": 1, "inconclusive": 3}[report["verdict"]]


def human_summary(report):
    mib = 1024 * 1024
    lines = [f"verdict: {report['verdict'].upper()}  METRIC-003: {report['metric_003']}  "
             f"METRIC-001: {report['metric_001']}",
             f"continuous span {report['continuous_span_s']:.0f}s of {report['requested_duration_s']:.0f}s "
             f"requested; window {report['window_s']:.1f}s ({report['window_definition']}); "
             f"{report['samples']} samples; {report['segments']} segment(s)"]
    for role, block in report["memory"].items():
        for key in ("private", "rss"):
            b = block[key]
            if b["last"] is None:
                continue
            g = "n/a" if b["growth_pct"] is None else f"{b['growth_pct']:+.2f}%"
            fg = "n/a" if b["fitted_growth_pct"] is None else f"{b['fitted_growth_pct']:+.2f}%"
            slope = "n/a" if b["slope_bytes_per_hour"] is None else f"{b['slope_bytes_per_hour'] / mib:+.2f} MiB/h"
            lines.append(f"  {role:16s} {key:8s} first {b['first'] / mib:8.1f} MiB  last {b['last'] / mib:8.1f} MiB  "
                         f"growth {g:>8s}  fitted {fg:>8s}  slope {slope}")
        lines.append(f"  {role:16s} fds {block['fds']['first']}->{block['fds']['last']} (max {block['fds']['max']})  "
                     f"threads {block['threads']['first']}->{block['threads']['last']} (max {block['threads']['max']})")
    c = report["output_checks"]
    lines.append(f"output checks {c['checks']} (content {c['content_checks']}), unintended blanks {c['violations']}, "
                 f"blackout failures {c['blackout_failures']}; detector controls {c.get('detector_controls_detected', 0)}/"
                 f"{c.get('detector_controls', 0)}; steps {report['steps']}, step errors {report['step_errors']}")
    for reason in report["reasons_fail"]:
        lines.append(f"FAIL: {reason}")
    for reason in report["reasons_inconclusive"]:
        lines.append(f"INCONCLUSIVE: {reason}")
    return "\n".join(lines)


# ----------------------------------------------------------------------------------------------
# Process sampling (Linux /proc, macOS ps/vmmap/lsof, Windows Toolhelp32/psapi)
# ----------------------------------------------------------------------------------------------

def role_for(name):
    base = os.path.basename(name).lower()
    if base.endswith(".exe"):
        base = base[:-4]
    if base.startswith("selahcue-operator") or base.startswith("selahcue operator"):
        return "operator"
    if base.startswith("selahcue-output"):
        return "output"
    if "webkitwebprocess" in base or "webcontent" in base:
        return "webview-content"
    if "webkitnetworkprocess" in base or base.endswith(".networking"):
        return "webview-network"
    if "msedgewebview2" in base:
        return "webview2"
    return base or "unknown"


def parse_proc_status(text):
    out = {}
    for line in text.splitlines():
        key, _, value = line.partition(":")
        value = value.strip()
        if key == "VmRSS":
            out["rss"] = int(value.split()[0]) * 1024
        elif key == "Threads":
            out["threads"] = int(value)
        elif key == "PPid":
            out["ppid"] = int(value)
        elif key == "Name":
            out["name"] = value
    return out


def parse_smaps_rollup(text):
    total = 0
    found = False
    for line in text.splitlines():
        key, _, value = line.partition(":")
        if key in ("Private_Clean", "Private_Dirty", "Private_Hugetlb"):
            total += int(value.split()[0]) * 1024
            found = True
    return total if found else None


_UNITS = {"": 1, "B": 1, "K": 1024, "KB": 1024, "M": 1024 ** 2, "MB": 1024 ** 2, "G": 1024 ** 3, "GB": 1024 ** 3}


def parse_vmmap_footprint(text):
    match = re.search(r"Physical footprint:\s+([0-9.]+)\s*([KMGB]{0,2})", text)
    if not match:
        return None
    return int(float(match.group(1)) * _UNITS[match.group(2).upper()])


class Sampler:
    """Finds and measures SelahCue processes. Tree-based when we launched the app."""

    def __init__(self, root_pid=None):
        self.root_pid = root_pid
        self.system = platform.system()

    # -- process table -------------------------------------------------------------------------
    def table(self):
        """[(pid, ppid, name)] for every process."""
        if self.system == "Linux":
            rows = []
            for entry in os.listdir("/proc"):
                if not entry.isdigit():
                    continue
                try:
                    status = parse_proc_status(Path(f"/proc/{entry}/status").read_text())
                    try:
                        exe = os.readlink(f"/proc/{entry}/exe")
                    except OSError:
                        exe = status.get("name", "")
                    rows.append((int(entry), status.get("ppid", 0), exe.replace(" (deleted)", "")))
                except (OSError, ValueError):
                    continue
            return rows
        if self.system == "Windows":
            return [(pid, ppid, name) for pid, ppid, name, _ in _win_processes()]
        out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,comm="], capture_output=True, text=True,
                             timeout=30).stdout
        rows = []
        for line in out.splitlines():
            parts = line.strip().split(None, 2)
            if len(parts) == 3 and parts[0].isdigit() and parts[1].isdigit():
                rows.append((int(parts[0]), int(parts[1]), parts[2]))
        return rows

    def find(self):
        rows = self.table()
        chosen = {}
        if self.root_pid:
            children = {}
            for pid, ppid, name in rows:
                children.setdefault(ppid, []).append((pid, name))
            names = {pid: name for pid, _, name in rows}
            if self.root_pid in names:
                stack = [(self.root_pid, names[self.root_pid])]
                while stack:
                    pid, name = stack.pop()
                    chosen[pid] = name
                    stack.extend(children.get(pid, []))
            return chosen
        # Attach mode: every SelahCue process on the machine, by executable name.
        for pid, _, name in rows:
            if os.path.basename(name).startswith(PROCESS_PREFIXES):
                chosen[pid] = name
        return chosen

    # -- per-process measures ------------------------------------------------------------------
    def measure(self, pid, name):
        record = {"pid": pid, "role": role_for(name), "name": os.path.basename(name),
                  "rss": None, "private": None, "fds": None, "threads": None}
        try:
            if self.system == "Linux":
                status = parse_proc_status(Path(f"/proc/{pid}/status").read_text())
                record["rss"] = status.get("rss")
                record["threads"] = status.get("threads")
                try:
                    record["private"] = parse_smaps_rollup(Path(f"/proc/{pid}/smaps_rollup").read_text())
                except OSError:
                    pass
                record["fds"] = len(os.listdir(f"/proc/{pid}/fd"))
            elif self.system == "Windows":
                record.update(_win_measure(pid))
            else:
                out = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True,
                                     timeout=30).stdout.strip()
                record["rss"] = int(out) * 1024 if out.isdigit() else None
                threads = subprocess.run(["ps", "-M", "-p", str(pid)], capture_output=True, text=True,
                                         timeout=30).stdout.splitlines()
                record["threads"] = max(0, len(threads) - 1) or None
                if shutil.which("lsof"):
                    fds = subprocess.run(["lsof", "-n", "-P", "-p", str(pid), "-F", "f"], capture_output=True,
                                         text=True, timeout=60).stdout.splitlines()
                    record["fds"] = sum(1 for line in fds if line.startswith("f")) or None
                if shutil.which("vmmap"):
                    vm = subprocess.run(["vmmap", "--summary", str(pid)], capture_output=True, text=True,
                                        timeout=120).stdout
                    record["private"] = parse_vmmap_footprint(vm)
        except (OSError, ValueError, subprocess.SubprocessError):
            record["error"] = "sample failed (process may have exited)"
        return record

    def sample(self):
        return [self.measure(pid, name) for pid, name in sorted(self.find().items())]


def _win_processes():
    import ctypes
    from ctypes import wintypes

    class PROCESSENTRY32W(ctypes.Structure):
        _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD),
                    ("th32ProcessID", wintypes.DWORD), ("th32DefaultHeapID", ctypes.c_size_t),
                    ("th32ModuleID", wintypes.DWORD), ("cntThreads", wintypes.DWORD),
                    ("th32ParentProcessID", wintypes.DWORD), ("pcPriClassBase", ctypes.c_long),
                    ("dwFlags", wintypes.DWORD), ("szExeFile", wintypes.WCHAR * 260)]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    snap = kernel32.CreateToolhelp32Snapshot(0x2, 0)  # TH32CS_SNAPPROCESS
    if snap in (None, wintypes.HANDLE(-1).value):
        raise OSError("CreateToolhelp32Snapshot failed")
    rows = []
    try:
        entry = PROCESSENTRY32W()
        entry.dwSize = ctypes.sizeof(PROCESSENTRY32W)
        ok = kernel32.Process32FirstW(snap, ctypes.byref(entry))
        while ok:
            rows.append((entry.th32ProcessID, entry.th32ParentProcessID, entry.szExeFile, entry.cntThreads))
            ok = kernel32.Process32NextW(snap, ctypes.byref(entry))
    finally:
        kernel32.CloseHandle(snap)
    return rows


def _win_measure(pid):
    import ctypes
    from ctypes import wintypes

    class PMC(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD),
                    ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                    ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                    ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                    ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
                    ("PrivateUsage", ctypes.c_size_t)]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    kernel32.OpenProcess.restype = wintypes.HANDLE
    handle = kernel32.OpenProcess(0x1000 | 0x0010, False, pid)  # QUERY_LIMITED_INFORMATION | VM_READ
    if not handle:
        handle = kernel32.OpenProcess(0x1000, False, pid)
    if not handle:
        raise OSError("OpenProcess failed")
    try:
        counters = PMC()
        counters.cb = ctypes.sizeof(PMC)
        out = {}
        if psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            out["rss"] = int(counters.WorkingSetSize)
            out["private"] = int(counters.PrivateUsage)
        count = wintypes.DWORD()
        if kernel32.GetProcessHandleCount(handle, ctypes.byref(count)):
            out["fds"] = int(count.value)
    finally:
        kernel32.CloseHandle(handle)
    for row_pid, _, _, threads in _win_processes():
        if row_pid == pid:
            out["threads"] = int(threads)
    return out


# ----------------------------------------------------------------------------------------------
# Control surface: pinned-TLS WebSocket, JSON protocol v2 (selahcue-lan)
# ----------------------------------------------------------------------------------------------

def endpoint_descriptor_path():
    sys.path.insert(0, str(HERE))
    try:
        import endpoint_path  # the repo's mirror of selahcue_lan::local_endpoint::resolve_dir
    finally:
        sys.path.pop(0)
    return Path(endpoint_path.resolve_dir()) / endpoint_path.NAME


class ControlLink:
    """One authenticated control connection. Never prints or logs the token."""

    def __init__(self, descriptor, timeout=20.0):
        self.descriptor = descriptor
        self.timeout = timeout
        self.sock = None
        self.next_id = 1
        self.role = None

    def connect(self):
        host, _, port = self.descriptor["addr"].rpartition(":")
        host = host.strip("[]")
        raw = socket.create_connection((host, int(port)), timeout=self.timeout)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        # Trust comes from the pin below (ADR-0009), not from a CA: compare the presented
        # end-entity certificate's SHA-256 with the descriptor's pin before sending anything.
        context.check_hostname = False
        context.verify_mode = ssl.CERT_NONE
        tls = context.wrap_socket(raw, server_hostname="localhost")
        der = tls.getpeercert(binary_form=True) or b""
        if not hmac.compare_digest(hashlib.sha256(der).hexdigest(), self.descriptor["pin"].lower()):
            tls.close()
            raise HarnessError("control server certificate does not match the endpoint pin")
        key = base64.b64encode(os.urandom(16)).decode()
        tls.sendall((f"GET / HTTP/1.1\r\nHost: localhost:{port}\r\nUpgrade: websocket\r\n"
                     f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = tls.recv(4096)
            if not chunk:
                raise HarnessError("control server closed during the WebSocket handshake")
            head += chunk
            if len(head) > 16384:
                raise HarnessError("oversized WebSocket handshake reply")
        status = head.split(b"\r\n", 1)[0]
        accept = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest())
        if b" 101 " not in status or accept not in head:
            raise HarnessError("control server refused the WebSocket upgrade")
        self.sock = tls
        self._buffer = head.split(b"\r\n\r\n", 1)[1]
        self._send_json({"hello": "auth", "v": PROTOCOL_VERSION, "device_id": self.descriptor["device"],
                         "token": self.descriptor["token"]})
        reply = self._recv_json()
        if reply.get("auth") != "granted":
            raise HarnessError(f"control server rejected the endpoint credentials ({reply.get('reason')})")
        self.role = reply.get("role")
        return self

    def close(self):
        if self.sock:
            try:
                self._send_frame(0x8, b"")
            except OSError:
                pass
            try:
                self.sock.close()
            except OSError:
                pass
        self.sock = None

    def _read_exact(self, n):
        while len(self._buffer) < n:
            chunk = self.sock.recv(max(65536, n - len(self._buffer)))
            if not chunk:
                raise HarnessError("control connection closed")
            self._buffer += chunk
        data, self._buffer = self._buffer[:n], self._buffer[n:]
        return data

    def _send_frame(self, opcode, payload):
        header = bytearray([0x80 | opcode])
        n = len(payload)
        if n < 126:
            header.append(0x80 | n)
        elif n < 65536:
            header.append(0x80 | 126)
            header += struct.pack("!H", n)
        else:
            header.append(0x80 | 127)
            header += struct.pack("!Q", n)
        mask = os.urandom(4)
        header += mask
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.sock.sendall(bytes(header) + masked)

    def _send_json(self, message):
        self._send_frame(0x1, json.dumps(message, separators=(",", ":")).encode())

    def _recv_json(self):
        parts = []
        while True:
            b0, b1 = self._read_exact(2)
            opcode, fin = b0 & 0x0F, b0 & 0x80
            n = b1 & 0x7F
            if n == 126:
                n = struct.unpack("!H", self._read_exact(2))[0]
            elif n == 127:
                n = struct.unpack("!Q", self._read_exact(8))[0]
            if n > 16 * 1024 * 1024:
                raise HarnessError("oversized control frame")
            mask = self._read_exact(4) if b1 & 0x80 else None
            payload = self._read_exact(n)
            if mask:
                payload = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
            if opcode == 0x9:
                self._send_frame(0xA, payload)
                continue
            if opcode == 0x8:
                raise HarnessError("control server closed the connection")
            if opcode in (0x1, 0x0):
                parts.append(payload)
                if fin:
                    return json.loads(b"".join(parts).decode())
            # binary / pong frames are ignored

    def command(self, command):
        request_id = self.next_id
        self.next_id += 1
        self._send_json({"v": PROTOCOL_VERSION, "request_id": request_id, "command": command})
        for _ in range(16):
            reply = self._recv_json()
            if "request_id" in reply and reply["request_id"] != request_id:
                continue
            return reply
        raise HarnessError("no reply for the request")


# ----------------------------------------------------------------------------------------------
# The service the soak plays
# ----------------------------------------------------------------------------------------------

SONG_1 = ("Amazing grace, how sweet the sound\nThat saved a wretch like me\n\n"
          "I once was lost, but now am found\nWas blind, but now I see\n\n"
          "'Twas grace that taught my heart to fear\nAnd grace my fears relieved\n\n"
          "How precious did that grace appear\nThe hour I first believed")
SONG_2 = ("Holy, holy, holy, Lord God Almighty\nEarly in the morning our song shall rise to Thee\n\n"
          "Holy, holy, holy, merciful and mighty\nGod in three persons, blessed Trinity\n\n"
          "Holy, holy, holy, though the darkness hide Thee\nThough the eye of sinful man Thy glory may not see")
THEMES = ("classic", "high-contrast", "scripture-full", "song-center", "lower-third")
STAGE_TEMPLATES = ("worship", "scripture", "timer-only")
SCRIPTURE_STAGES = ("Psalm 23:1-3", "Romans 8:28", "Isaiah 40:31")


class Service:
    """Builds the soak plan and yields the step cycle. Each step: (name, [commands], expect)."""

    def __init__(self, link_factory, log, evidence_dir, settle_s=0.4):
        self.link_factory = link_factory
        self.link = None
        self.log = log
        self.evidence_dir = evidence_dir
        self.settle_s = settle_s
        self.items = []
        self.cycle = 0
        self.evidence_written = 0
        self.timer_running = False

    def ensure_link(self):
        if self.link is None:
            self.link = self.link_factory()
        return self.link

    def send(self, command):
        """One command; reconnect once on a transport failure."""
        for attempt in (1, 2):
            try:
                return self.ensure_link().command(command)
            except (OSError, HarnessError, ValueError) as error:
                if self.link:
                    self.link.close()
                self.link = None
                self.log({"type": "event", "event": "reconnect", "attempt": attempt,
                          "cause": type(error).__name__})
                if attempt == 2:
                    raise
                time.sleep(1.0)
        raise HarnessError("unreachable")

    def operator_state(self):
        reply = self.send({"cmd": "get_operator_state"})
        if reply.get("event") != "operator_state":
            raise HarnessError(f"unexpected reply to get_operator_state: {reply.get('event')}")
        return reply["view"]

    def setup_plan(self):
        steps = [
            {"cmd": "new_plan", "name": "Soak service"},
            {"cmd": "add_item", "kind": "song", "title": "Amazing Grace", "content": SONG_1},
            {"cmd": "add_item", "kind": "scripture", "title": "Reading: John 3:16-18"},
            {"cmd": "add_item", "kind": "announcement", "title": "Welcome to our soak service"},
            {"cmd": "add_item", "kind": "announcement", "title": "Pastor Jane Doe - Lead Pastor"},
            {"cmd": "add_item", "kind": "song", "title": "Holy, Holy, Holy", "content": SONG_2},
            {"cmd": "add_item", "kind": "media", "title": "Offering video (placeholder, no file)"},
        ]
        for command in steps:
            self.expect_ack(command)
        view = self.operator_state()
        items = view.get("items", [])
        if len(items) != 6:
            raise HarnessError(f"plan setup produced {len(items)} items, expected 6")
        self.expect_ack({"cmd": "set_item_content", "item_id": items[1]["id"],
                         "link": {"kind": "scripture", "reference": "John 3:16-18"}})
        self.expect_ack({"cmd": "set_item_theme", "item_id": items[3]["id"], "theme": "lower-third"})
        self.refresh_items()
        self.log({"type": "event", "event": "plan_ready",
                  "items": [{"id": i["id"], "kind": i["kind"], "slides": i.get("slide_count") or 1} for i in self.items]})

    def refresh_items(self):
        self.items = self.operator_state().get("items", [])

    def expect_ack(self, command):
        reply = self.send(command)
        if reply.get("event") != "ack":
            raise HarnessError(f"{command['cmd']} was not acknowledged ({reply.get('event')}: {reply.get('reason')})")
        return reply

    def cycle_steps(self):
        """One service cycle, rebuilt each time from the host's plan view."""
        c = self.cycle
        self.cycle += 1
        steps = []
        first = self.items[0]["id"]
        total_slides = sum(int(i.get("slide_count") or 1) for i in self.items)
        steps.append(("select first item", [{"cmd": "select_item", "item_id": first}], "any"))
        steps.append(("go live", [{"cmd": "go_live"}], "content"))
        steps.append(("timer reset+start", [{"cmd": "stop_timer"}, {"cmd": "start_timer", "seconds": 600}], "content"))
        extras = {
            1: ("pause timer", [{"cmd": "pause_timer"}], "content"),
            2: ("resume timer", [{"cmd": "resume_timer"}], "content"),
            3: ("adjust timer +60", [{"cmd": "adjust_timer", "delta_secs": 60}], "content"),
            4: ("theme change", [{"cmd": "set_theme", "name": THEMES[c % len(THEMES)]}], "content"),
            5: ("stage template", [{"cmd": "set_stage_template", "template": STAGE_TEMPLATES[c % len(STAGE_TEMPLATES)]}], "content"),
            6: ("stage message", [{"cmd": "set_stage_message", "text": f"Soak cycle {c}: 5 minutes"}], "content"),
            7: ("timer adjust -30", [{"cmd": "adjust_timer", "delta_secs": -30}], "content"),
        }
        for n in range(1, total_slides):
            steps.append((f"next slide {n}", [{"cmd": "next"}, {"cmd": "go_live"}], "content"))
            if n in extras:
                steps.append(extras[n])
        steps.append(("second output: add virtual stream screen", [{"cmd": "add_screen", "role": "stream"}], "content"))
        steps.append(("blackout on", [{"cmd": "blackout", "on": True}], "black"))
        steps.append(("blackout off (restore)", [{"cmd": "blackout", "on": False}], "content"))
        steps.append(("clear", [{"cmd": "clear"}], "any"))
        steps.append(("restore after clear", [{"cmd": "go_live"}], "content"))
        steps.append(("previous slide", [{"cmd": "previous"}, {"cmd": "go_live"}], "content"))
        steps.append(("previous slide", [{"cmd": "previous"}, {"cmd": "go_live"}], "content"))
        steps.append(("stage scripture", [{"cmd": "stage_scripture", "reference": SCRIPTURE_STAGES[c % len(SCRIPTURE_STAGES)]},
                                          {"cmd": "go_live"}], "content"))
        steps.append(("stage output: clear message", [{"cmd": "set_stage_message", "text": ""}], "content"))
        steps.append(("second output: remove virtual screens", [{"cmd": "_remove_virtual_screens"}], "content"))
        steps.append(("timer stop", [{"cmd": "stop_timer"}], "content"))
        steps.append(("theme back to classic", [{"cmd": "set_theme", "name": "classic"}], "content"))
        return steps

    def run_step(self, name, commands, expect):
        replies = []
        ok, error = True, None
        expanded = []
        for command in commands:
            if command["cmd"] == "_remove_virtual_screens":
                screens = self.operator_state().get("screens", [])
                expanded.extend({"cmd": "remove_screen", "screen": sc["screen"]} for sc in screens if sc.get("deletable"))
            else:
                expanded.append(command)
        for command in expanded:
            reply = self.send(command)
            event = reply.get("event")
            replies.append(event if event != "denied" else f"denied:{reply.get('reason')}")
            # stop_timer with no running timer is a normal "reset" no-op; anything else denied is an error.
            if event == "denied" and command["cmd"] not in ("stop_timer",):
                ok, error = False, f"{command['cmd']} denied ({reply.get('reason')})"
            elif event not in ("ack", "denied"):
                ok, error = False, f"{command['cmd']} unexpected reply {event}"
        return ok, error, replies

    def check_output(self, label, expect):
        time.sleep(self.settle_s)
        state = self.send({"cmd": "get_state"})
        thumbs = self.send({"cmd": "get_console_thumbnails", "max_w": THUMB_W, "max_h": THUMB_H})
        live = thumbs.get("live")
        if state.get("event") != "state" or not live:
            return {"type": "check", "step": label, "expect": expect, "verdict": "unintended_blank"
                    if expect == "content" else "ok", "note": "host returned no live frame"}
        rgba = base64.b64decode(live["rgba"])
        stats = frame_stats(rgba, int(live["w"]), int(live["h"]))
        verdict = classify_check(expect, stats, bool(state.get("blackout")))
        record = {"type": "check", "step": label, "expect": expect, "verdict": verdict,
                  "blackout": bool(state.get("blackout")), "live_item": state.get("live_item"),
                  "detail": round(stats["detail_fraction"], 5), "mean_luma": round(stats["mean_luma"], 1)}
        if verdict != "ok" and self.evidence_dir and self.evidence_written < MAX_EVIDENCE_PNGS:
            self.evidence_written += 1
            path = Path(self.evidence_dir) / f"violation-{self.evidence_written:03d}.png"
            write_png(path, int(live["w"]), int(live["h"]), rgba)
            record["evidence"] = str(path)
        return record


def write_png(path, w, h, rgba):
    def chunk(kind, data):
        return struct.pack("!I", len(data)) + kind + data + struct.pack("!I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    rows = b"".join(b"\x00" + bytes(rgba[y * w * 4:(y + 1) * w * 4]) for y in range(h))
    data = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack("!IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).write_bytes(data)


# ----------------------------------------------------------------------------------------------
# Run loop
# ----------------------------------------------------------------------------------------------

def parse_duration(text):
    match = re.fullmatch(r"\s*([0-9]+(?:\.[0-9]+)?)\s*([smhd]?)\s*", str(text))
    if not match:
        raise argparse.ArgumentTypeError(f"bad duration {text!r} (use e.g. 600, 10m, 12h)")
    return float(match.group(1)) * {"": 1, "s": 1, "m": 60, "h": 3600, "d": 86400}[match.group(2)]


class Checkpoint:
    def __init__(self, path):
        self.path = Path(path)
        self.handle = open(self.path, "a", encoding="utf-8")

    def write(self, record):
        record.setdefault("t", round(time.time(), 3))
        self.handle.write(json.dumps(record, separators=(",", ":")) + "\n")
        self.handle.flush()
        try:
            os.fsync(self.handle.fileno())
        except OSError:
            pass

    def close(self):
        self.handle.close()


def isolated_environment(state_dir):
    env = dict(os.environ)
    for key in list(env):
        if key in ("OPENAI_API_KEY", "DEEPGRAM_API_KEY", "LD_PRELOAD", "LD_LIBRARY_PATH") or key.startswith("DYLD_"):
            env.pop(key)
    if platform.system() == "Linux":
        for key, name in (("XDG_CONFIG_HOME", "config"), ("XDG_DATA_HOME", "data"),
                          ("XDG_STATE_HOME", "state"), ("XDG_CACHE_HOME", "cache"),
                          ("XDG_RUNTIME_DIR", "runtime")):
            path = Path(state_dir).resolve() / name
            path.mkdir(parents=True, exist_ok=True)
            os.chmod(path, 0o700)
            env[key] = str(path)
    return env


def launch_app(app, env, log_path):
    log = open(log_path, "ab")
    kwargs = {"env": env, "stdout": log, "stderr": log, "stdin": subprocess.DEVNULL}
    if os.name == "posix":
        kwargs["start_new_session"] = True
    else:
        kwargs["creationflags"] = 0x00000200  # CREATE_NEW_PROCESS_GROUP
    return subprocess.Popen([str(app)], **kwargs)


def stop_app(proc, sampler):
    if proc is None:
        return
    pids = list(sampler.find())
    try:
        if os.name == "posix":
            os.killpg(proc.pid, signal.SIGTERM)
        else:
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    except (ProcessLookupError, OSError):
        pass
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        if os.name == "posix":
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
    for pid in pids:
        try:
            os.kill(pid, signal.SIGTERM)
        except OSError:
            pass


def wait_for_descriptor(path, previous_mtime, timeout_s):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        try:
            st = path.stat()
            if st.st_mtime != previous_mtime and st.st_size > 0:
                descriptor = json.loads(path.read_text())
                if all(k in descriptor for k in ("addr", "pin", "device", "token")):
                    return descriptor
        except (OSError, ValueError):
            pass
        time.sleep(0.5)
    raise HarnessError(f"no endpoint descriptor appeared within {timeout_s:.0f}s (is the output host running?)")


def run(args):
    resume = args.resume is not None
    checkpoint_path = Path(args.resume or args.checkpoint)
    if resume:
        records = load_checkpoint(checkpoint_path)
        meta = records[0]
        samples = [r for r in records if r.get("type") == "sample"]
        segment = 1 + max([r.get("segment", 0) for r in records if "segment" in r] or [0])
        done = sum(max((s["elapsed"] for s in samples if s.get("segment", 0) == seg), default=0.0)
                   for seg in {s.get("segment", 0) for s in samples})
        duration, interval = float(meta["duration_s"]), float(meta["interval_s"])
        step_interval = float(meta["step_interval_s"])
        app = meta.get("app")
        isolate = meta.get("isolate", False)
        report_path = args.report or meta.get("report")
    else:
        if checkpoint_path.exists() and checkpoint_path.stat().st_size > 0:
            raise HarnessError(f"{checkpoint_path} already exists; use --resume to continue it")
        duration, interval, step_interval = args.duration, args.interval, args.step_interval
        app = str(Path(args.app).resolve()) if args.app else None
        isolate = args.isolate
        report_path = args.report
        segment, done = 0, 0.0
    remaining = max(0.0, duration - done)
    # Absolute: XDG base directories must be absolute paths, and the app ignores relative ones
    # (it would silently fall back to the real home directory instead of the isolated state).
    checkpoint_path = checkpoint_path.resolve()
    run_dir = checkpoint_path.parent / (checkpoint_path.stem + ".d")
    run_dir.mkdir(parents=True, exist_ok=True)
    cp = Checkpoint(checkpoint_path)
    if not resume:
        cp.write({"type": "meta", "schema": SCHEMA, "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                  "duration_s": duration, "interval_s": interval, "step_interval_s": step_interval,
                  "app": app, "isolate": isolate, "report": str(report_path) if report_path else None,
                  "primary_metric": "private",
                  "host": {"system": platform.system(), "release": platform.release(),
                           "machine": platform.machine(), "python": platform.python_version(),
                           "cpus": os.cpu_count()}})
    stop = {"flag": False}

    def on_signal(signum, _frame):
        stop["flag"] = True
    signal.signal(signal.SIGTERM, on_signal)
    signal.signal(signal.SIGINT, on_signal)

    env = isolated_environment(run_dir / "state") if isolate else dict(os.environ)
    if isolate:
        # The real resolver, against the environment the app will see.
        saved = dict(os.environ)
        os.environ.clear()
        os.environ.update(env)
        try:
            descriptor_path = endpoint_descriptor_path()
        finally:
            os.environ.clear()
            os.environ.update(saved)
        if platform.system() == "Linux" and not str(descriptor_path).startswith(str((run_dir / "state").resolve())):
            raise HarnessError("--isolate did not take effect: the endpoint would resolve outside the run directory")
    else:
        descriptor_path = endpoint_descriptor_path()

    proc = None
    sampler = Sampler()
    try:
        previous = descriptor_path.stat().st_mtime if descriptor_path.exists() else None
        if app:
            proc = launch_app(app, env, run_dir / f"app-segment{segment}.log")
            sampler = Sampler(root_pid=proc.pid)
            cp.write({"type": "event", "event": "app_launched", "segment": segment, "pid": proc.pid})
        descriptor = wait_for_descriptor(descriptor_path, previous if app else None, args.startup_timeout)
        service = Service(lambda: ControlLink(descriptor).connect(), cp.write, run_dir / "evidence")
        link = service.ensure_link()
        cp.write({"type": "event", "event": "control_connected", "segment": segment, "role": link.role})
        if args.no_plan_setup:
            service.refresh_items()
        else:
            service.setup_plan()
        if not service.items:
            raise HarnessError("the plan is empty; nothing to drive")

        start = time.monotonic()
        next_sample = start
        next_step = start + 2.0
        queue = []
        known = {}
        last_expect = "any"
        while not stop["flag"]:
            now = time.monotonic()
            elapsed = now - start
            if elapsed >= remaining:
                break
            if now >= next_sample:
                procs = sampler.sample()
                current = {p["role"]: p["pid"] for p in procs if p["role"] in ("operator", "output")}
                for role, pid in known.items():
                    if current.get(role) != pid:
                        cp.write({"type": "event", "event": "process_lost", "segment": segment,
                                  "role": role, "pid": pid, "elapsed": round(elapsed, 1)})
                known.update(current)
                cp.write({"type": "sample", "segment": segment, "elapsed": round(elapsed, 2), "procs": procs})
                if last_expect == "content":
                    record = service.check_output("periodic watch", "content")
                    record.update(segment=segment, elapsed=round(elapsed, 1))
                    cp.write(record)
                next_sample += interval
                if proc is not None and proc.poll() is not None:
                    cp.write({"type": "event", "event": "process_lost", "segment": segment, "role": "operator",
                              "pid": proc.pid, "returncode": proc.returncode, "elapsed": round(elapsed, 1)})
                    break
            if now >= next_step:
                if not queue:
                    service.refresh_items()
                    queue = service.cycle_steps()
                name, commands, expect = queue.pop(0)
                ok, error, replies = service.run_step(name, commands, expect)
                cp.write({"type": "step", "segment": segment, "elapsed": round(elapsed, 1), "step": name,
                          "ok": ok, "error": error, "replies": replies})
                record = service.check_output(name, expect if ok else "any")
                record.update(segment=segment, elapsed=round(elapsed, 1))
                if ok and name == "clear":
                    # Positive control: the cleared output, judged as if content were expected,
                    # must read as blank, or the detector is not seeing the real frame.
                    record = dict(record, type="control",
                                  detected=classify_check("content", {"detail_fraction": record.get("detail", 1.0)},
                                                          False) == "unintended_blank")
                cp.write(record)
                last_expect = expect if ok else "any"
                next_step += step_interval
                if next_step < time.monotonic():
                    next_step = time.monotonic() + step_interval
            time.sleep(max(0.05, min(next_sample, next_step) - time.monotonic()))
        cp.write({"type": "event", "event": "stopped" if stop["flag"] else "completed",
                  "segment": segment, "elapsed": round(time.monotonic() - start, 1)})
        # A final sample at the end so the last window is populated.
        cp.write({"type": "sample", "segment": segment, "elapsed": round(time.monotonic() - start, 2),
                  "procs": sampler.sample()})
        if service.link:
            service.link.close()
    finally:
        if proc is not None and not args.leave_running:
            stop_app(proc, sampler)
        cp.close()
    report = build_report(load_checkpoint(checkpoint_path))
    if stop["flag"]:
        report["reasons_inconclusive"].append("interrupted; continue with --resume")
        if report["verdict"] == "pass":
            report["verdict"] = "inconclusive"
    emit_report(report, report_path)
    return exit_code_for(report)


def probe(args):
    """One-shot installed-app acceptance probe: launch, connect, present, blackout, restore, report.

    Prints one JSON object (no token, no pin) and exits 0 only if every step held."""
    with tempfile.TemporaryDirectory(prefix="selahcue-probe-") as tmp:
        env = isolated_environment(Path(tmp) / "state") if args.isolate else dict(os.environ)
        saved = dict(os.environ)
        os.environ.clear()
        os.environ.update(env)
        try:
            descriptor_path = endpoint_descriptor_path()
        finally:
            os.environ.clear()
            os.environ.update(saved)
        previous = descriptor_path.stat().st_mtime if descriptor_path.exists() else None
        proc = launch_app(Path(args.app).resolve(), env, Path(tmp) / "app.log")
        sampler = Sampler(root_pid=proc.pid)
        result = {"app": str(Path(args.app).resolve()), "steps": []}
        ok = True
        try:
            descriptor = wait_for_descriptor(descriptor_path, previous, args.startup_timeout)
            started = time.monotonic()
            service = Service(lambda: ControlLink(descriptor).connect(), lambda record: None, None)
            result["control_role"] = service.ensure_link().role
            service.setup_plan()
            for name, commands, expect in [
                    ("select first item", [{"cmd": "select_item", "item_id": service.items[0]["id"]}], "any"),
                    ("go live (present a slide)", [{"cmd": "go_live"}], "content"),
                    ("next slide + go live", [{"cmd": "next"}, {"cmd": "go_live"}], "content"),
                    ("stage output template", [{"cmd": "set_stage_template", "template": "scripture"}], "content"),
                    ("blackout on", [{"cmd": "blackout", "on": True}], "black"),
                    ("blackout off", [{"cmd": "blackout", "on": False}], "content"),
                    ("clear (detector positive control: must read as blank)", [{"cmd": "clear"}], "control"),
                    ("restore", [{"cmd": "go_live"}], "content")]:
                step_ok, error, replies = service.run_step(name, commands, expect)
                if expect == "control":
                    check = service.check_output(name, "content")
                    passed = step_ok and check["verdict"] == "unintended_blank"
                else:
                    check = service.check_output(name, expect)
                    passed = step_ok and check["verdict"] == "ok"
                ok = ok and passed
                result["steps"].append({"step": name, "pass": passed, "replies": replies, "error": error,
                                        "verdict": check["verdict"], "detail": check.get("detail"),
                                        "mean_luma": check.get("mean_luma"), "blackout": check.get("blackout")})
            view = service.operator_state()
            result["outputs"] = view.get("outputs", [])
            result["displays"] = view.get("displays", [])
            result["screens"] = [{k: sc.get(k) for k in ("screen", "role", "enabled")} for sc in view.get("screens", [])]
            result["seconds_to_first_slide_after_connect"] = round(time.monotonic() - started, 2)
            result["processes"] = [{k: p.get(k) for k in ("role", "name", "rss", "private", "threads", "fds")}
                                   for p in sampler.sample()]
            roles = {o.get("role") for o in result["outputs"]}
            result["second_output_reported"] = {"main", "stage"} <= roles
            ok = ok and result["second_output_reported"]
            if service.link:
                service.link.close()
        except (HarnessError, OSError, ValueError) as error:
            ok = False
            result["error"] = str(error)
        finally:
            stop_app(proc, sampler)
        result["pass"] = ok
        print(json.dumps(result, indent=2))
        return 0 if ok else 1


def emit_report(report, report_path):
    text = human_summary(report)
    print(text)
    if report_path:
        Path(report_path).write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        Path(str(report_path) + ".txt").write_text(text + "\n", encoding="utf-8")


# ----------------------------------------------------------------------------------------------
# Self-test: the maths and the blank detector, plus mutants that each must turn the suite red
# ----------------------------------------------------------------------------------------------

def _frame(w, h, bg, blocks=()):
    data = bytearray(bytes(bg) * (w * h))
    for (x0, y0, x1, y1, colour) in blocks:
        for y in range(y0, y1):
            for x in range(x0, x1):
                o = 4 * (y * w + x)
                data[o:o + 4] = bytes(colour)
    return bytes(data)


def _synthetic_records(values_by_t, duration, extra=()):
    records = [{"type": "meta", "schema": SCHEMA, "duration_s": duration, "interval_s": 1,
                "step_interval_s": 1, "primary_metric": "private", "metric_min_duration_s": 0}]
    for t, value in values_by_t:
        records.append({"type": "sample", "segment": 0, "elapsed": t, "procs": [
            {"pid": 1, "role": "operator", "rss": value, "private": value, "fds": 20, "threads": 10},
            {"pid": 2, "role": "output", "rss": value, "private": value, "fds": 20, "threads": 10}]})
    records.extend(extra)
    return records


def _checks():
    """Each check returns None on success or a failure string. Module-level functions are looked up
    at call time, so a mutant patched into globals() is what the checks exercise."""
    g = globals()
    checks = []

    def check(fn):
        checks.append(fn)
        return fn

    @check
    def median_odd_even():
        if g["median"]([3, 1, 20]) != 3 or g["median"]([40, 1, 3, 2]) != 2.5:
            return "median wrong"

    @check
    def window_scaling():
        if g["window_seconds"](12 * 3600) != 3600 or g["window_seconds"](600) != 50:
            return "window must be 1 h at 12 h and duration/12 below"

    @check
    def growth_exact():
        series = [(t, 200.0) for t in range(0, 10)] + [(t, 100.0) for t in range(10, 110)] + \
                 [(t, 104.0) for t in range(110, 120)]
        got = g["growth_pct"](series, 120, 10)
        if got is None or abs(got - 4.0) > 1e-9:
            return f"growth should be 4.0% (warm-up spike excluded), got {got}"

    @check
    def growth_excludes_warmup():
        # First window high (warm-up); a correct definition ignores it and reports 0 growth.
        series = [(t, 500.0) for t in range(0, 10)] + [(t, 100.0) for t in range(10, 120)]
        got = g["growth_pct"](series, 120, 10)
        if got is None or abs(got) > 1e-9:
            return f"warm-up window leaked into growth: {got}"

    @check
    def growth_detects_last_window():
        series = [(t, 100.0) for t in range(0, 110)] + [(t, 106.0) for t in range(110, 120)]
        got = g["growth_pct"](series, 120, 10)
        if got is None or got < 5.0:
            return f"6% growth in the last window not reported: {got}"

    @check
    def growth_too_short():
        if g["growth_pct"]([(t, 1.0) for t in range(0, 20)], 20, 10) is not None:
            return "a run shorter than three windows must be inconclusive"

    @check
    def slope_exact():
        got = g["linear_slope"]([(x, 2 * x + 1) for x in range(10)])
        if got is None or abs(got - 2.0) > 1e-9:
            return f"slope of 2x+1 should be 2, got {got}"

    @check
    def fitted_catches_steady_leak():
        # +0.1%/s steady ramp after warm-up: medians are noisy-free here but fitted growth must be ~10%.
        series = [(t, 100.0 + max(0, t - 10) * 0.1) for t in range(0, 120)]
        fitted, _ = g["fitted_growth_pct"](series, 119, 10)
        if fitted is None or fitted < 5.0:
            return f"steady leak not caught by the fit: {fitted}"

    @check
    def report_pass_and_fail():
        flat = g["_synthetic_records"]([(t, 1000.0) for t in range(0, 121)], 120,
                                       [{"type": "check", "expect": "content", "verdict": "ok"}])
        report = g["build_report"](flat)
        if report["verdict"] != "pass" or report["metric_003"] != "pass":
            return f"flat memory must pass, got {report['verdict']} {report['reasons_fail']} {report['reasons_inconclusive']}"
        leak = g["_synthetic_records"]([(t, 1000.0 + t * 2.0) for t in range(0, 121)], 120,
                                       [{"type": "check", "expect": "content", "verdict": "ok"}])
        report = g["build_report"](leak)
        if report["verdict"] != "fail" or report["metric_003"] != "fail":
            return "a leaking series must fail METRIC-003"
        if g["exit_code_for"](report) == 0:
            return "a failing report must exit nonzero"

    @check
    def short_run_never_decides_metric_003():
        records = g["_synthetic_records"]([(t, 1000.0 + t * 2.0) for t in range(0, 121)], 120,
                                          [{"type": "check", "expect": "content", "verdict": "ok"}])
        records[0] = dict(records[0], metric_min_duration_s=12 * 3600)
        report = g["build_report"](records)
        if report["metric_003"] != "inconclusive" or g["exit_code_for"](report) != 3:
            return f"a 2-minute run must be inconclusive for METRIC-003, got {report['metric_003']}"

    @check
    def report_counts_blanks():
        records = g["_synthetic_records"]([(t, 1000.0) for t in range(0, 121)], 120, [
            {"type": "check", "expect": "content", "verdict": "ok"},
            {"type": "check", "expect": "content", "verdict": "unintended_blank"},
            {"type": "check", "expect": "any", "verdict": "ok"}])
        report = g["build_report"](records)
        if report["output_checks"]["violations"] != 1 or report["metric_001"] != "fail":
            return "one unintended blank must fail METRIC-001"
        if g["exit_code_for"](report) == 0:
            return "a blank must exit nonzero"

    @check
    def report_needs_content_checks():
        records = g["_synthetic_records"]([(t, 1000.0) for t in range(0, 121)], 120)
        if g["build_report"](records)["metric_001"] != "inconclusive":
            return "no content checks must not read as a pass"

    @check
    def detector_control_gates_the_verdict():
        good = [{"type": "check", "expect": "content", "verdict": "ok"},
                {"type": "control", "detected": True}]
        bad = [{"type": "check", "expect": "content", "verdict": "ok"},
               {"type": "control", "detected": False}]
        flat = [(t, 1000.0) for t in range(0, 121)]
        if g["build_report"](g["_synthetic_records"](flat, 120, good))["verdict"] != "pass":
            return "a detected control must not block a pass"
        if g["build_report"](g["_synthetic_records"](flat, 120, bad))["verdict"] == "pass":
            return "an undetected blank control must not read as a pass"

    @check
    def blank_detection():
        w, h = THUMB_W, THUMB_H
        black = g["frame_stats"](_frame(w, h, (0, 0, 0, 255)), w, h)
        navy = g["frame_stats"](_frame(w, h, (10, 20, 60, 255)), w, h)
        text = g["frame_stats"](_frame(w, h, (10, 20, 60, 255), [(20, 20, 60, 26, (255, 255, 255, 255))]), w, h)
        specks = g["frame_stats"](_frame(w, h, (10, 20, 60, 255), [(1, 1, 3, 3, (255, 255, 255, 255))]), w, h)
        if not g["is_blank"](black) or not g["is_black"](black):
            return "black frame not detected as blank/black"
        if not g["is_blank"](navy) or g["is_black"](navy):
            return "flat colour frame must be blank but not black"
        if g["is_blank"](text):
            return "a frame with a text line must not be blank"
        if not g["is_blank"](specks):
            return "four stray pixels must still count as blank"

    @check
    def classification():
        w, h = THUMB_W, THUMB_H
        blank = g["frame_stats"](_frame(w, h, (0, 0, 0, 255)), w, h)
        text = g["frame_stats"](_frame(w, h, (0, 0, 0, 255), [(10, 10, 80, 20, (250, 250, 250, 255))]), w, h)
        cases = [("content", blank, False, "unintended_blank"), ("content", text, False, "ok"),
                 ("content", text, True, "unexpected_blackout"), ("any", blank, False, "ok"),
                 ("black", blank, True, "ok"), ("black", text, True, "blackout_not_black"),
                 ("black", blank, False, "blackout_not_black")]
        for expect, stats, flag, want in cases:
            got = g["classify_check"](expect, stats, flag)
            if got != want:
                return f"classify({expect}, blackout={flag}) = {got}, want {want}"

    @check
    def parsers():
        status = "Name:\tselahcue-output\nPPid:\t12\nThreads:\t9\nVmRSS:\t  2048 kB\n"
        parsed = g["parse_proc_status"](status)
        if parsed != {"name": "selahcue-output", "ppid": 12, "threads": 9, "rss": 2048 * 1024}:
            return f"proc status parse wrong: {parsed}"
        if g["parse_smaps_rollup"]("Rss: 10 kB\nPrivate_Clean: 3 kB\nPrivate_Dirty: 4 kB\n") != 7 * 1024:
            return "smaps_rollup private sum wrong"
        if g["parse_vmmap_footprint"]("Physical footprint:         123.5M\n") != int(123.5 * 1024 ** 2):
            return "vmmap footprint parse wrong"
        if g["role_for"]("/usr/bin/selahcue-output") != "output" or g["role_for"]("selahcue-operator.exe") != "operator":
            return "role mapping wrong"

    @check
    def checkpoint_roundtrip():
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "cp.jsonl"
            cp = Checkpoint(path)
            for record in g["_synthetic_records"]([(t, 50.0) for t in range(0, 121)], 120,
                                                  [{"type": "check", "expect": "content", "verdict": "ok"}]):
                cp.write(dict(record))
            cp.close()
            with open(path, "a", encoding="utf-8") as handle:
                handle.write('{"type": "sample", "trunc')  # a line cut off by a crash
            report = g["build_report"](g["load_checkpoint"](path))
            if report["samples"] != 121 or report["verdict"] != "pass":
                return f"checkpoint reload lost data: {report['samples']} {report['verdict']}"

    @check
    def png_writer():
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "x.png"
            g["write_png"](path, 2, 2, _frame(2, 2, (1, 2, 3, 255)))
            data = path.read_bytes()
            if not data.startswith(b"\x89PNG") or b"IDAT" not in data:
                return "PNG writer produced an invalid file"

    return checks


def _run_checks():
    failures = []
    for fn in _checks():
        try:
            problem = fn()
        except Exception as error:  # a crashing check is a failing check
            problem = f"raised {type(error).__name__}: {error}"
        if problem:
            failures.append(f"{fn.__name__}: {problem}")
    return failures


MUTANTS = {
    "growth uses the FIRST window instead of the second (warm-up not excluded)":
        ("growth_pct", lambda series, span, w: _first_window_growth(series, span, w)),
    "growth sign flipped": ("growth_pct", lambda series, span, w: (lambda r: None if r is None else -r)(
        _ORIGINALS["growth_pct"](series, span, w))),
    "median is the mean": ("median", lambda values: sum(values) / len(values)),
    "slope off by a factor of two": ("linear_slope", lambda pts: (lambda s: None if s is None else s / 2)(
        _ORIGINALS["linear_slope"](pts))),
    "fitted growth ignored": ("fitted_growth_pct", lambda series, span, w: (0.0, 0.0)),
    "blank threshold inverted": ("is_blank", lambda stats: stats["detail_fraction"] >= BLANK_DETAIL_FRACTION),
    "blank never detected": ("is_blank", lambda stats: False),
    "violations not counted": ("summarize_checks", lambda checks: dict(_ORIGINALS["summarize_checks"](checks),
                                                                       violations=0)),
    "blackout state ignored": ("classify_check", lambda expect, stats, flag: _ORIGINALS["classify_check"](
        expect, stats, False if expect == "content" else flag)),
    "window not scaled": ("window_seconds", lambda duration: 3600.0),
}
_ORIGINALS = {}


def _first_window_growth(series, span, w):
    if span < 3 * w:
        return None
    first = median([v for t, v in series if 0 <= t < w])
    return (median([v for t, v in series if span - w <= t <= span]) - first) / first * 100.0


def self_test():
    failures = _run_checks()
    if failures:
        print("SELF-TEST FAILED on the real implementation:")
        for failure in failures:
            print("  " + failure)
        return 1
    print(f"self-test: {len(_checks())} checks pass on the real implementation")
    g = globals()
    survivors = []
    for label, (name, mutant) in MUTANTS.items():
        _ORIGINALS[name] = g[name]
        g[name] = mutant
        try:
            killed = bool(_run_checks())
        finally:
            g[name] = _ORIGINALS.pop(name)
        print(f"  mutant {'KILLED  ' if killed else 'SURVIVED'} {label}")
        if not killed:
            survivors.append(label)
    if survivors:
        print("SELF-TEST FAILED: the checks do not bite on: " + "; ".join(survivors))
        return 1
    print(f"self-test: all {len(MUTANTS)} mutants killed")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--app", help="operator executable to launch (it starts its bundled output host). "
                        "Omit to attach to an app that is already running")
    parser.add_argument("--duration", type=parse_duration, default=parse_duration("12h"))
    parser.add_argument("--interval", type=parse_duration, default=30.0, help="sampling interval (default 30s)")
    parser.add_argument("--step-interval", type=parse_duration, default=10.0,
                        help="seconds between service steps (default 10s)")
    parser.add_argument("--checkpoint", default="soak-checkpoint.jsonl", help="JSONL checkpoint to create")
    parser.add_argument("--resume", metavar="CHECKPOINT", help="continue an interrupted run")
    parser.add_argument("--report", help="write the JSON report here (and a .txt summary beside it)")
    parser.add_argument("--summarize", metavar="CHECKPOINT", help="only rebuild the report from a checkpoint")
    parser.add_argument("--isolate", action="store_true",
                        help="Linux: give the app private XDG config/data/state/runtime dirs under the run directory")
    parser.add_argument("--no-plan-setup", action="store_true", help="drive the plan already loaded instead of "
                        "replacing it with the soak plan")
    parser.add_argument("--startup-timeout", type=parse_duration, default=90.0)
    parser.add_argument("--leave-running", action="store_true", help="do not stop the app at the end")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--probe", action="store_true", help="one-shot acceptance probe of --app: present, "
                        "blackout, restore, report outputs; no soak")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    if args.probe:
        if not args.app:
            parser.error("--probe needs --app")
        return probe(args)
    if args.summarize:
        report = build_report(load_checkpoint(args.summarize))
        emit_report(report, args.report)
        return exit_code_for(report)
    if args.interval <= 0 or args.step_interval <= 0 or args.duration <= 0:
        parser.error("durations must be positive")
    return run(args)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except HarnessError as error:
        print(f"soak: {error}", file=sys.stderr)
        sys.exit(2)
