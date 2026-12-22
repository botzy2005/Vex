import { describe, expect, it } from 'vitest';
import { actionsFor, codeText, hostOf, languagesWith, splitSearch } from '../src/lens/model';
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
