import { describe, expect, it } from 'vitest';
import { formatBytes, formatEta, formatSpeed, headline, isOpen, ordered, percent, titleOf } from '../src/connect/transferFormat';
import type { ConnectTransfer } from '../src/shared/types';

const t = (o: Partial<ConnectTransfer>): ConnectTransfer => ({
  key: 'd:1', deviceId: 'd', deviceName: 'Nord', direction: 'receive', state: 'active',
  files: [{ name: 'a.jpg', size: 10, done: 0, state: 'active' }], totalBytes: 10, doneBytes: 0, speedBps: 0, etaSecs: null,
  reason: null, startedMs: 1, finishedMs: null, canRetry: false, folder: null, ...o,
});

describe('formatting', () => {
  it('bytes and speed use decimal units', () => {
    expect([0, 999, 1_000, 340_000, 1_200_000, 2_500_000_000].map(formatBytes)).toEqual(['0 B', '999 B', '1 kB', '340 kB', '1.2 MB', '2.5 GB']);
    expect(formatBytes(-1)).toBe('–');
    expect(formatBytes(NaN)).toBe('–');
    expect(formatSpeed(1_200_000)).toBe('1.2 MB/s');
  });
  it('eta is human and never invents an estimate', () => {
    expect(formatEta(null)).toBeNull();
    expect(formatEta(-3)).toBeNull();
    expect(formatEta(NaN)).toBeNull();
    expect(formatEta(0)).toBe('1 s');
    expect(formatEta(42)).toBe('42 s');
    expect(formatEta(61)).toBe('1 min');
    expect(formatEta(600)).toBe('10 min');
    expect(formatEta(3600)).toBe('1 h');
    expect(formatEta(3600 + 5 * 60)).toBe('1 h 5 min');
    expect(formatEta(3600 + 59.8 * 60)).toBe('2 h');
  });
  it('percent is clamped and an empty transfer is 100 only when done', () => {
    expect(percent(t({ doneBytes: 5 }))).toBe(50);
    expect(percent(t({ doneBytes: 9 }))).toBe(90);
    expect(percent(t({ doneBytes: 99 }))).toBe(100);
    expect(percent(t({ doneBytes: -5 }))).toBe(0);
    expect(percent(t({ totalBytes: 0, state: 'active' }))).toBe(0);
    expect(percent(t({ totalBytes: 0, state: 'done' }))).toBe(100);
  });
});

describe('wording and order', () => {
  it('titles and headlines say who and what', () => {
    expect(titleOf(t({}))).toBe('a.jpg');
    expect(titleOf(t({ files: [t({}).files[0], t({}).files[0]] }))).toBe('2 files');
    expect(headline(t({ state: 'offered' }))).toBe('Nord wants to send you a.jpg');
    expect(headline(t({ state: 'active', direction: 'send' }))).toBe('Sending a.jpg to Nord');
    expect(headline(t({ state: 'done' }))).toBe('Received a.jpg from Nord');
    expect(headline(t({ state: 'failed', direction: 'send' }))).toBe('Could not send a.jpg to Nord');
    expect(headline(t({ state: 'declined', direction: 'send' }))).toBe('Nord declined a.jpg');
    expect(headline(t({ state: 'declined' }))).toBe('You declined a.jpg from Nord');
    expect(headline(t({ state: 'cancelled', direction: 'send' }))).toBe('Cancelled a.jpg to Nord');
  });
  it('open transfers come first, newest first; history by finish time', () => {
    const list = [
      t({ key: 'a', state: 'done', startedMs: 1, finishedMs: 50 }),
      t({ key: 'b', state: 'active', startedMs: 10 }),
      t({ key: 'c', state: 'failed', startedMs: 2, finishedMs: 90 }),
      t({ key: 'd', state: 'offered', startedMs: 20 }),
    ];
    expect(ordered(list).map((x) => x.key)).toEqual(['d', 'b', 'c', 'a']);
    expect(isOpen(t({ state: 'waiting' }))).toBe(true);
    expect(isOpen(t({ state: 'declined' }))).toBe(false);
  });
});
