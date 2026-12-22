/**
 * Design-token guard rails (Stage 1 of the redesign).
 *
 * 1. Lint: outside src/styles/tokens.css no stylesheet may hold a literal colour, a pixel font size or a pixel corner
 *    radius. Everything goes through the tokens, so a theme change reaches every surface.
 * 2. Contrast: the role tokens of both schemes (dark and Daylight) meet WCAG ratios on the surfaces they are used on.
 */
/// <reference types="node" />
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { describe, expect, it } from 'vitest';
import { contrast, parseColor, composite, type Rgba } from '../src/shared/color';
import { readableAccent } from '../src/island/accent';

const ROOT = join(import.meta.dirname, '..');

function cssFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) return cssFiles(p);
    return p.endsWith('.css') ? [p] : [];
  });
}

/** Every stylesheet in the app, keyed by its repo-relative path with forward slashes. */
const SHEETS: Record<string, string> = Object.fromEntries(
  cssFiles(join(ROOT, 'src')).map((f) => [relative(ROOT, f).split(sep).join('/'), readFileSync(f, 'utf8')]),
);
const TOKENS = 'src/styles/tokens.css';

/** Declarations as [property, value, line] with comments removed. */
function declarations(css: string): [string, string, number][] {
  const out: [string, string, number][] = [];
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' '));
  const re = /([a-z-]+)\s*:\s*([^;{}]+);/gi;
  let m: RegExpExecArray | null;
  while ((m = re.exec(clean))) {
    const line = clean.slice(0, m.index).split('\n').length;
    out.push([m[1].toLowerCase(), m[2].trim(), line]);
  }
  return out;
}

/** Strip var() fallbacks so `var(--x, 12px)` is judged by the token, not the fallback. */
const withoutVars = (v: string) => {
  let s = v;
  for (let i = 0; i < 5; i++) s = s.replace(/var\(--[a-z0-9-]+(?:,[^()]*(?:\([^()]*\))?[^()]*)?\)/gi, 'TOKEN');
  return s;
};

const COLOUR_LITERAL = /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?)\(\s*[\d.]|\b(?:white|black|red|green|blue|gray|grey|orange|yellow|purple|pink)\b/i;
const COLOUR_PROPS = /color|background|shadow|border|outline|fill|stroke|mask|caret|accent|decoration|filter/;

describe('design tokens are the only source of literal styling values', () => {
  const files = Object.keys(SHEETS).filter((f) => f !== TOKENS);

  it('finds the app stylesheets', () => {
    expect(files.length).toBeGreaterThan(8);
  });

  for (const file of files) {
    const rel = file;
    const decls = declarations(SHEETS[file]);

    it(`${rel}: no literal colours`, () => {
      const bad = decls
        .filter(([p, v]) => (p.startsWith('--') || COLOUR_PROPS.test(p)) && COLOUR_LITERAL.test(withoutVars(v)))
        .map(([p, v, l]) => `${rel}:${l} ${p}: ${v}`);
      expect(bad).toEqual([]);
    });

    it(`${rel}: font sizes come from the type scale`, () => {
      const bad = decls
        .filter(([p, v]) => (p === 'font-size' || p === 'font') && /\d(?:px|pt|rem)\b/.test(withoutVars(v)))
        .map(([p, v, l]) => `${rel}:${l} ${p}: ${v}`);
      expect(bad).toEqual([]);
    });

    it(`${rel}: corner radii come from the radius scale`, () => {
      const bad = decls
        .filter(([p, v]) => /radius/.test(p) && /[1-9][\d.]*px\b/.test(withoutVars(v)))
        .map(([p, v, l]) => `${rel}:${l} ${p}: ${v}`);
      expect(bad).toEqual([]);
    });
  }
});

// ---------------------------------------------------------------------------------------------------------------------
// Contrast: resolve the role tokens of each scheme from tokens.css and check the pairs that carry text or meaning.

type Scope = Map<string, string>;

function block(css: string, selector: string): Scope {
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const at = clean.indexOf(selector + ' {');
  if (at < 0) throw new Error(`no block ${selector}`);
  const body = clean.slice(clean.indexOf('{', at) + 1, clean.indexOf('}', at));
  const scope: Scope = new Map();
  for (const m of body.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/gi)) scope.set(m[1], m[2].trim());
  return scope;
}

const tokens = SHEETS[TOKENS];
const palette = block(tokens, ':root');
const schemes: Record<'dark' | 'light', Scope> = {
  dark: new Map([...palette, ...block(tokens, ":root, [data-theme='dark']")]),
  light: new Map([...palette, ...block(tokens, ":root, [data-theme='dark']"), ...block(tokens, "[data-theme='light']")]),
};

function resolve(scope: Scope, value: string, depth = 0): string {
  if (depth > 12) throw new Error(`token loop at ${value}`);
  return value.replace(/var\((--[a-z0-9-]+)\)/gi, (_, name: string) => {
    const v = scope.get(name);
    if (v === undefined) throw new Error(`unknown token ${name}`);
    return resolve(scope, v, depth + 1);
  });
}

function colour(scheme: 'dark' | 'light', name: string): Rgba {
  const c = parseColor(resolve(schemes[scheme], `var(${name})`));
  if (!c) throw new Error(`${name} is not a plain colour in ${scheme}`);
  return c;
}

/** A translucent token is judged as it appears: composited over the surface it sits on. */
function ratio(scheme: 'dark' | 'light', fg: string, bg: string): number {
  const back = colour(scheme, bg);
  return contrast(composite(colour(scheme, fg), back), back);
}

describe.each(['dark', 'light'] as const)('%s scheme contrast', (scheme) => {
  const surfaces = ['--vex-bg', '--vex-surface', '--vex-elevated'];
  it.each(surfaces)('body text on %s is at least 7:1', (bg) => {
    expect(ratio(scheme, '--vex-text', bg)).toBeGreaterThanOrEqual(7);
  });
  it.each(surfaces)('secondary text on %s is at least 4.5:1', (bg) => {
    expect(ratio(scheme, '--vex-text-dim', bg)).toBeGreaterThanOrEqual(4.5);
  });
  it.each(['--vex-bg', '--vex-surface'])('hint text on %s is at least 3:1', (bg) => {
    expect(ratio(scheme, '--vex-text-faint', bg)).toBeGreaterThanOrEqual(3);
  });
  it.each(['--vex-accent', '--vex-danger', '--vex-ok', '--vex-warn', '--vex-info', '--vex-record'])(
    '%s on the window surfaces is at least 3:1',
    (fg) => {
      for (const bg of ['--vex-bg', '--vex-surface']) expect(ratio(scheme, fg, bg)).toBeGreaterThanOrEqual(3);
    },
  );
  it('status text (danger, ok) on the window background is at least 4.5:1', () => {
    expect(ratio(scheme, '--vex-danger', '--vex-bg')).toBeGreaterThanOrEqual(4.5);
    expect(ratio(scheme, '--vex-ok', '--vex-bg')).toBeGreaterThanOrEqual(4.5);
  });
  it('labels on accent, danger and ok fills are at least 4.5:1', () => {
    expect(ratio(scheme, '--vex-on-accent', '--vex-accent')).toBeGreaterThanOrEqual(4.5);
    expect(ratio(scheme, '--vex-on-danger', '--vex-danger-strong')).toBeGreaterThanOrEqual(4.5);
    expect(ratio(scheme, '--vex-on-ok', '--vex-ok')).toBeGreaterThanOrEqual(4.5);
    expect(ratio(scheme, '--vex-on-strong', '--vex-text')).toBeGreaterThanOrEqual(7);
  });
  it('the island glass keeps text readable at both ends of its gradient', () => {
    for (const end of ['--island-top', '--island-bottom']) {
      const glass = parseColor(`rgb(${resolve(schemes[scheme], `var(${end})`)})`)!;
      expect(contrast(colour(scheme, '--vex-text'), glass)).toBeGreaterThanOrEqual(7);
      expect(contrast(composite(colour(scheme, '--vex-accent'), glass), glass)).toBeGreaterThanOrEqual(3);
    }
  });
});

describe('every token a stylesheet uses exists', () => {
  const defined = new Set([...tokens.matchAll(/(--[a-z0-9-]+)\s*:/gi)].map((m) => m[1]));
  // Per-window aliases and runtime values (set from React) are defined outside tokens.css.
  for (const file of Object.keys(SHEETS)) {
    for (const m of SHEETS[file].matchAll(/(--[a-z0-9-]+)\s*:/gi)) defined.add(m[1]);
  }
  const runtime = ['--accent', '--on-accent', '--glass', '--speed', '--lyric-size', '--peek-now', '--peek-side', '--p', '--l', '--g', '--d', '--sw', '--fill', '--tile-h', '--pomo', '--lyrics-font', '--value', '--ring-stroke'];
  runtime.forEach((t) => defined.add(t));
  for (const file of Object.keys(SHEETS)) {
    const rel = file;
    it(`${rel} only references defined tokens`, () => {
      const used = [...SHEETS[file].replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/var\((--[a-z0-9-]+)/gi)].map((m) => m[1]);
      expect([...new Set(used)].filter((u) => !defined.has(u))).toEqual([]);
    });
  }
});

describe('accents are drawn readable in every scheme', () => {
  const PRESET_ACCENTS = ['#a5b4fc', '#c3c8d4', '#5eead4', '#fb923c', '#5b6cd6'];
  const surfaces = {
    dark: ['#16171c', '#0c0d10'],
    light: ['#ffffff', '#e8e8ee'],
  };
  it('keeps every preset accent exactly as chosen on the scheme its preset uses', () => {
    for (const a of ['#a5b4fc', '#c3c8d4', '#5eead4', '#fb923c']) expect(readableAccent(a, 'dark')).toBe(a);
    expect(readableAccent('#5b6cd6', 'light')).toBe('#5b6cd6');
  });
  it.each(['dark', 'light'] as const)('reaches 3:1 on the %s surfaces for presets and extreme artwork colours', (scheme) => {
    for (const a of [...PRESET_ACCENTS, '#ffffff', '#fff7c2', '#000000', '#1a1030', '#ffd60a']) {
      const c = parseColor(readableAccent(a, scheme))!;
      for (const s of surfaces[scheme]) expect(contrast(c, parseColor(s)!)).toBeGreaterThanOrEqual(3);
    }
  });
  it('deepens a pale accent for Daylight without turning it grey, so white text reads on it', () => {
    expect(readableAccent('#a5b4fc', 'light')).toBe('#5b6cd6'); // --vex-accent on Daylight
    for (const a of ['#5eead4', '#fb923c', '#ffd60a', '#f9a8d4']) {
      const c = parseColor(readableAccent(a, 'light'))!;
      expect(contrast(c, parseColor('#ffffff')!)).toBeGreaterThanOrEqual(4.5);
      const [max, min] = [Math.max(c.r, c.g, c.b), Math.min(c.r, c.g, c.b)];
      expect((max - min) / max).toBeGreaterThan(0.45);
    }
    const grey = parseColor(readableAccent('#c8c8c8', 'light'))!;
    expect([grey.g, grey.b]).toEqual([grey.r, grey.r]);
  });
  it('leaves unparseable input alone', () => {
    expect(readableAccent('not-a-colour', 'light')).toBe('not-a-colour');
  });
});
