import { describe, expect, it } from 'vitest';
import { enterLabel, filters, rowActions } from '../src/launcher/actions';
import { groupStep, matches } from '../src/launcher/match';
import { validEngine } from '../src/settings/LauncherPage';
import type { LauncherRow, Settings } from '../src/shared/types';
import defaults from '../src/shared/defaults.json';

const row = (r: Partial<LauncherRow>): LauncherRow => ({ key: 'k', section: 'Files', category: 'file', title: 'a.txt', subtitle: '', target: { type: 'file', path: 'C:\\a.txt' }, available: true, reason: null, pinned: false, appKind: null, fileKind: 'document', ...r });
const ids = (r: Partial<LauncherRow>, web = true, ai: string | null = null) => rowActions(row(r), { web, ai, language: 'German' }).map((a) => a.id);

describe('launcher actions', () => {
  it('offers what fits the row, Enter first', () => {
    expect(ids({})).toEqual(['run', 'look', 'reveal', 'copyPath', 'copyName', 'web']);
    expect(ids({ fileKind: 'image' }, false)).toEqual(['run', 'lens', 'look', 'reveal', 'copyPath', 'copyName']);
    expect(ids({ category: 'folder' })).toEqual(['run', 'look', 'reveal', 'copyPath', 'copyName']);
    expect(ids({ category: 'app' }, false)).toEqual(['run', 'pin', 'copyName']);
    expect(ids({ category: 'clip', subtitle: 'Copied text' })).toEqual(['run', 'look', 'note', 'web', 'forget']);
    expect(ids({ category: 'clip', subtitle: 'Copied text' }, false, 'Ollama')).toEqual(['run', 'look', 'note', 'explain', 'summarize', 'translate', 'forget']);
    expect(ids({ category: 'app', appKind: 'desktop' }, false)).toEqual(['run', 'pin', 'admin', 'copyName']);
    expect(ids({ category: 'command', target: { type: 'command', action: { type: 'calc', expression: '1+1', result: '2' } } })).toEqual(['run', 'copySum', 'note']);
    expect(ids({ category: 'clip', subtitle: 'Copied image' })).toEqual(['run', 'lens', 'look', 'forget']);
    expect(ids({ category: 'app', available: false }, false)).toEqual(['pin', 'copyName']);
  });
  it('says what Enter does', () => {
    const control = (what: object) => enterLabel(row({ category: 'command', target: { type: 'command', action: { type: 'control', what } } as LauncherRow['target'] }));
    expect(control({ do: 'openHub' })).toBe('Open');
    expect(control({ do: 'lock' })).toBe('Run');
    expect(enterLabel(row({ category: 'clip' }))).toBe('Copy');
  });
  it('lists only the filters that are switched on', () => {
    const l = defaults.launcher as Settings['launcher'];
    expect(filters(l).map((f) => f.id)).toEqual(['all', 'apps', 'files', 'clipboard', 'actions', 'settings']);
    expect(filters({ ...l, commands: false, windowsSettings: false, files: false }).map((f) => f.id)).toEqual(['all', 'apps', 'clipboard']);
  });
  it('accepts only a full https search address with one place for the text', () => {
    expect(validEngine('https://example.org/find?q=%s&x=1')).toBe(true);
    for (const bad of ['', 'http://a.io/?q=%s', 'https://a.io/?q=', 'https://%s.io/', 'https://u@a.io/%s', 'https://a.io/%s%s', 'javascript:%s']) expect(validEngine(bad), bad).toBe(false);
  });
});

describe('the letters that answer the search', () => {
  const marked = (t: string, q: string) => matches(t, q).map(([a, b]) => t.slice(a, b));
  it('are the typed words, at the beginning of a word if they can be', () => {
    expect(marked('budget 2026.xlsx', 'budget')).toEqual(['budget']);
    expect(marked('Notepad and pad', 'pad')).toEqual(['pad']);
    expect(matches('Notepad and pad', 'pad')).toEqual([[12, 15]]);
    expect(marked('Übersicht März', 'uber marz')).toEqual(['Über', 'März']);
    expect(marked('Wi-Fi', 'wi fi')).toEqual(['Wi', 'Fi']);
  });
  it('or the first letters, or nothing', () => {
    expect(marked('Visual Studio Code', 'vsc')).toEqual(['V', 'S', 'C']);
    expect(matches('Bluetooth and devices', 'headphones')).toEqual([]);
    expect(matches('a', '  ')).toEqual([]);
    expect(marked('😀 Party plan', 'plan')).toEqual(['plan']);
  });
  it('and groups can be stepped through', () => {
    const s = ['Apps', 'Apps', 'Files', 'Files', 'Web'];
    expect([groupStep(s, 0, 1), groupStep(s, 2, 1), groupStep(s, 4, 1), groupStep(s, 3, -1), groupStep(s, 2, -1), groupStep([], 0, 1)]).toEqual([2, 4, 4, 2, 0, 0]);
  });
});
