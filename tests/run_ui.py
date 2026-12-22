"""Run the browser suites in parallel against one dev server.

    python3 tests/run_ui.py                 # every *_ui_test.py, lyrics_layout_test.py and ui_test.py
    python3 tests/run_ui.py launcher hub    # only suites whose name contains one of these words
    python3 tests/run_ui.py -j 2            # fewer at once (default: 3)
    python3 tests/run_ui.py --port 1421     # another port, to test two checkouts at the same time

Starts `vite` when nothing answers on that port and stops it again. A suite that fails while others are
running is run once more on its own, because several of them measure animation timing; the summary says when that
happened, and a suite that also fails alone is a failure. Set VEX_CHROMIUM to use a browser that is already installed.
"""
import argparse, os, subprocess, sys, time, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PORT = 1420
# Started first so the longest suites do not become the tail.
SLOW_FIRST = ["ui_test", "karaoke_ui_test", "glow_consistency_ui_test", "launcher_ui_test", "island_transfers_ui_test", "hub_ui_test", "accessibility_ui_test"]
SHIM = """
import os, sys
from playwright.sync_api import BrowserType
path = os.environ.get("VEX_CHROMIUM")
if path:
    real = BrowserType.launch
    BrowserType.launch = lambda self, **k: real(self, **{"executable_path": path, **k})
suite, port = sys.argv[1:]
sys.argv = [suite]
code = open(suite, encoding="utf-8").read().replace("localhost:1420", "localhost:" + port)
exec(compile(code, suite, "exec"), {"__name__": "__main__", "__file__": suite})
"""


def answers():
    try:
        with urllib.request.urlopen(f"http://localhost:{PORT}/index.html", timeout=2) as r:
            return r.status == 200
    except OSError:
        return False


def run(path):
    t = time.time()
    try:
        p = subprocess.run([sys.executable, "-c", SHIM, str(path), str(PORT)], cwd=ROOT, capture_output=True, text=True, timeout=420)
        out, code = p.stdout + p.stderr, p.returncode
    except subprocess.TimeoutExpired as e:
        out, code = f"{(e.stdout or b'').decode(errors='replace')}\nFAIL suite timed out", 1
    fails = [l for l in out.splitlines() if l.startswith("FAIL")]
    return code == 0 and not fails, out.count("\nPASS") + out.startswith("PASS"), fails or ([] if code == 0 else out.strip().splitlines()[-3:]), time.time() - t


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("only", nargs="*")
    ap.add_argument("--no-retry", action="store_true", help="do not run failed suites again alone")
    ap.add_argument("-j", type=int, default=3)
    ap.add_argument("--port", type=int, default=PORT)
    a = ap.parse_args()
    globals()["PORT"] = a.port
    suites = sorted({*ROOT.glob("tests/*ui_test.py"), ROOT / "tests/lyrics_layout_test.py"}, key=lambda p: (SLOW_FIRST.index(p.stem) if p.stem in SLOW_FIRST else 99, p.stem))
    if a.only:
        # A whole name picks that suite alone ("ui_test"); part of one picks every suite with it.
        names = {s.stem for s in suites}
        suites = [s for s in suites if any(w == s.stem if w in names else w in s.stem for w in a.only)]
    server = None
    if not answers():
        server = subprocess.Popen(["node", "node_modules/vite/bin/vite.js", "--port", str(PORT)], cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(100):
            if answers():
                break
            time.sleep(0.2)
        else:
            server.kill()
            sys.exit("the dev server did not start")
    start, passed, bad, retried = time.time(), 0, [], []
    try:
        with ThreadPoolExecutor(a.j) as ex:
            for s, (ok, n, fails, secs) in zip(suites, ex.map(run, suites)):
                print(f"{'ok  ' if ok else 'FAIL'} {s.stem:32} {n:4} checks {secs:5.0f}s", *(f"\n       {f[:400]}" for f in fails), flush=True)
                if ok:
                    passed += n
                else:
                    retried.append(s)
        for s in [] if a.no_retry else retried:
            ok, n, fails, secs = run(s)
            passed += n
            print(f"{'ok  ' if ok else 'FAIL'} {s.stem:32} {n:4} checks {secs:5.0f}s (alone)", *(f"\n       {f[:400]}" for f in fails), flush=True)
            if not ok:
                bad.append(s.stem)
        if a.no_retry:
            bad = [s.stem for s in retried]
    finally:
        if server:
            server.terminate()
    print(f"\n{passed} checks passed in {len(suites)} suites, {len(bad)} suites failed, {time.time() - start:.0f}s" + (f"; passed only when run alone: {', '.join(s.stem for s in retried if s.stem not in bad)}" if len(retried) > len(bad) else ""))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
