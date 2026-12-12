import type { LyricLine } from '../shared/types';

/** Index of the line being sung at `posMs`, or -1 before the first line. */
export function findActiveIndex(lines: LyricLine[], posMs: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].timeMs <= posMs) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

/** When the line ends: the next line's start, or a short tail after the last line. */
export function lineEndMs(lines: LyricLine[], index: number, tailMs = 5000): number {
  const next = lines[index + 1];
  return next ? next.timeMs : lines[index].timeMs + tailMs;
}

/**
 * Karaoke fill (0..1) for each word of a line at `posMs`. A word fills from its
 * own start to the next word's start (the last word fills until `endMs`).
 */
export function wordFractions(line: LyricLine, endMs: number, posMs: number): number[] {
  const words = line.words ?? [];
  return words.map((w, i) => {
    const start = w.timeMs;
    // The last word ends where the source says (closing tag), otherwise when the next line starts.
    const lastEnd = line.wordsEndMs !== undefined && line.wordsEndMs > start ? Math.min(line.wordsEndMs, endMs) : endMs;
    const stop = i + 1 < words.length ? words[i + 1].timeMs : Math.max(lastEnd, start + 1);
    if (posMs <= start) return 0;
    if (posMs >= stop) return 1;
    return (posMs - start) / (stop - start);
  });
}

/** Extrapolate a player-reported position to "now" so the UI doesn't wait for the next poll. */
export function currentPositionMs(
  s: { positionMs: number; positionUpdatedAt: number; playbackRate: number; status: string; durationMs: number | null },
  nowMs: number,
): number {
  let pos = s.positionMs;
  if (s.status === 'playing') pos += Math.max(0, nowMs - s.positionUpdatedAt) * (s.playbackRate || 1);
  if (s.durationMs != null) pos = Math.min(pos, s.durationMs);
  return Math.max(0, pos);
}

// ---- sung position ---------------------------------------------------------------
//
// Plain (line-level) LRC only says when a line starts. VEX therefore never invents how fast a line is sung: a line
// without trustworthy word timing lights up as a whole at its timestamp. Only enhanced LRC with consistent per-word
// timestamps drives a left-to-right sweep, and the sweep follows those timestamps exactly.

/** User-perceived characters (grapheme clusters), so emoji and combining marks are never split. */
export function graphemes(text: string): string[] {
  const Seg = (Intl as unknown as { Segmenter?: new (l?: string, o?: { granularity: string }) => { segment(t: string): Iterable<{ segment: string }> } }).Segmenter;
  if (Seg) return Array.from(new Seg(undefined, { granularity: 'grapheme' }).segment(text), (s) => s.segment);
  return Array.from(text);
}

/** Small allowance for word stamps that sit a hair before their line's stamp or after the next line starts. */
const WORD_SLACK_MS = 500;

/**
 * Whether a line's word timing can be trusted for highlighting: the words spell the line, their stamps never go
 * backwards, and they fall inside the line's slot. Anything else is treated as line-level timing.
 */
export function hasReliableWords(line: LyricLine, endMs: number): boolean {
  const words = line.words;
  if (!words || words.length === 0) return false;
  if (words.map((w) => w.text).join('').trim() !== line.text.trim()) return false;
  let last = -Infinity;
  for (const w of words) {
    if (!Number.isFinite(w.timeMs) || w.timeMs < last) return false;
    last = w.timeMs;
  }
  return words[0].timeMs >= line.timeMs - WORD_SLACK_MS && last <= Math.max(endMs, line.timeMs) + WORD_SLACK_MS;
}

/**
 * How many graphemes of `line.text` have been sung at `posMs` (fractional inside the current word), from real word
 * timing. Returns null when the line has no reliable word timing: callers then show the whole line, not a guess.
 */
export function sungGraphemes(line: LyricLine, endMs: number, posMs: number): number | null {
  if (!hasReliableWords(line, endMs)) return null;
  const words = line.words!;
  const f = wordFractions(line, endMs, posMs);
  const joined = words.map((w) => w.text).join('');
  const lead = graphemes(joined).length - graphemes(joined.trimStart()).length;
  const total = graphemes(line.text.trim()).length;
  let start = 0; // grapheme offset of the word inside `joined`
  let head = 0;
  words.forEach((w, i) => {
    const sungLen = graphemes(w.text.trimEnd()).length; // a word's trailing space is not "sung"
    if (f[i] > 0) head = start + f[i] * sungLen;
    start += graphemes(w.text).length;
  });
  head -= lead;
  return Math.min(total, Math.max(0, head));
}

/**
 * How much of a lyrics document carries reliable word timing: sung lines (empty lines and ♪ markers are not counted),
 * word-timed lines and their words.
 */
export function wordTimingSummary(doc: { lines: LyricLine[] }): { lines: number; wordLines: number; words: number } {
  let lines = 0;
  let wordLines = 0;
  let words = 0;
  doc.lines.forEach((l, i) => {
    if (/^[\s♪♫♬♩]*$/u.test(l.text)) return;
    lines++;
    if (hasReliableWords(l, lineEndMs(doc.lines, i))) {
      wordLines++;
      words += l.words!.length;
    }
  });
  return { lines, wordLines, words };
}

/** The karaoke glow rises this fast when the first word starts (ms of playback). */
export const GLOW_RISE_MS = 120;
/** ...and settles over this long once the line's last word has been sung (ms of playback). */
export const GLOW_SETTLE_MS = 600;

/**
 * Strength (0..1) of the glow that rides the sweep boundary, from real word timing and the playback position only:
 * 0 before the first word, rising over [GLOW_RISE_MS] as it starts, 1 while the line's words are being sung, then
 * settling to 0 over [GLOW_SETTLE_MS] after the last word ends (the closing tag, or the next line). Pausing freezes it;
 * animation speed never touches it. 0 without reliable word timing: line-level lyrics get no glow.
 */
export function glowStrength(line: LyricLine, endMs: number, posMs: number): number {
  if (!hasReliableWords(line, endMs)) return 0;
  const first = line.words![0].timeMs;
  const end = Math.min(line.wordsEndMs !== undefined && line.wordsEndMs > first ? line.wordsEndMs : endMs, endMs);
  if (posMs < first) return 0;
  if (posMs <= end) return Math.min(1, (posMs - first) / GLOW_RISE_MS);
  return Math.max(0, 1 - (posMs - end) / GLOW_SETTLE_MS);
}

/**
 * Share (0..1) of the line's width that has been sung at `posMs`, from real word timing, for the gradient sweep.
 *
 * `prefix[i]` is the rendered width of the first `i` graphemes of `line.text.trim()` (shaped as one run, so kerning
 * is included). Each word is swept from its first to its last letter between its own timestamp and the next word's
 * (or the line's closing tag), at an even speed across its width, so wide and narrow letters take their natural
 * share of the word's time. The space before a word lights when that word starts; nothing moves before a word's
 * stamp. Returns null without reliable word timing: callers then light the whole line instead of guessing.
 */
export function sungShare(line: LyricLine, endMs: number, posMs: number, prefix: number[]): number | null {
  if (!hasReliableWords(line, endMs) || prefix.length < 2) return null;
  const words = line.words!;
  const f = wordFractions(line, endMs, posMs);
  const joined = words.map((w) => w.text).join('');
  const lead = graphemes(joined).length - graphemes(joined.trimStart()).length;
  const last = prefix.length - 1;
  const at = (g: number) => prefix[Math.min(last, Math.max(0, g))];
  const total = prefix[last] || 1;
  let start = 0; // grapheme offset of the word inside `joined`
  let px = 0;
  words.forEach((w, i) => {
    const all = graphemes(w.text).length;
    const g0 = start + (all - graphemes(w.text.trimStart()).length) - lead; // first letter (leading spaces skipped)
    const g1 = start + graphemes(w.text.trimEnd()).length - lead; // after the last letter (trailing space not sung)
    if (f[i] > 0 && g1 > g0) px = at(g0) + f[i] * (at(g1) - at(g0));
    start += all;
  });
  return Math.min(1, Math.max(0, px / total));
}

/**
 * Horizontal scroll (px) that keeps the sung part of a single-line lyric visible in a viewport narrower than the
 * text. The sung point sits at `anchor` (fraction of the viewport) once it gets there; the text never scrolls past
 * its start or end.
 */
export function followScroll(textPx: number, viewportPx: number, headPx: number, anchor = 0.62): number {
  const overflow = textPx - viewportPx;
  if (overflow <= 0) return 0;
  return Math.min(overflow, Math.max(0, headPx - viewportPx * anchor));
}

/** Hold at the start and finish before the next line when revealing a long line that has no word timing. */
export const REVEAL_HOLD_MS = 1200;
export const REVEAL_TAIL_MS = 800;

/**
 * Scroll (px) for a long line WITHOUT word timing in the single-line collapsed island. This is presentation, not
 * synchronisation: the line is already fully lit at its timestamp; the scroll only reveals the rest of it across the
 * line's slot (hold at the start, finish shortly before the next line).
 */
export function revealScroll(textPx: number, viewportPx: number, startMs: number, endMs: number, posMs: number): number {
  const overflow = textPx - viewportPx;
  if (overflow <= 0) return 0;
  const slot = Math.max(1, endMs - startMs);
  const hold = Math.min(REVEAL_HOLD_MS, slot * 0.25);
  const tail = Math.min(REVEAL_TAIL_MS, slot * 0.15);
  const span = Math.max(1, slot - hold - tail);
  const p = Math.min(1, Math.max(0, (posMs - startMs - hold) / span));
  return overflow * p;
}

/** True when the line's first strong character is right-to-left (Arabic, Hebrew, ...). */
export function isRtl(text: string): boolean {
  const m = /[\p{L}]/u.exec(text);
  return !!m && /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFF]/.test(m[0]);
}

/**
 * Whether the user allows a word-by-word sweep: the "Sweep" style, or "Line" style with word-by-word highlighting on.
 * Either way a sweep also needs reliable word timing in the lyrics themselves.
 */
export function lyricsSweep(music: { lyricsStyle: string; karaoke: boolean }): boolean {
  return music.lyricsStyle === 'letters' || music.karaoke;
}
