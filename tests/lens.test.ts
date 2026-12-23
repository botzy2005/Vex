import { describe, expect, it } from 'vitest';
import { actionsFor, bars, codeText, explainPart, followUps, hostOf, languagesWith, lineOf, pickedText, splitSearch, wordAt, wordNear } from '../src/lens/model';
import { sentNote } from '../src/lens/useLensChat';
import type { LensInfo } from '../src/shared/types';

const info = (p: Partial<LensInfo>): LensInfo => ({ provider: 'Ollama', model: 'm', problem: null, local: true, allowed: true, sees: true, web: false, ...p });

describe('the search line of an answer', () => {
  it('is taken off and used', () => {
    expect(splitSearch('A chair.\n\nSEARCH: Eames DSW chair')).toEqual({ text: 'A chair.', search: 'Eames DSW chair' });
    expect(splitSearch('A chair.\n**SEARCH:** "Eames chair"\n')).toEqual({ text: 'A chair.', search: 'Eames chair' });
    expect(splitSearch('SEARCH: x')).toEqual({ text: '', search: 'x' });
  });
  it('never flashes up while the answer arrives', () => {
    const full = 'A chair.\nSEARCH: Eames';
    for (let i = 9; i <= full.length; i++) expect(splitSearch(full.slice(0, i)).text.trimEnd()).toBe('A chair.');
  });
  it('leaves other answers alone', () => {
    for (const t of ['Press the SEARCH button.', 'A\nSome text', 'One\nSEARCH: a\nmore text', '']) expect(splitSearch(t)).toEqual({ text: t, search: null });
  });
});

describe('actions', () => {
  it('depend on text and on what the model can do', () => {
    expect(actionsFor(info({}), true)).toEqual(['identify', 'explain', 'summarize', 'translate']);
    expect(actionsFor(info({}), false)).toEqual(['identify', 'explain', 'translate']);
    expect(actionsFor(info({ sees: false }), true)).toEqual(['explain', 'summarize', 'translate']);
    expect(actionsFor(info({ sees: false }), false)).toEqual([]);
  });
  it('always offer the chosen language', () => {
    expect(languagesWith('Welsh')[0]).toBe('Welsh');
    expect(languagesWith('German').filter((l) => l === 'German')).toHaveLength(1);
  });
});

it('codes are described and copied usefully', () => {
  expect(codeText({ type: 'link', url: 'https://www.example.com/a' })).toMatchObject({ title: 'example.com', copy: 'https://www.example.com/a' });
  expect(codeText({ type: 'wifi', name: 'Home', password: 'pw', security: 'WPA' })).toMatchObject({ title: 'Home', copy: 'pw', copyLabel: 'Copy password' });
  expect(JSON.stringify({ ...codeText({ type: 'wifi', name: 'Home', password: 'pw', security: 'WPA' }), copy: '' })).not.toContain('"pw"');
  expect(hostOf('not a url')).toBe('not a url');
});

it('says when less than the picture was sent', () => {
  const a = { requestId: 1, message: '', picture: true, cut: false };
  expect(sentNote(a)).toBeUndefined();
  expect(sentNote({ ...a, picture: false, cut: true })).toBe('Only the text was sent. The text was long, so only the beginning was sent');
});

describe('text on the picture', () => {
  const w = (text: string, x: number, line: number, glued = false) => ({ text, line, glued, x, y: 0.1 + line * 0.2, w: 0.1, h: 0.1 });
  const words = [w('Open', 0.1, 0), w('daily', 0.25, 0), w('東', 0.1, 1), w('京', 0.2, 1, true), w('駅', 0.1, 2, true)];
  it('is found under the pointer, and near it while dragging', () => {
    expect([wordAt(words, 0.3, 0.15), wordAt(words, 0.22, 0.15), wordAt(words, 0.22, 0.15, 0.03, 0.02), wordAt([], 0, 0)]).toEqual([1, -1, 0, -1]);
    expect(wordNear(words, 0.9, 0.33)).toBe(3); // far to the right of the second line
    expect(wordNear(words, 0.9, 0.99)).toBe(4);
  });
  it('is read in order whichever way it was dragged', () => {
    for (const p of [{ a: 1, b: 4 }, { a: 4, b: 1 }]) expect(pickedText(words, p)).toBe('daily\n東京\n駅');
    expect(lineOf(words, 3)).toEqual({ a: 2, b: 3 });
    const b = bars(words, { a: 1, b: 3 });
    expect(b).toHaveLength(2);
    expect(b[1].x).toBeCloseTo(0.1);
    expect(b[1].w).toBeCloseTo(0.2);
  });
  it('can be explained, and answers followed up', () => {
    expect(explainPart(' daily ')).toBe('What does “daily” mean here?');
    expect(explainPart('x'.repeat(5000)).length).toBeLessThan(1600);
    expect(followUps({ type: 'identify' }, 'German').map((f) => f.label)).toEqual(['Shorter', 'More detail', 'In German']);
    expect(followUps({ type: 'translate', language: 'German' }, 'German')).toHaveLength(2);
  });
});
