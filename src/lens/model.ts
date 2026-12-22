/** Pure helpers for the Lens window. */
import type { LensCode, LensInfo, LensTask } from '../shared/types';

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
