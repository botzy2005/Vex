import { useContext, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import type { LyricLine } from '../shared/types';
import { useFrameLoop } from '../island/hooks';
import { followScroll, glowStrength, graphemes, hasReliableWords, isRtl, revealScroll, sungShare } from './sync';
import { canvasMeasure } from './useTextFit';
import { GlowLogContext, renderedReason, strengthReason, timingReason, type GlowSurface } from './glowDiag';

/**
 * The active lyric line as ONE text run (natural shaping and kerning, nothing overlaps).
 *
 * - With reliable word timing (enhanced LRC, or LRCLIB's Lyricsfile merged in by the backend) and `sweep` on, the sung
 *   part is painted with a gradient that travels across the letters: within each word it moves at an even speed from
 *   the word's timestamp to the next one, driven by the extrapolated playback position (never by animation speed).
 *   One CSS variable per frame, no per-letter elements.
 * - The same lines also carry a soft glow that rides the sweep boundary: a second, aria-hidden rendering of the same
 *   text (drawn by CSS from `data-text`, so it adds no DOM text) with transparent glyphs and a small accent halo,
 *   masked to a narrow band around the boundary. It reads the same `--s` as the sweep and a strength `--g` from
 *   [glowStrength] (word timestamps and playback position only), so it cannot drift from the sweep, freezes on pause,
 *   and settles once the last word is sung. The visible text itself never gets a shadow.
 * - Otherwise the whole line is lit the moment it starts. Line-level LRC says nothing about how fast a line is sung,
 *   so no sweep is invented.
 * - `follow` (collapsed island): a single line inside a clipped viewport. When it is wider than the viewport it scrolls
 *   to keep the sung part in view (word timing) or reveals the rest of the line across its slot (line timing), with
 *   edge fades only on the side that hides text.
 *
 * The line fades in when it starts (remount per line via `key`); `speed` only changes that cosmetic fade, never when a
 * line becomes active.
 *
 * With the developer timing log on, `surface` names where the line is shown and the line reports, in `glow` rows, what
 * its glow actually looks like on screen and why it is absent when it is (see glowDiag.ts).
 */
export function SungLine({
  line,
  endMs,
  getPos,
  offsetMs,
  playing,
  sweep,
  follow = false,
  family,
  speed = 1,
  surface,
  carryFromMs,
}: {
  line: LyricLine;
  endMs: number;
  getPos: () => number;
  offsetMs: number;
  playing: boolean;
  /** The user allows word-by-word highlighting (it still needs reliable word timing). */
  sweep: boolean;
  follow?: boolean;
  /** Font family used to measure text widths (must match what is drawn). */
  family: string;
  speed?: number;
  /** Where this line is shown, for the glow diagnostics in the timing log. */
  surface?: GlowSurface;
  /** When the previous line's singing ended, if it was word-timed: the glow carries on from it (previousWordsEndMs). */
  carryFromMs?: number;
}) {
  const text = line.text || '♪';
  const words = sweep && hasReliableWords(line, endMs);
  const rtl = useMemo(() => isRtl(text), [text]);
  const span = useRef<HTMLSpanElement>(null);
  const viewport = useRef<HTMLSpanElement>(null);
  const glow = useRef<HTMLSpanElement>(null);
  const last = useRef({ s: '', g: '', x: -1, fs: '', fe: '' });
  const glowLog = useContext(GlowLogContext);
  const diag = useRef({ key: '', at: -Infinity });

  // Timing log only: is the glow on screen at the boundary right now, and if not, why? One row per change.
  const report = (pos: number, share: number, force: boolean) => {
    if (!glowLog || !surface) return;
    const now = performance.now();
    if (!force && now - diag.current.at < 250) return;
    diag.current.at = now;
    let state = 'absent';
    let reason = timingReason(line, endMs, sweep, glowLog.docWordTimed);
    if (!reason && glowLog.hidden) reason = 'island_hidden';
    if (!reason) reason = strengthReason(line, endMs, pos, carryFromMs);
    if (!reason) reason = renderedReason(span.current, glow.current, share);
    if (!reason) [state, reason] = playing ? ['visible', 'ok'] : ['frozen', 'paused'];
    const key = `${state} ${reason}`;
    if (key === diag.current.key) return;
    diag.current.key = key;
    const g = words ? glowStrength(line, endMs, pos, carryFromMs) : 0;
    glowLog.write(`surface=${surface} line_ms=${line.timeMs} state=${state} reason=${reason} g=${g.toFixed(3)} s=${share.toFixed(4)} playing=${playing ? 1 : 0}`);
  };
  const [overflows, setOverflows] = useState(false);

  // Cumulative canvas widths per grapheme, to turn "graphemes sung" into a share of the line's width.
  const prefix = useMemo(() => {
    if (!words) return null;
    const measure = canvasMeasure(family || 'sans-serif', 700);
    const g = graphemes(line.text.trim());
    const acc = [0];
    let sum = '';
    for (const ch of g) {
      sum += ch;
      acc.push(measure(sum, 100));
    }
    return acc;
  }, [words, line.text, family]);

  const paint = (_t?: number, force = false) => {
    const el = span.current;
    if (!el) return;
    const pos = getPos() - offsetMs;
    let share = 1;
    if (words && prefix) {
      share = sungShare(line, endMs, pos, prefix) ?? 0;
      const sv = share.toFixed(4);
      const g = glow.current;
      if (sv !== last.current.s) {
        // --s drives the gradient; --p (the same share in %) is kept for diagnostics and tests
        el.style.setProperty('--s', sv);
        el.style.setProperty('--p', `${(share * 100).toFixed(2)}%`);
        g?.style.setProperty('--s', sv);
        last.current.s = sv;
      }
      const gv = glowStrength(line, endMs, pos, carryFromMs).toFixed(3);
      if (gv !== last.current.g) {
        el.style.setProperty('--g', gv);
        g?.style.setProperty('--g', gv);
        last.current.g = gv;
      }
    }
    if (!follow) return report(pos, share, force);
    const vp = viewport.current;
    if (!vp) return report(pos, share, force);
    const textPx = el.offsetWidth;
    const vpPx = vp.clientWidth;
    const overflow = textPx - vpPx;
    const x = Math.round(words ? followScroll(textPx, vpPx, share * textPx) : revealScroll(textPx, vpPx, line.timeMs, endMs, pos));
    if (x !== last.current.x) {
      el.style.transform = x === 0 ? '' : `translateX(${rtl ? x : -x}px)`;
      if (glow.current) glow.current.style.transform = el.style.transform;
      last.current.x = x;
    }
    const fs = String(x > 0);
    const fe = String(overflow - x > 0.5);
    if (fs !== last.current.fs) vp.dataset.fadeStart = last.current.fs = fs;
    if (fe !== last.current.fe) vp.dataset.fadeEnd = last.current.fe = fe;
    report(pos, share, force);
  };

  // Does this line need per-frame work at all? Only a word-timed sweep or a collapsed line that is too long to fit.
  useLayoutEffect(() => {
    const el = span.current;
    const vp = viewport.current;
    setOverflows(!!follow && !!el && !!vp && el.offsetWidth > vp.clientWidth + 0.5);
  }, [follow, text, family]);

  useFrameLoop(playing && (words || overflows), paint);
  useLayoutEffect(() => paint(0, true)); // every render: paused, seeked and freshly started lines are painted immediately

  const body = (
    <span
      ref={span}
      className="sung"
      dir="auto"
      data-mode={words ? 'sweep' : 'line'}
      data-rtl={rtl || undefined}
      data-testid="sung-line"
      style={{ '--speed': speed } as CSSProperties}
    >
      {text}
    </span>
  );
  // Laid out exactly like the line above it (same box, font, wrapping and clamp), so its glyphs sit on the same spots.
  const glowLayer = words ? (
    <span className="sung-glow-layer" aria-hidden="true">
      <span ref={glow} className="sung-glow" data-text={text} data-rtl={rtl || undefined} data-testid="sung-glow" style={{ '--speed': speed } as CSSProperties} />
    </span>
  ) : null;
  if (!follow)
    return (
      <>
        {body}
        {glowLayer}
      </>
    );
  return (
    <span ref={viewport} className="sung-follow" data-rtl={rtl || undefined} data-fade-start="false" data-fade-end="false">
      {body}
      {glowLayer}
    </span>
  );
}
