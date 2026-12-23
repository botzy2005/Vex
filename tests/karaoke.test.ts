import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { parseLrc } from '../src/lyrics/lrc';
import { GLOW_RISE_MS, GLOW_SETTLE_MS, glowStrength, hasReliableWords, issueLabel, previousWordsEndMs, lineEndMs, sungShare, WORD_SLOT_SLACK_MS, wordTimingIssue, wordTimingSummary } from '../src/lyrics/sync';

// Stage 3c: the character sweep. Text below is made-up placeholder text, not real song lyrics.

/** Prefix widths for a fake font: 'W' is 3 units wide, every other grapheme 1. */
const prefixOf = (text: string) => {
  const acc = [0];
  for (const ch of Array.from(text)) acc.push(acc[acc.length - 1] + (ch === 'W' ? 3 : 1));
  return acc;
};

describe('character sweep from word timing (stage 3c)', () => {
  const line = {
    timeMs: 0,
    text: 'Wii ab',
    words: [
      { timeMs: 0, text: 'Wii ' },
      { timeMs: 1000, text: 'ab' },
    ],
    wordsEndMs: 2000,
  };
  const prefix = prefixOf(line.text); // [0,3,4,5,6,7,8]

  it('nothing is lit before the first word is sung, everything once the line is sung', () => {
    expect(sungShare(line, 5000, -500, prefix)).toBe(0);
    expect(sungShare(line, 5000, 0, prefix)).toBe(0);
    expect(sungShare(line, 5000, 2000, prefix)).toBe(1);
    expect(sungShare(line, 5000, 4000, prefix)).toBe(1);
  });

  it('moves at an even speed across each word width, so wide letters take their natural share of the time', () => {
    // halfway through "Wii": half of its 5 units, not half of its 3 letters (which would be 3.5 units)
    expect(sungShare(line, 5000, 500, prefix)! * 8).toBeCloseTo(2.5, 6);
    // a quarter of the way through "Wii" is still inside the wide W
    expect(sungShare(line, 5000, 250, prefix)! * 8).toBeCloseTo(1.25, 6);
  });

  it('the space before a word lights when that word starts, never earlier', () => {
    expect(sungShare(line, 5000, 999, prefix)! * 8).toBeCloseTo(5, 1); // end of "Wii", space still dark
    expect(sungShare(line, 5000, 1000, prefix)! * 8).toBeCloseTo(5, 6); // "ab" starts here
    expect(sungShare(line, 5000, 1500, prefix)! * 8).toBeCloseTo(7, 6); // space + half of "ab"
  });

  it('follows the playback position only: monotonic, bounded, the same answer for the same position', () => {
    let prev = -1;
    for (let t = -100; t <= 2100; t += 7) {
      const s = sungShare(line, 5000, t, prefix)!;
      expect(s).toBeGreaterThanOrEqual(prev);
      expect(s).toBeGreaterThanOrEqual(0);
      expect(s).toBeLessThanOrEqual(1);
      expect(sungShare(line, 5000, t, prefix)).toBe(s);
      prev = s;
    }
  });

  it('without a closing tag the last word fills until the next line, as before', () => {
    const open = { ...line, wordsEndMs: undefined };
    expect(sungShare(open, 3000, 2000, prefix)! * 8).toBeCloseTo(6 + 2 * 0.5, 6);
    expect(sungShare(open, 3000, 3000, prefix)).toBe(1);
  });

  it('line-level lyrics get no sweep at all (null, never a guess)', () => {
    expect(sungShare({ timeMs: 0, text: 'Wii ab' }, 5000, 1000, prefix)).toBeNull();
    const wrong = { timeMs: 0, text: 'Wii ab', words: [{ timeMs: 0, text: 'Different' }] };
    expect(sungShare(wrong, 5000, 1000, prefix)).toBeNull();
  });

  it('words with leading spaces sweep from their first letter', () => {
    const lead = { timeMs: 0, text: 'ab cd', words: [{ timeMs: 0, text: 'ab' }, { timeMs: 1000, text: ' cd' }], wordsEndMs: 2000 };
    const p = prefixOf(lead.text);
    expect(sungShare(lead, 5000, 999, p)! * 5).toBeCloseTo(2, 2); // "ab" done, the space still dark
    expect(sungShare(lead, 5000, 1001, p)! * 5).toBeCloseTo(3, 2); // "cd" has started: the space, then "c"
    expect(sungShare(lead, 5000, 1500, p)! * 5).toBeCloseTo(4, 6);
  });
});

describe('LRCLIB word timing as produced by the backend (stage 3c)', () => {
  // Exactly the format crates/vex-core/src/lyricsfile.rs emits (see merges_words_and_keeps_every_line_stamp).
  const merged = '[ar:Band]\n[00:13.140]<00:13.179>Hello <00:13.650>world<00:14.571>\n[00:15.000]<00:15.000>Second <00:15.500>line <00:16.100>here<00:17.000>\n[00:17.50]\n[00:20.00] No words here\n';

  it('parses into word-timed lines with the closing tag as the end of the last word', () => {
    const doc = parseLrc(merged, 'LRCLIB')!;
    expect(doc.lines.map((l) => l.timeMs)).toEqual([13140, 15000, 17500, 20000]);
    expect(doc.lines[0]).toMatchObject({ text: 'Hello world', wordsEndMs: 14571 });
    expect(doc.lines[0].words).toEqual([{ timeMs: 13179, text: 'Hello ' }, { timeMs: 13650, text: 'world' }]);
    expect(doc.lines[3].words).toBeUndefined();
  });

  it('word-timed lines pass the reliability check; unmatched lines stay line-level', () => {
    const doc = parseLrc(merged, 'LRCLIB')!;
    const ok = doc.lines.map((l, i) => hasReliableWords(l, lineEndMs(doc.lines, i)));
    expect(ok).toEqual([true, true, false, false]);
  });

  it('the line stamps are the same as the line-level lyrics they came from', () => {
    const plain = parseLrc('[ar:Band]\n[00:13.14] Hello world\n[00:15.00] Second line here\n[00:17.50]\n[00:20.00] No words here\n', 'LRCLIB')!;
    const doc = parseLrc(merged, 'LRCLIB')!;
    expect(doc.lines.map((l) => [l.timeMs, l.text])).toEqual(plain.lines.map((l) => [l.timeMs, l.text]));
  });

  it('the sweep reaches the end of the line when singing ends, not when the next line starts', () => {
    const doc = parseLrc(merged, 'LRCLIB')!;
    const l = doc.lines[0];
    const p = prefixOf(l.text);
    expect(sungShare(l, lineEndMs(doc.lines, 0), 14571, p)).toBe(1);
    expect(sungShare(l, lineEndMs(doc.lines, 0), 13179, p)).toBe(0);
  });
});

describe('word timing summary (diagnostics)', () => {
  it('counts sung lines, word-timed lines and words', () => {
    const doc = parseLrc('[00:01.000]<00:01.000>a <00:01.500>b<00:02.000>\n[00:03.00]\n[00:03.50] ♪\n[00:04.00]plain line\n', 'LRCLIB')!;
    expect(wordTimingSummary(doc)).toEqual({ lines: 2, wordLines: 1, words: 2, issues: { no_words: 1 } });
  });
  it('the real record: 29 of 30 sung lines word-timed (♪ markers not counted), 185 words', () => {
    const doc = parseLrc(readFileSync(new URL('./fixtures/lrclib-24154067-merged.lrc', import.meta.url), 'utf8'), 'LRCLIB')!;
    expect(wordTimingSummary(doc)).toEqual({ lines: 30, wordLines: 29, words: 185, issues: { no_words: 1 } });
  });
});

describe('why a line has no usable word timing (glow diagnostics)', () => {
  const line = (timeMs: number, words: [string, number][], text = words.map((w) => w[0]).join('')) => ({ timeMs, text, words: words.map(([t, ms]) => ({ text: t, timeMs: ms })) });
  it('names the problem', () => {
    expect(wordTimingIssue({ timeMs: 1000, text: 'plain' }, 3000)).toEqual({ kind: 'no_words' });
    expect(wordTimingIssue(line(1000, [['a ', 1000], ['b', 1500]], 'a c'), 3000)).toEqual({ kind: 'text_mismatch' });
    expect(wordTimingIssue(line(1000, [['a ', 1500], ['b', 1200]]), 3000)).toEqual({ kind: 'out_of_order', word: 1 });
    expect(wordTimingIssue(line(5000, [['a ', 3500], ['b', 4000]]), 8000)).toEqual({ kind: 'before_line', ms: 1500 });
    expect(wordTimingIssue(line(1000, [['a ', 1000], ['b', 4600]]), 3000)).toEqual({ kind: 'after_slot', ms: 1600 });
    expect(issueLabel({ kind: 'before_line', ms: 1500.4 })).toBe('before_line:1500');
    expect(issueLabel({ kind: 'out_of_order', word: 1 })).toBe('out_of_order@1');
  });
  it('accepts words up to WORD_SLOT_SLACK_MS (the backend pairing tolerance) outside their line\'s slot', () => {
    expect(WORD_SLOT_SLACK_MS).toBe(1000);
    expect(wordTimingIssue(line(5000, [['a ', 4000], ['b', 4500]]), 8000)).toBeNull();
    expect(wordTimingIssue(line(5000, [['a ', 3999], ['b', 4500]]), 8000)?.kind).toBe('before_line');
    expect(wordTimingIssue(line(1000, [['a ', 1000], ['b', 4000]]), 3000)).toBeNull();
  });
  it('the real record whose word stamps start up to 1 s before the synced stamp: every line is word-timed', () => {
    // LRCLIB 34325089. On the laptop (12 Dec) only 29 of these 55 lines swept and glowed: the other 26 start 510-1000 ms
    // before their synced stamp, which the backend accepts (LINE_MATCH_MS) and the UI used to reject (500 ms).
    const doc = parseLrc(readFileSync(new URL('./fixtures/lrclib-34325089-merged.lrc', import.meta.url), 'utf8'), 'LRCLIB')!;
    const early = doc.lines.filter((l) => l.words && l.timeMs - l.words[0].timeMs > 500);
    expect(early.length).toBe(26);
    expect(Math.max(...early.map((l) => l.timeMs - l.words![0].timeMs))).toBe(1000);
    expect(wordTimingSummary(doc)).toMatchObject({ lines: 55, wordLines: 55, issues: {} });
  });
});

describe('real LRCLIB records through the real pipeline (stage 3c, lyric letters masked)', () => {
  // Produced by crates/vex-core (merge_word_timing) from real LRCLIB records; the Rust tests assert these files are
  // exactly what the backend emits, so the two halves cannot drift apart.
  const read = (name: string) => readFileSync(new URL(`./fixtures/${name}`, import.meta.url), 'utf8');
  const prefixFor = (text: string) => {
    const acc = [0];
    for (const ch of Array.from(text)) acc.push(acc[acc.length - 1] + (ch === ' ' ? 0.5 : 1));
    return acc;
  };

  for (const [name, wordLines] of [['lrclib-24154067-merged.lrc', 29], ['lrclib-7841485-excerpt-merged.lrc', 5], ['lrclib-34325089-merged.lrc', 55]] as const) {
    it(`${name}: every word-tagged line reaches the UI with reliable word timing`, () => {
      const raw = read(name);
      const doc = parseLrc(raw, 'LRCLIB')!;
      const reliable = doc.lines.filter((l, i) => hasReliableWords(l, lineEndMs(doc.lines, i)));
      expect(reliable.length).toBe(wordLines);
      expect(wordTimingSummary(doc).wordLines).toBe(wordLines);
      expect(raw.split('\n').filter((l) => l.includes('<')).length).toBe(wordLines);
    });

    it(`${name}: the sweep only ever moves forward through each line, from unlit to fully lit`, () => {
      const doc = parseLrc(read(name), 'LRCLIB')!;
      doc.lines.forEach((l, i) => {
        const end = lineEndMs(doc.lines, i);
        if (!hasReliableWords(l, end)) return;
        const prefix = prefixFor(l.text.trim());
        let prev = -1;
        for (let t = l.timeMs - 200; t <= Math.min(end, l.timeMs + 20_000); t += 25) {
          const s = sungShare(l, end, t, prefix)!;
          expect(s).toBeGreaterThanOrEqual(prev);
          prev = s;
        }
        expect(sungShare(l, end, l.words![0].timeMs, prefix)).toBe(0);
        expect(sungShare(l, end, end, prefix)).toBe(1);
      });
    }, 30_000); // many steps: on a busy machine the usual five seconds are not enough
  }
});

describe('glow across line changes', () => {
  const doc = parseLrc('[00:01.000]<00:01.000>a <00:01.500>b<00:02.000>\n[00:02.000]<00:02.000>c <00:02.500>d<00:03.000>\n[00:05.000]<00:05.000>e<00:06.000>\n[00:07.00]plain\n[00:08.000]<00:08.000>f<00:09.000>\n', 'LRCLIB')!;
  const [, b, e, , f] = doc.lines;
  it('a line sung straight on from the previous one starts at full strength, not from zero', () => {
    expect(previousWordsEndMs(doc.lines, 1)).toBe(2000);
    expect(glowStrength(b, 5000, 2000, 2000)).toBe(1);
    expect(glowStrength(b, 5000, 2000)).toBe(0); // without the carry it would dip to zero and rise again
  });
  it('after a pause in the singing it rises from where the previous glow had settled to', () => {
    expect(previousWordsEndMs(doc.lines, 2)).toBe(3000);
    expect(glowStrength(e, 7000, 5000, 3000)).toBe(0); // 2 s of silence: settled long ago
    const half = GLOW_SETTLE_MS / 2;
    expect(glowStrength(e, 7000, 5000, 5000 - half)).toBeCloseTo(0.5, 5);
    expect(glowStrength(e, 7000, 5000 + GLOW_RISE_MS / 2, 5000 - half)).toBeCloseTo(0.75, 5);
  });
  it('no carry after a line without word timing, nor before the first word', () => {
    expect(previousWordsEndMs(doc.lines, 4)).toBeUndefined();
    expect(previousWordsEndMs(doc.lines, 0)).toBeUndefined();
    expect(glowStrength(f, 10000, 7999, 7990)).toBe(0);
  });
});

describe('karaoke glow strength (stage 3c visual refinement)', () => {
  const line = { timeMs: 0, text: 'Wii ab', words: [{ timeMs: 200, text: 'Wii ' }, { timeMs: 1000, text: 'ab' }], wordsEndMs: 2000 };

  it('is off before the first word and rises as it starts', () => {
    expect(glowStrength(line, 5000, 0)).toBe(0);
    expect(glowStrength(line, 5000, 199)).toBe(0);
    expect(glowStrength(line, 5000, 200)).toBe(0);
    expect(glowStrength(line, 5000, 200 + GLOW_RISE_MS / 2)).toBeCloseTo(0.5, 6);
    expect(glowStrength(line, 5000, 200 + GLOW_RISE_MS)).toBe(1);
  });

  it('stays on while the words are sung and settles after the last one ends', () => {
    expect(glowStrength(line, 5000, 1500)).toBe(1);
    expect(glowStrength(line, 5000, 2000)).toBe(1);
    expect(glowStrength(line, 5000, 2000 + GLOW_SETTLE_MS / 2)).toBeCloseTo(0.5, 6);
    expect(glowStrength(line, 5000, 2000 + GLOW_SETTLE_MS)).toBe(0);
    expect(glowStrength(line, 5000, 4000)).toBe(0);
  });

  it('without a closing tag it settles from the next line', () => {
    const open = { ...line, wordsEndMs: undefined };
    expect(glowStrength(open, 3000, 2999)).toBe(1);
    expect(glowStrength(open, 3000, 3000 + GLOW_SETTLE_MS / 4)).toBeCloseTo(0.75, 6);
  });

  it('depends on the playback position only (same position, same glow) and never on line-level lyrics', () => {
    for (let t = -100; t < 3000; t += 37) expect(glowStrength(line, 5000, t)).toBe(glowStrength(line, 5000, t));
    expect(glowStrength({ timeMs: 0, text: 'plain line' }, 5000, 1000)).toBe(0);
    expect(glowStrength({ timeMs: 0, text: 'Wii ab', words: [{ timeMs: 0, text: 'Other' }] }, 5000, 500)).toBe(0);
  });
});
