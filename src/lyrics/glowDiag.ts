import { createContext } from 'react';
import type { LyricLine } from '../shared/types';
import { glowStrength, issueLabel, wordTimingIssue } from './sync';

/**
 * Glow diagnostics for the developer timing log.
 *
 * When the log is on, each surface that shows the active line (collapsed pill, Music panel, Lyrics tab) checks the glow
 * it actually rendered and writes a `glow` row whenever the answer changes: whether the glow is visible at the sweep
 * boundary, and if not, why. Nothing here runs while the log is off.
 */

/** Where a line is shown. */
export type GlowSurface = 'pill' | 'music' | 'lyrics';

/** Provided by the island while the timing log is on (null otherwise: no checks, no cost). */
export interface GlowLog {
  write(note: string): void;
  /** The island is slid away (auto-hide). */
  hidden: boolean;
  /** The loaded lyrics carry word timing on at least one line. */
  docWordTimed: boolean;
}

export const GlowLogContext = createContext<GlowLog | null>(null);

/**
 * Why a line gets no glow before anything is rendered, from the timing alone (null: it should glow):
 * - `sweep_off`: the user chose line-by-line highlighting;
 * - `line_level`: the lyrics have no word timing at all (glow intentionally unavailable);
 * - `no_word_timing`: this line has no word stamps, although other lines do;
 * - `invalid_word_timing:<problem>`: it has word stamps that cannot be trusted (see wordTimingIssue).
 */
export function timingReason(line: LyricLine, endMs: number, sweep: boolean, docWordTimed: boolean): string | null {
  if (!sweep) return 'sweep_off';
  const issue = wordTimingIssue(line, endMs);
  if (!issue) return null;
  if (issue.kind === 'no_words') return docWordTimed ? 'no_word_timing' : 'line_level';
  return `invalid_word_timing:${issueLabel(issue)}`;
}

/** Why the glow strength is zero at `posMs` on a word-timed line (null: it is above zero). */
export function strengthReason(line: LyricLine, endMs: number, posMs: number, carryFromMs?: number): string | null {
  if (glowStrength(line, endMs, posMs, carryFromMs) > 0) return null;
  return posMs < line.words![0].timeMs ? 'before_first_word' : 'line_sung';
}

/** Short name of an element for a log row: its test id, else its first class, else its tag. */
function nameOf(e: Element): string {
  const h = e as HTMLElement;
  return String(h.dataset?.testid || (typeof h.className === 'string' && h.className.split(' ')[0]) || e.tagName).toLowerCase();
}

/** Relative luminance (WCAG) of an sRGB colour. */
function luminance([r, g, b]: number[]): number {
  const lin = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function contrast(a: number[], b: number[]): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

/** First colour in a computed CSS value (rgb()/rgba(), as getComputedStyle reports them), alpha applied over `under`. */
export function firstColour(value: string, under: number[]): number[] | null {
  const m = /rgba?\(([^)]+)\)/.exec(value);
  if (!m) return null;
  const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
  if (p.length < 3 || p.slice(0, 3).some((v) => !Number.isFinite(v))) return null;
  const a = p.length > 3 && Number.isFinite(p[3]) ? p[3] : 1;
  return p.slice(0, 3).map((c, i) => c * a + under[i] * (1 - a));
}

/** The glow core must stand out this much from the island surface behind it (WCAG contrast ratio). */
export const GLOW_MIN_CONTRAST = 1.5;

/** Point on screen where the sweep boundary sits, from the visible line's boxes and the sung share `s`. */
export function boundaryPoint(line: HTMLElement, s: number): { x: number; y: number } | null {
  const rects = [...line.getClientRects()].filter((r) => r.width > 0 && r.height > 0);
  if (!rects.length) return null;
  const rtl = line.dataset.rtl !== undefined;
  const total = rects.reduce((sum, r) => sum + r.width, 0);
  let left = Math.min(1, Math.max(0, s)) * total;
  for (const r of rects) {
    if (left <= r.width || r === rects[rects.length - 1]) {
      const d = Math.min(left, r.width);
      return { x: rtl ? r.right - d : r.left + d, y: r.top + r.height / 2 };
    }
    left -= r.width;
  }
  return null;
}

/**
 * Checks what the browser actually rendered for a glow that should be showing. Returns null when the glow is drawn at
 * the boundary, otherwise one of:
 * - `not_rendered`: the glow element is missing, not displayed, invisible, has no box or no halo;
 * - `opacity_zero:<element>`: its strength is above zero but it, or a box it sits in, is fully transparent;
 * - `fading_in:<element>`: the same, while that box is still animating in (a panel opening, the island appearing);
 * - `clipped`: the boundary lies outside a clipping box (a scroll viewport, the lyric stage, the island);
 * - `scrolling_into_view`: the same, while the lyrics list is still sliding the active line into view;
 * - `covered:<element>`: another element sits on top of the boundary;
 * - `low_contrast:<ratio>`: the glow core barely differs from the island surface.
 */
export function renderedReason(line: HTMLElement | null, glow: HTMLElement | null, s: number): string | null {
  if (!line || !glow || !glow.isConnected) return 'not_rendered';
  const cs = getComputedStyle(glow);
  const layer = glow.parentElement;
  if (cs.display === 'none' || cs.visibility !== 'visible' || (layer && getComputedStyle(layer).display === 'none')) return 'not_rendered';
  if (!cs.textShadow || cs.textShadow === 'none') return 'not_rendered';
  const box = glow.getBoundingClientRect();
  if (box.width < 1 || box.height < 1) return 'not_rendered';
  if (Number(cs.opacity) <= 0.001) return 'opacity_zero:glow';
  for (let e: HTMLElement | null = layer; e && e !== document.body; e = e.parentElement) {
    if (Number(getComputedStyle(e).opacity) <= 0.001) {
      // a panel or the island still fading in is a moment, not a fault: say which element and that it is animating
      const moving = typeof e.getAnimations === 'function' && e.getAnimations().some((an) => an.playState === 'running');
      return `${moving ? 'fading_in' : 'opacity_zero'}:${nameOf(e)}`;
    }
    if (e.dataset.testid === 'island') break;
  }
  const p = boundaryPoint(line, s);
  if (!p) return 'not_rendered';
  // every ancestor that clips its content (and the island itself) must contain the boundary
  let clipped = p.x < 0 || p.y < 0 || p.x > window.innerWidth || p.y > window.innerHeight;
  for (let e: HTMLElement | null = line.parentElement; e && e !== document.body && !clipped; e = e.parentElement) {
    const st = getComputedStyle(e);
    const island = e.dataset.testid === 'island';
    if (island || st.overflowX !== 'visible' || st.overflowY !== 'visible') {
      const r = e.getBoundingClientRect();
      clipped = p.x < r.left - 0.5 || p.x > r.right + 0.5 || p.y < r.top - 0.5 || p.y > r.bottom + 0.5;
    }
    if (island) break;
  }
  if (clipped) {
    // the lyrics list sliding the active line into view after a jump is a moment, not a fault
    for (let e: HTMLElement | null = line; e && e !== document.body; e = e.parentElement) {
      if (typeof e.getAnimations === 'function' && e.getAnimations().some((an) => an.playState === 'running')) return 'scrolling_into_view';
      if (e.dataset.testid === 'island') break;
    }
    return 'clipped';
  }
  // the top element at the boundary must be the line itself or something it sits in (the glow layer ignores pointers)
  const top = document.elementFromPoint(Math.round(p.x), Math.round(p.y));
  if (top && top !== line && !top.contains(line) && !line.contains(top)) {
    return `covered:${nameOf(top)}`;
  }
  // contrast of the glow core against the island surface
  const island = glow.closest<HTMLElement>('[data-testid=island]');
  if (island) {
    const surf = getComputedStyle(island).getPropertyValue('--surface-top').trim();
    const bg = surf ? surf.split(/[\s,]+/).map(Number).slice(0, 3) : null;
    const core = bg && bg.length === 3 && bg.every(Number.isFinite) ? firstColour(cs.textShadow, bg) : null;
    if (bg && core) {
      const c = contrast(core, bg);
      if (c < GLOW_MIN_CONTRAST) return `low_contrast:${c.toFixed(2)}`;
    }
  }
  return null;
}
