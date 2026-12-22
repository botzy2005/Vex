import { describe, expect, it } from 'vitest';
import type { HubTimer } from '../src/shared/types';
import { doneKey, DONE_MS, elapsedShare, justFinished, soonestRunning } from '../src/island/timers';
import { resolveCompactView } from '../src/island/layout';

const base = { owner: 'countdown', label: 'Tea', durationMs: 60_000 };
const run = (id: number, endsAt: number): HubTimer => ({ ...base, id, state: 'running', endsAt });
const done = (id: number, at: number): HubTimer => ({ ...base, id, state: 'finished', at });
const NOW = 1_700_000_000_000;
const none = new Set<string>();

describe('timers on the collapsed island', () => {
  it('shows the running timer that ends first', () => {
    expect(soonestRunning([run(1, NOW + 9000), run(2, NOW + 3000), done(3, NOW)])?.id).toBe(2);
    expect(soonestRunning([{ ...base, id: 1, state: 'idle' }, { ...base, id: 2, state: 'paused', remainingMs: 5 }])).toBeNull();
  });
  it('announces only a recent end, the newest one, and only until it is seen', () => {
    const list = [done(1, NOW - 5000), done(2, NOW - 1000), done(3, NOW - DONE_MS)];
    expect(justFinished(list, NOW, none)?.id).toBe(2);
    expect(justFinished(list, NOW, new Set([`2@${NOW - 1000}`]))?.id).toBe(1);
    expect(justFinished([done(3, NOW - DONE_MS)], NOW, none)).toBeNull();
  });
  it('treats a restarted timer that ends again as a new alert', () => {
    const first = done(1, NOW - 9000);
    const second = done(1, NOW - 10);
    if (first.state !== 'finished') throw new Error();
    expect(justFinished([second], NOW, new Set([doneKey(first)]))?.id).toBe(1);
  });
  it('keeps the ring between empty and full', () => {
    const t = run(1, NOW + 15_000);
    if (t.state !== 'running') throw new Error();
    expect(elapsedShare(t, NOW)).toBeCloseTo(0.75);
    expect(elapsedShare(t, NOW + 99_000)).toBe(1);
    expect(elapsedShare(t, NOW - 99_000)).toBe(0);
  });
  it('ranks: a notification beats an ended timer, which beats transfers and music; music beats a running timer', () => {
    const a = { assistant: 'idle' as const, hasSession: true, lyricsLineVisible: false };
    expect(resolveCompactView({ ...a, notification: true, timerDone: true })).toBe('notification');
    expect(resolveCompactView({ ...a, timerDone: true, transfer: true })).toBe('timerDone');
    expect(resolveCompactView({ ...a, timer: true })).toBe('media');
    expect(resolveCompactView({ ...a, hasSession: false, timer: true, status: true })).toBe('timer');
  });
});
