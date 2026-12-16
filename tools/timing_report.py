#!/usr/bin/env python3
"""Analyse VEX playback timing logs (Settings > Developer > Playback timing log).

    python tools/timing_report.py media-timing-*.csv            # one Markdown report on stdout
    python tools/timing_report.py --json out.json media-timing-*.csv

Standard library only, so it also runs on the Windows laptop that recorded the logs. It only measures; it never
decides a threshold. For each file and each player (`app`) it reports:

* **Report cadence**: how often the player publishes a new position (distinct `last_updated_ms`) while playing.
* **Report consistency**: between two consecutive reports, how far the reported position moved compared with the
  wall time between them (times the rate). Persistent negative values while "Playing" are stalls (buffering
  candidates); positive values are jumps (seeks or catch-up).
* **UI error**: `ui_position_ms - reported_now_ms`, the error the lyrics run with at each sample, and how long it
  spends beyond 250 ms and beyond 1500 ms (the current seek tolerance), so both thresholds are judged on evidence.
* **Heard marks**: for each "Line started" press, the reported position (and the UI position) minus the start of the
  nearest lyric line the island showed (lyrics offset applied). The median in a steady recording is the listener's
  reaction time plus any bias in the player's report; comparing medians across players and scenarios isolates the
  bias, and the spread shows how consistent the sync is.
* **Drift**: the slope of reported position against wall time over long uninterrupted playing (ppm), from the
  player's own reports.
* **Events**: pauses, resumes, seeks, rate changes and track changes, with how long the UI took to follow each one
  (time to the next emitted state) and the UI error right after it.

Column meanings are defined in crates/vex-core/src/media_timing.rs.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import re
import statistics
import sys
from dataclasses import dataclass, field
from pathlib import Path

THRESHOLDS_MS = (250, 1500)
# a heard mark is matched to a line start only within this distance (a mark further away is not attributable)
MATCH_WINDOW_MS = 2500
# two reports this far apart (or more) count as separate, even if the player keeps the same last_updated value
STALL_MIN_MS = 200
# an event the UI was not told about within this long counts as "not followed"
FOLLOW_WINDOW_MS = 5000


def num(v: str):
    if v is None or v == "":
        return None
    try:
        return int(v)
    except ValueError:
        try:
            return float(v)
        except ValueError:
            return None


def pct(values, p):
    if not values:
        return None
    s = sorted(values)
    k = (len(s) - 1) * p / 100
    lo, hi = math.floor(k), math.ceil(k)
    return s[lo] if lo == hi else s[lo] + (s[hi] - s[lo]) * (k - lo)


def summary(values):
    if not values:
        return None
    return {
        "n": len(values),
        "median": round(statistics.median(values), 1),
        "p05": round(pct(values, 5), 1),
        "p95": round(pct(values, 95), 1),
        "min": round(min(values), 1),
        "max": round(max(values), 1),
    }


@dataclass
class Row:
    wall: int
    kind: str
    app: str
    title: str
    status: str
    rate: float | None
    start: int | None
    end: int | None
    pos: int | None
    updated: int | None
    age: int | None
    rep: int | None
    emitted: bool
    ui: int | None
    note: str


@dataclass
class AppStats:
    playing_ms: int = 0
    cadence: list = field(default_factory=list)
    consistency: list = field(default_factory=list)
    stalls: list = field(default_factory=list)
    ui_err: list = field(default_factory=list)
    over: dict = field(default_factory=lambda: {t: 0 for t in THRESHOLDS_MS})
    heard_rep: list = field(default_factory=list)
    heard_ui: list = field(default_factory=list)
    unmatched_heard: int = 0
    drift_ppm: list = field(default_factory=list)
    events: list = field(default_factory=list)
    titles: set = field(default_factory=set)
    word_lines: int = 0
    lines: int = 0
    lyrics: list = field(default_factory=list)
    glow: list = field(default_factory=list)


def read(path: Path) -> list[Row]:
    rows = []
    with path.open(newline="", encoding="utf-8-sig") as f:
        for r in csv.DictReader(f):
            rows.append(Row(
                wall=int(r["wall_ms"]), kind=r["kind"], app=r["app"], title=r["title"], status=r["status"],
                rate=num(r["rate"]), start=num(r["start_ms"]), end=num(r["end_ms"]), pos=num(r["position_ms"]),
                updated=num(r["last_updated_ms"]), age=num(r["update_age_ms"]), rep=num(r["reported_now_ms"]),
                emitted=r["emitted"] == "1", ui=num(r["ui_position_ms"]), note=r["note"],
            ))
    rows.sort(key=lambda x: x.wall)
    return rows


def parse_note(note: str) -> dict:
    return {k: int(v) for k, v in re.findall(r"(\w+)=(-?\d+)", note)}


def analyse(rows: list[Row]) -> dict:
    apps: dict[str, AppStats] = {}
    samples = [r for r in rows if r.kind == "sample" and r.status != "none"]
    lines = [(r, parse_note(r.note)) for r in rows if r.kind == "line"]

    def st(app):
        return apps.setdefault(app or "(none)", AppStats())

    # ---- samples: cadence, consistency, UI error, events
    prev = None
    last_report = {}  # app -> (updated, pos, rate, wall)
    segment = {}  # app -> list of (updated, pos) during uninterrupted playing of one title
    pending = []  # events waiting for the UI to follow: (stats, dict)
    for r in samples:
        s = st(r.app)
        s.titles.add(r.title)
        playing = r.status == "Playing"
        if prev is not None and prev.app == r.app:
            dt = r.wall - prev.wall
            if playing and prev.status == "Playing":
                s.playing_ms += dt
                if r.ui is not None and r.rep is not None:
                    err = r.ui - r.rep
                    s.ui_err.append(err)
                    for t in THRESHOLDS_MS:
                        if abs(err) > t:
                            s.over[t] += dt
            # events
            ev = None
            if r.title != prev.title:
                ev = "track change"
            elif r.status != prev.status:
                ev = f"{prev.status} -> {r.status}"
            elif (r.rate or 0) != (prev.rate or 0):
                ev = f"rate {prev.rate} -> {r.rate}"
            elif r.rep is not None and prev.rep is not None:
                expect = prev.rep + (dt * (prev.rate or 1) if prev.status == "Playing" else 0)
                if abs(r.rep - expect) > 1000:
                    ev = f"jump {r.rep - expect:+.0f} ms"
            if ev:
                e = {"t_s": None, "event": ev, "title": r.title, "wall": r.wall, "ui_follow_ms": None, "ui_err_after_ms": None}
                s.events.append(e)
                pending.append((s, e))
        # resolve pending events at the first state sent to the UI after them; if none is sent within FOLLOW_WINDOW_MS
        # the UI was never told (ui_follow_ms stays None) and the error it was left with is recorded instead
        for s2, e in list(pending):
            late = r.wall - e["wall"] >= FOLLOW_WINDOW_MS
            if r.wall >= e["wall"] and (r.emitted or late):
                if r.emitted and not late:
                    e["ui_follow_ms"] = r.wall - e["wall"]
                if r.ui is not None and r.rep is not None:
                    e["ui_err_after_ms"] = r.ui - r.rep
                pending.remove((s2, e))
        # reports: a new report is a new last_updated value (or the same value long after, which shows a stalled player)
        key = r.app
        if r.updated is not None and r.pos is not None:
            lr = last_report.get(key)
            if lr is None or r.updated != lr[0]:
                if lr is not None and playing and lr[4] == "Playing" and r.title == lr[5]:
                    du = r.updated - lr[0]
                    s.cadence.append(du)
                    moved = r.pos - lr[1]
                    expected = du * (lr[2] or 1)
                    s.consistency.append(moved - expected)
                    if expected >= STALL_MIN_MS and -1000 <= moved < expected * 0.5:  # (a big backward move is a seek or a new track)
                        s.stalls.append({"title": r.title, "wall": r.wall, "reported_ms": moved, "expected_ms": expected})
                # a seek, restart or new track ends a drift stretch (a jump would otherwise read as drift)
                if lr is not None and (r.title != lr[5] or abs((r.pos - lr[1]) - (r.updated - lr[0]) * (lr[2] or 1)) > 1000):
                    fit_drift(s, segment.pop(key, []))
                last_report[key] = (r.updated, r.pos, r.rate, r.wall, r.status, r.title)
                if playing:
                    segment.setdefault(key, []).append((r.updated, r.pos, r.title, r.rate))
            if not playing:
                fit_drift(s, segment.pop(key, []))
        prev = r
    for key, seg in segment.items():
        fit_drift(st(key), seg)

    # ---- which lyrics were loaded (source, LRCLIB record, word-timing coverage)
    for r in (r for r in rows if r.kind == "lyrics"):
        n = parse_note(r.note)
        src = re.search(r"source=(\S+)", r.note)
        entry = {"title": r.title, "source": src.group(1) if src else None, "record": n.get("record"),
                 "lines": n.get("lines"), "word_lines": n.get("word_lines"), "words": n.get("words")}
        why = re.search(r"no_word_timing=(\S+)", r.note)
        if why:  # lines without usable word timing, by cause
            entry["no_word_timing"] = {k: int(v) for k, v in (p.split(":", 1) for p in why.group(1).split(",") if ":" in p)}
        st(r.app).lyrics.append(entry)

    # ---- karaoke glow: what each surface really showed at the sweep boundary, and why not when it was absent
    for r in (r for r in rows if r.kind == "glow"):
        kv = dict(re.findall(r"(\w+)=(\S+)", r.note))
        st(r.app).glow.append({"title": r.title, "surface": kv.get("surface"), "line_ms": num(kv.get("line_ms")),
                               "state": kv.get("state"), "reason": kv.get("reason"), "playing": kv.get("playing") == "1"})

    # ---- lyric lines and heard marks
    for r, n in lines:
        s = st(r.app)
        s.lines += 1
        s.word_lines += n.get("words", 0)
    for h in (r for r in rows if r.kind == "heard"):
        s = st(h.app)
        rep = interpolate_reported(samples, h.wall)
        candidates = [(n.get("line_ms"), n.get("offset_ms", 0)) for r, n in lines if r.title == h.title and "line_ms" in n]
        if rep is None or not candidates:
            s.unmatched_heard += 1
            continue
        best = min(candidates, key=lambda c: abs((rep - c[1]) - c[0]))
        d = (rep - best[1]) - best[0]
        if abs(d) > MATCH_WINDOW_MS:
            s.unmatched_heard += 1
            continue
        s.heard_rep.append(d)
        if h.ui is not None:
            s.heard_ui.append((h.ui - best[1]) - best[0])

    out = {}
    for app, s in apps.items():
        out[app] = {
            "titles": sorted(t for t in s.titles if t),
            "playing_s": round(s.playing_ms / 1000, 1),
            "report_cadence_ms": summary(s.cadence),
            "report_consistency_ms": summary(s.consistency),
            "stall_candidates": s.stalls[:50],
            "ui_error_ms": summary(s.ui_err),
            "share_over_ms": {str(t): (round(100 * s.over[t] / s.playing_ms, 2) if s.playing_ms else None) for t in THRESHOLDS_MS},
            "heard_vs_line_reported_ms": summary(s.heard_rep),
            "heard_vs_line_ui_ms": summary(s.heard_ui),
            "heard_unmatched": s.unmatched_heard,
            "drift_ppm": summary(s.drift_ppm),
            "lines_shown": s.lines,
            "lines_with_word_timing": s.word_lines,
            "lyrics": s.lyrics,
            "glow": glow_summary(s.glow),
            "events": s.events,
        }
    return out


def fit_drift(s: AppStats, seg):
    """Least-squares slope of reported position against the report time, for one stretch of uninterrupted playing of
    one title that lasted at least a minute. Returns parts per million away from the expected rate."""
    if len(seg) < 5:
        return
    by_title = {}
    for u, p, t, rate in seg:
        by_title.setdefault(t, []).append((u, p, rate))
    for pts in by_title.values():
        if len(pts) < 5 or pts[-1][0] - pts[0][0] < 60_000:
            continue
        rate = pts[0][2] or 1
        xs = [u - pts[0][0] for u, _, _ in pts]
        ys = [p for _, p, _ in pts]
        mx, my = statistics.fmean(xs), statistics.fmean(ys)
        sxx = sum((x - mx) ** 2 for x in xs)
        if sxx == 0:
            continue
        slope = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sxx
        s.drift_ppm.append((slope / rate - 1) * 1e6)


def interpolate_reported(samples: list[Row], wall: int):
    """The reported position at `wall`, from the nearest sample at or before it (extrapolated if playing)."""
    best = None
    for r in samples:
        if r.wall <= wall:
            best = r
        else:
            break
    if best is None or best.rep is None:
        return None
    if best.status == "Playing":
        return best.rep + (wall - best.wall) * (best.rate or 1)
    return best.rep


# Absences that are part of the design: the glow is not meant to show (line timing, the user's setting, before the first
# word, after the line is sung, the island slid away) or a panel is still fading in. Everything else is a fault.
GLOW_EXPECTED = ("ok", "paused", "sweep_off", "line_level", "no_word_timing", "before_first_word", "line_sung",
                 "island_hidden", "fading_in")


def glow_expected(reason: str) -> bool:
    return (reason or "").split(":")[0] in GLOW_EXPECTED


def glow_summary(rows: list) -> dict:
    """Glow rows per surface: how often each state and reason was reported, and the unexpected absences."""
    out = {}
    for g in rows:
        s = out.setdefault(g["surface"] or "?", {"rows": 0, "states": {}, "reasons": {}, "unexpected": []})
        s["rows"] += 1
        s["states"][g["state"]] = s["states"].get(g["state"], 0) + 1
        key = (g["reason"] or "").split(":")[0]
        s["reasons"][key] = s["reasons"].get(key, 0) + 1
        if g["state"] == "absent" and not glow_expected(g["reason"]):
            s["unexpected"].append({"title": g["title"], "line_ms": g["line_ms"], "reason": g["reason"]})
    return out


def fmt(sm):
    if not sm:
        return "n/a"
    return f"median {sm['median']}, p5 {sm['p05']}, p95 {sm['p95']}, min {sm['min']}, max {sm['max']} (n={sm['n']})"


def markdown(name: str, res: dict) -> str:
    out = [f"## {name}", ""]
    for app, a in res.items():
        out += [f"### {app}", "", f"* titles: {', '.join(a['titles']) or 'n/a'}; playing {a['playing_s']} s",
                f"* report cadence (ms between new reports while playing): {fmt(a['report_cadence_ms'])}",
                f"* report consistency (moved minus expected, ms): {fmt(a['report_consistency_ms'])}",
                f"* stall candidates: {len(a['stall_candidates'])}",
                f"* UI error (ui minus reported, ms): {fmt(a['ui_error_ms'])}",
                f"* share of playing time with |UI error| over 250 ms: {a['share_over_ms']['250']}%, over 1500 ms: {a['share_over_ms']['1500']}%",
                f"* heard minus line start, reported clock (ms): {fmt(a['heard_vs_line_reported_ms'])}",
                f"* heard minus line start, UI clock (ms): {fmt(a['heard_vs_line_ui_ms'])}; unmatched marks: {a['heard_unmatched']}",
                f"* drift (ppm, per minute-plus stretch): {fmt(a['drift_ppm'])}",
                f"* lines shown: {a['lines_shown']} ({a['lines_with_word_timing']} with word timing)"]
        for ly in a.get("lyrics", []):
            rec = f"record {ly['record']}" if ly["record"] is not None else "no record id"
            line = f"* lyrics loaded for {ly['title'] or 'n/a'}: {ly['source']} {rec}, {ly['word_lines']} of {ly['lines']} lines word-timed ({ly['words']} words)"
            if ly.get("no_word_timing"):
                line += "; without usable word timing: " + ", ".join(f"{k} {v}" for k, v in sorted(ly["no_word_timing"].items()))
            out.append(line)
        for surface, g in sorted(a.get("glow", {}).items()):
            reasons = ", ".join(f"{k} {v}" for k, v in sorted(g["reasons"].items()))
            out.append(f"* glow on {surface}: {g['rows']} rows ({reasons}); unexpected absences: {len(g['unexpected'])}")
            for u in g["unexpected"][:20]:
                out.append(f"  * {u['title'] or 'n/a'} line {u['line_ms']} ms: {u['reason']}")
        if a["events"]:
            out += ["", "| event | title | UI followed after (ms) | UI error after (ms) |", "|---|---|---|---|"]
            for e in a["events"][:60]:
                out.append(f"| {e['event']} | {e['title']} | {e['ui_follow_ms']} | {e['ui_err_after_ms']} |")
        out.append("")
    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("files", nargs="+", type=Path)
    ap.add_argument("--json", type=Path, help="also write the full results as JSON")
    args = ap.parse_args(argv)
    allres = {}
    print("# VEX playback timing report\n")
    for f in args.files:
        res = analyse(read(f))
        allres[f.name] = res
        print(markdown(f.name, res))
    if args.json:
        args.json.write_text(json.dumps(allres, indent=1, default=list), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
