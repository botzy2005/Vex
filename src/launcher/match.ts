/** Which letters of a title answer what was typed, so they can be shown stronger. */

const fold = (c: string) => c.normalize('NFD')[0].toLowerCase();
const isWord = (c: string | undefined) => !!c && /[\p{L}\p{N}]/u.test(c);

/** Ranges [from, to) in order, never overlapping. Empty when the title was found in another way (a synonym, a path). */
export function matches(title: string, query: string): Array<[number, number]> {
  const text = Array.from(title, (c) => (c.length === 1 ? fold(c) : '\u0000\u0000')).join('');
  const words = query.trim().split(/\s+/).filter(Boolean).map((w) => Array.from(w, fold).join(''));
  if (!words.length) return [];
  const hit = new Array<boolean>(text.length).fill(false);
  for (const w of words) {
    let at = -1;
    for (let i = text.indexOf(w); i >= 0; i = text.indexOf(w, i + 1)) {
      if (at < 0) at = i;
      if (!isWord(text[i - 1])) {
        at = i; // the beginning of a word is what was meant
        break;
      }
    }
    if (at >= 0) hit.fill(true, at, at + w.length);
  }
  // "vsc" stands for Visual Studio Code
  if (words.length === 1 && !hit.includes(true)) {
    let next = 0;
    const first: number[] = [];
    for (let i = 0; i < text.length && next < words[0].length; i++) {
      if (isWord(text[i]) && !isWord(text[i - 1]) && text[i] === words[0][next]) {
        first.push(i);
        next++;
      }
    }
    if (next === words[0].length && next > 1) first.forEach((i) => (hit[i] = true));
  }
  const out: Array<[number, number]> = [];
  hit.forEach((on, i) => {
    if (!on) return;
    const last = out[out.length - 1];
    if (last?.[1] === i) last[1] = i + 1;
    else out.push([i, i + 1]);
  });
  return out;
}

/** Where a jump to the next or previous group of rows lands. */
export function groupStep(sections: string[], at: number, by: 1 | -1): number {
  const starts = sections.flatMap((s, i) => (i === 0 || sections[i - 1] !== s ? [i] : []));
  if (by > 0) return starts.find((s) => s > at) ?? Math.max(0, sections.length - 1);
  return [...starts].reverse().find((s) => s < at) ?? 0;
}
