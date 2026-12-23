/** Pure helpers for the Lens window. */
import type { Area, LensCode, LensInfo, LensTask, LensWord } from '../shared/types';

export const LANGUAGES = ['Arabic', 'Chinese', 'Czech', 'Danish', 'Dutch', 'English', 'Finnish', 'French', 'German', 'Greek', 'Hebrew', 'Hindi', 'Hungarian', 'Indonesian', 'Italian', 'Japanese', 'Korean', 'Norwegian', 'Polish', 'Portuguese', 'Romanian', 'Russian', 'Spanish', 'Swedish', 'Tamil', 'Thai', 'Turkish', 'Ukrainian', 'Vietnamese'];

/** The languages to offer, with the chosen one always among them. */
export const languagesWith = (current: string) => (LANGUAGES.includes(current) ? LANGUAGES : [current, ...LANGUAGES]);

/** An answer without its last line "SEARCH: words", and those words. Works on an answer that is still arriving. */
export function splitSearch(answer: string): { text: string; search: string | null } {
  const m = /(?:^|\n)[\s*_`]*SEARCH:[ \t*_`]*([^\n]*)\s*$/i.exec(answer);
  if (m) return { text: answer.slice(0, m.index).trimEnd(), search: m[1].replace(/[*_`"“”]/g, '').trim() || null };
  // the start of that line, letter by letter
  const tail = /\n[\s*_`]*(S(?:E(?:A(?:R(?:C(?:H)?)?)?)?)?)$/.exec(answer);
  return { text: tail ? answer.slice(0, tail.index).trimEnd() : answer, search: null };
}

/** Which actions make sense. Text actions need text or a model that can read the picture itself. */
export function actionsFor(info: LensInfo | null, hasText: boolean): Array<LensTask['type']> {
  const sees = info?.sees ?? true;
  const out: Array<LensTask['type']> = [];
  if (sees) out.push('identify');
  if (sees || hasText) out.push('explain');
  if (hasText) out.push('summarize');
  if (sees || hasText) out.push('translate');
  return out;
}

/** What to hand to the clipboard for a code, and how to describe it. */
export function codeText(c: LensCode): { title: string; detail: string; copy: string; copyLabel: string } {
  switch (c.type) {
    case 'link':
      return { title: hostOf(c.url), detail: c.url, copy: c.url, copyLabel: 'Copy link' };
    case 'wifi':
      return { title: c.name, detail: c.password ? 'Wi-Fi network with a password' : 'Wi-Fi network without a password', copy: c.password ?? c.name, copyLabel: c.password ? 'Copy password' : 'Copy name' };
    case 'email':
      return { title: c.address, detail: 'Email address', copy: c.address, copyLabel: 'Copy' };
    case 'phone':
      return { title: c.number, detail: 'Phone number', copy: c.number, copyLabel: 'Copy' };
    case 'text':
      return { title: c.text, detail: 'Text in the QR code', copy: c.text, copyLabel: 'Copy' };
  }
}

export function hostOf(url: string): string {
  try {
    return new URL(url).host.replace(/^www\./, '');
  } catch {
    return url;
  }
}

/** The words from `a` to `b` (either way round), both included. */
export interface Pick {
  a: number;
  b: number;
}
const span = (p: Pick): [number, number] => [Math.min(p.a, p.b), Math.max(p.a, p.b)];

/** Outside distance of a point from a box, per axis; 0 inside. */
const away = (w: Area, x: number, y: number): [number, number] => [Math.max(w.x - x, 0, x - w.x - w.w), Math.max(w.y - y, 0, y - w.y - w.h)];

/** The word at a point, or -1. All in parts of the picture; `sx`/`sy` is how far beside a word still counts. */
export function wordAt(words: LensWord[], x: number, y: number, sx = 0, sy = 0): number {
  let best = -1;
  let least = Infinity;
  words.forEach((w, i) => {
    const [dx, dy] = away(w, x, y);
    if (dx <= sx && dy <= sy && dx + dy < least) [best, least] = [i, dx + dy];
  });
  return best;
}

/** The word a drag has reached: on the nearest line first, then the nearest along it. */
export function wordNear(words: LensWord[], x: number, y: number): number {
  let best = -1;
  let least = Infinity;
  words.forEach((w, i) => {
    const [dx, dy] = away(w, x, y);
    const d = dy * 1000 + dx;
    if (d < least) [best, least] = [i, d];
  });
  return best;
}

/** One box for each line that is touched. */
export function bars(words: LensWord[], p: Pick): Area[] {
  const [from, to] = span(p);
  const out: Array<Area & { line: number }> = [];
  for (const w of words.slice(from, to + 1)) {
    const l = out[out.length - 1];
    if (l?.line !== w.line) out.push({ x: w.x, y: w.y, w: w.w, h: w.h, line: w.line });
    else {
      const [r, b] = [Math.max(l.x + l.w, w.x + w.w), Math.max(l.y + l.h, w.y + w.h)];
      l.x = Math.min(l.x, w.x);
      l.y = Math.min(l.y, w.y);
      l.w = r - l.x;
      l.h = b - l.y;
    }
  }
  return out.map(({ line: _, ...a }) => a);
}

export function pickedText(words: LensWord[], p: Pick): string {
  const [from, to] = span(p);
  let line = words[from]?.line;
  return words.slice(from, to + 1).reduce((t, w) => {
    const gap = !t || (w.glued && w.line === line) ? '' : w.line === line ? ' ' : '\n';
    line = w.line;
    return t + gap + w.text;
  }, '');
}

/** The whole line of a word. */
export function lineOf(words: LensWord[], i: number): Pick {
  const { line } = words[i];
  const a = words.findIndex((w) => w.line === line);
  return { a, b: a + words.filter((w) => w.line === line).length - 1 };
}

/** The question behind "Explain" for a part of the text. */
export function explainPart(text: string): string {
  const t = text.trim();
  return t.length <= 60 && !t.includes('\n') ? `What does “${t}” mean here?` : `Explain this part: ${t.length > 1500 ? `${t.slice(0, 1500)}…` : t}`;
}

/** What can be asked with one click after an answer. */
export function followUps(last: LensTask | null, language: string): Array<{ label: string; question: string }> {
  const out = [{ label: 'Shorter', question: 'Make that shorter.' }, { label: 'More detail', question: 'Go into more detail.' }];
  if (last?.type !== 'translate' && language !== 'English') out.push({ label: `In ${language}`, question: `Say that in ${language}.` });
  return out;
}
