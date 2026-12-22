import { describe, expect, it } from 'vitest';
import { enterLabel, filters, rowActions } from '../src/launcher/actions';
import { validEngine } from '../src/settings/LauncherPage';
import type { LauncherRow, Settings } from '../src/shared/types';
import defaults from '../src/shared/defaults.json';

const row = (r: Partial<LauncherRow>): LauncherRow => ({ key: 'k', section: 'Files', category: 'file', title: 'a.txt', subtitle: '', target: { type: 'file', path: 'C:\\a.txt' }, available: true, reason: null, pinned: false, appKind: null, fileKind: 'document', ...r });
const ids = (r: Partial<LauncherRow>, web = true) => rowActions(row(r), web).map((a) => a.id);

describe('launcher actions', () => {
  it('offers what fits the row, Enter first', () => {
    expect(ids({})).toEqual(['run', 'reveal', 'copyPath', 'copyName', 'web']);
    expect(ids({ category: 'folder' })).toEqual(['run', 'reveal', 'copyPath', 'copyName']);
    expect(ids({ category: 'app' }, false)).toEqual(['run', 'pin', 'copyName']);
    expect(ids({ category: 'clip', subtitle: 'Copied text' })).toEqual(['run', 'web']);
    expect(ids({ category: 'clip', subtitle: 'Copied image' })).toEqual(['run']);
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
