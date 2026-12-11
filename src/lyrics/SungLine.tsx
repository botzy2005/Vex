import { useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import type { LyricLine } from '../shared/types';
import { useFrameLoop } from '../island/hooks';
import { followScroll, graphemes, hasReliableWords, isRtl, revealScroll, sungShare } from './sync';
import { canvasMeasure } from './useTextFit';

/**
 * The active lyric line as ONE text run (natural shaping and kerning, nothing overlaps).
 *
 * - With reliable word timing (enhanced LRC, or LRCLIB's Lyricsfile merged in by the backend) and `sweep` on, the sung
 *   part is painted with a gradient that travels across the letters: within each word it moves at an even speed from
 *   the word's timestamp to the next one, driven by the extrapolated playback position (never by animation speed).
 *   One CSS variable per frame, no per-letter elements.
 * - Otherwise the whole line is lit the moment it starts. Line-level LRC says nothing about how fast a line is sung,
 *   so no sweep is invented.
 * - `follow` (collapsed island): a single line inside a clipped viewport. When it is wider than the viewport it scrolls
 *   to keep the sung part in view (word timing) or reveals the rest of the line across its slot (line timing), with
 *   edge fades only on the side that hides text.
 *
 * The line fades in when it starts (remount per line via `key`); `speed` only changes that cosmetic fade, never when a
 * line becomes active.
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
}) {
  const text = line.text || '♪';
  const words = sweep && hasReliableWords(line, endMs);
  const rtl = useMemo(() => isRtl(text), [text]);
  const span = useRef<HTMLSpanElement>(null);
  const viewport = useRef<HTMLSpanElement>(null);
  const last = useRef({ s: '', x: -1, fs: '', fe: '' });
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

  const paint = () => {
    const el = span.current;
    if (!el) return;
    const pos = getPos() - offsetMs;
    let share = 1;
    if (words && prefix) {
      share = sungShare(line, endMs, pos, prefix) ?? 0;
      const sv = share.toFixed(4);
      if (sv !== last.current.s) {
        // --s drives the gradient; --p (the same share in %) is kept for diagnostics and tests
        el.style.setProperty('--s', sv);
        el.style.setProperty('--p', `${(share * 100).toFixed(2)}%`);
        last.current.s = sv;
      }
    }
    if (!follow) return;
    const vp = viewport.current;
    if (!vp) return;
    const textPx = el.offsetWidth;
    const vpPx = vp.clientWidth;
    const overflow = textPx - vpPx;
    const x = Math.round(words ? followScroll(textPx, vpPx, share * textPx) : revealScroll(textPx, vpPx, line.timeMs, endMs, pos));
    if (x !== last.current.x) {
      el.style.transform = x === 0 ? '' : `translateX(${rtl ? x : -x}px)`;
      last.current.x = x;
    }
    const fs = String(x > 0);
    const fe = String(overflow - x > 0.5);
    if (fs !== last.current.fs) vp.dataset.fadeStart = last.current.fs = fs;
    if (fe !== last.current.fe) vp.dataset.fadeEnd = last.current.fe = fe;
  };

  // Does this line need per-frame work at all? Only a word-timed sweep or a collapsed line that is too long to fit.
  useLayoutEffect(() => {
    const el = span.current;
    const vp = viewport.current;
    setOverflows(!!follow && !!el && !!vp && el.offsetWidth > vp.clientWidth + 0.5);
  }, [follow, text, family]);

  useFrameLoop(playing && (words || overflows), paint);
  useLayoutEffect(paint); // every render: paused, seeked and freshly started lines are painted immediately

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
  if (!follow) return body;
  return (
    <span ref={viewport} className="sung-follow" data-rtl={rtl || undefined} data-fade-start="false" data-fade-end="false">
      {body}
    </span>
  );
}
