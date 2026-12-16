"""Checks tools/timing_report.py on hand-built logs with known answers.

These logs are synthetic fixtures for testing the analyser's arithmetic only. They are not measurements, and nothing
about VEX's timing is decided from them: Stage 3b decisions come only from logs recorded on real Windows players.
"""
import csv
import io
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import timing_report as tr  # noqa: E402

HEADER = "wall_ms,kind,app,title,status,rate,start_ms,end_ms,position_ms,last_updated_ms,update_age_ms,reported_now_ms,emitted,ui_position_ms,note".split(",")
T0 = 1_765_000_000_000
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", repr(e)[:400])


class Log:
    """A fixture writer: a player that publishes its position every `cadence` ms, sampled every 100 ms."""

    def __init__(self, app="Player.exe", title="Song", cadence=1000):
        self.rows, self.app, self.title, self.cadence = [], app, title, cadence
        self.status, self.rate, self.pos_at_report, self.report_wall = "Playing", 1.0, 0, T0
        self.ui_base, self.ui_wall, self.ui_playing = 0, T0, True

    def report(self, wall, pos):
        self.pos_at_report, self.report_wall = pos, wall

    def ui(self, wall, pos, playing=True):
        self.ui_base, self.ui_wall, self.ui_playing = pos, wall, playing

    def sample(self, wall, emitted=False):
        rep = self.pos_at_report + ((wall - self.report_wall) * self.rate if self.status == "Playing" else 0)
        ui = self.ui_base + ((wall - self.ui_wall) * self.rate if self.ui_playing else 0)
        self.rows.append([wall, "sample", self.app, self.title, self.status, f"{self.rate:.3f}", 0, 240000, self.pos_at_report,
                          self.report_wall, wall - self.report_wall, int(rep), int(emitted), int(ui), ""])

    def event(self, wall, kind, note, ui_pos):
        self.rows.append([wall, kind, self.app, self.title, "", "", "", "", "", "", "", "", "", ui_pos, note])

    def save(self):
        f = tempfile.NamedTemporaryFile("w", suffix=".csv", delete=False, newline="")
        w = csv.writer(f)
        w.writerow(HEADER)
        w.writerows(self.rows)
        f.close()
        return Path(f.name)


def steady_log():
    """Two minutes of steady playing; the player reports every 1000 ms; the UI is 300 ms ahead; marks are 200 ms after
    each line start (on the reported clock)."""
    lg = Log()
    lg.ui(T0, 300)
    lines = list(range(5000, 115000, 10000))
    for t in range(0, 120_000, 100):
        wall = T0 + t
        if t % 1000 == 0:
            lg.report(wall, t)
        lg.sample(wall, emitted=(t == 0))
        if t in lines:
            lg.event(wall - 300, "line", f"index={lines.index(t)} line_ms={t} offset_ms=0 words=0", t)  # UI 300 ms early
        if t - 200 in lines:
            lg.event(wall, "heard", "", t + 300)
    return lg


res = tr.analyse(tr.read(steady_log().save()))["Player.exe"]


def cadence():
    assert res["report_cadence_ms"]["median"] == 1000, res["report_cadence_ms"]


check("report cadence is the player's publishing interval", cadence)


def ui_error():
    assert res["ui_error_ms"]["median"] == 300, res["ui_error_ms"]
    assert res["share_over_ms"]["250"] > 99 and res["share_over_ms"]["1500"] == 0, res["share_over_ms"]


check("UI error and time over each threshold are measured", ui_error)


def heard():
    h = res["heard_vs_line_reported_ms"]
    assert h["n"] == 11 and h["median"] == 200, h
    assert res["heard_vs_line_ui_ms"]["median"] == 500, res["heard_vs_line_ui_ms"]


check("heard marks are matched to the nearest shown line on both clocks", heard)


def drift():
    assert abs(res["drift_ppm"]["median"]) < 1, res["drift_ppm"]


check("a player that keeps time shows no drift", drift)


def drifting():
    lg = Log()
    for t in range(0, 180_000, 100):
        if t % 1000 == 0:
            lg.report(T0 + t, int(t * 1.001))  # reports run 1000 ppm fast
        lg.sample(T0 + t)
    r = tr.analyse(tr.read(lg.save()))["Player.exe"]
    assert 990 < r["drift_ppm"]["median"] < 1010, r["drift_ppm"]


check("a player whose reports run fast shows the drift in ppm", drifting)


def stall_and_seek():
    lg = Log()
    for t in range(0, 60_000, 100):
        wall = T0 + t
        if t % 1000 == 0:
            if 20_000 <= t < 25_000:
                lg.report(wall, 20_000)  # still "Playing" but the position does not move: a stall
            elif t >= 40_000:
                lg.report(wall, t + 30_000 - 5_000)  # a 30 s forward seek at 40 s (after the 5 s stall)
            else:
                lg.report(wall, t if t < 20_000 else t - 5_000)
        lg.sample(wall, emitted=(t == 40_100))
        if t == 40_100:
            lg.ui(wall, t + 30_000 - 5_000)
    r = tr.analyse(tr.read(lg.save()))["Player.exe"]
    assert len(r["stall_candidates"]) >= 4, r["stall_candidates"]
    jumps = [e for e in r["events"] if e["event"].startswith("jump")]
    assert jumps and jumps[0]["ui_follow_ms"] == 100, r["events"]


check("stalls while 'Playing' and seeks are found, with how fast the UI followed", stall_and_seek)


def pause():
    lg = Log()
    for t in range(0, 20_000, 100):
        wall = T0 + t
        if t == 10_000:
            lg.status = "Paused"
            lg.report(wall, 10_000)
        elif t % 1000 == 0 and lg.status == "Playing":
            lg.report(wall, t)
        if t == 10_300:
            lg.ui(wall, 10_000, playing=False)
        lg.sample(wall, emitted=(t == 10_300))
    r = tr.analyse(tr.read(lg.save()))["Player.exe"]
    ev = [e for e in r["events"] if "Paused" in e["event"]]
    assert ev and ev[0]["ui_follow_ms"] == 300, r["events"]


check("a pause is found with the delay before the UI stopped", pause)


def header_matches_the_logger():
    rs = (Path(__file__).resolve().parent.parent / "crates/vex-core/src/media_timing.rs").read_text(encoding="utf-8")
    logged = rs.split('pub const HEADER: &str = "', 1)[1].split('"', 1)[0].split(",")
    assert logged == HEADER, logged


check("the analyser reads exactly the columns the logger writes", header_matches_the_logger)


def markdown_renders():
    text = tr.markdown("fixture.csv", {"Player.exe": res})
    assert "report cadence" in text and "Player.exe" in text


check("the Markdown report renders", markdown_renders)


def lyrics_rows():
    lg = Log(title="Word Song")
    lg.event(T0, "lyrics", "source=LRCLIB record=24154067 lines=30 word_lines=29 words=185", 0)
    lg.sample(T0 + 100)
    r = tr.analyse(tr.read(lg.save()))["Player.exe"]
    assert r["lyrics"] == [{"title": "Word Song", "source": "LRCLIB", "record": 24154067, "lines": 30, "word_lines": 29, "words": 185}], r["lyrics"]
    text = tr.markdown("f.csv", {"Player.exe": r})
    assert "LRCLIB record 24154067, 29 of 30 lines word-timed (185 words)" in text, text


check("lyrics rows report the LRCLIB record and how many lines are word-timed", lyrics_rows)



def glow_rows():
    lg = Log(title="Word Song")
    lg.event(T0, "lyrics", "source=LRCLIB record=34325089 lines=55 word_lines=53 words=310 no_word_timing=before_line:1,no_words:1", 0)
    for i, (surface, state, reason) in enumerate([
        ("music", "absent", "fading_in:body"), ("music", "visible", "ok"), ("music", "absent", "line_sung"),
        ("music", "absent", "invalid_word_timing:before_line:1200"), ("pill", "absent", "clipped"), ("pill", "frozen", "paused"),
        ("lyrics", "absent", "before_first_word"), ("lyrics", "absent", "covered:shot-preview"),
    ]):
        lg.event(T0 + 10 * i, "glow", f"surface={surface} line_ms={1000 * i} state={state} reason={reason} g=0.000 s=0.0000 playing=1", 0)
    lg.sample(T0 + 100)
    r = tr.analyse(tr.read(lg.save()))["Player.exe"]
    assert r["lyrics"][0]["no_word_timing"] == {"before_line": 1, "no_words": 1}, r["lyrics"]
    g = r["glow"]
    assert g["music"]["rows"] == 4 and g["music"]["states"] == {"absent": 3, "visible": 1}, g["music"]
    assert [u["reason"] for u in g["music"]["unexpected"]] == ["invalid_word_timing:before_line:1200"], g["music"]
    assert [u["reason"] for u in g["pill"]["unexpected"]] == ["clipped"] and [u["reason"] for u in g["lyrics"]["unexpected"]] == ["covered:shot-preview"]
    text = tr.markdown("f.csv", {"Player.exe": r})
    assert "without usable word timing: before_line 1, no_words 1" in text, text
    assert "glow on music: 4 rows (fading_in 1, invalid_word_timing 1, line_sung 1, ok 1); unexpected absences: 1" in text, text
    assert "line 3000 ms: invalid_word_timing:before_line:1200" in text, text


check("glow rows: states and reasons per surface, with design absences told apart from faults", glow_rows)

print(f"{sum(results)}/{len(results)} timing report checks passed")
sys.exit(0 if all(results) else 1)
