import { describe, expect, it } from 'vitest';
import type { ConnectTransfer } from '../src/shared/types';
import { activitySignature, buildModel, compactText, createCoalescedRunner, directionText, fileKind } from '../src/island/transfers';

const NOW = 1_000_000;
const none = new Set<string>();

function tx(key: string, over: Partial<ConnectTransfer> = {}): ConnectTransfer {
  return {
    key, deviceId: key.split(':')[0], deviceName: 'Nord', direction: 'receive', state: 'active',
    files: [{ name: 'photo.jpg', size: 1000, done: 0, state: 'active' }],
    totalBytes: 1000, doneBytes: 0, speedBps: 0, etaSecs: null, reason: null,
    startedMs: NOW - 10_000, finishedMs: null, canRetry: false, folder: null, ...over,
  };
}
const model = (list: ConnectTransfer[], o: { now?: number; resultMs?: number; sel?: string | null; dismissed?: Set<string> } = {}) =>
  buildModel({ list, nowMs: o.now ?? NOW, resultMs: o.resultMs ?? 5000, selectedKey: o.sel ?? null, dismissed: o.dismissed ?? none });

describe('transfer started', () => {
  it('shows nothing when there is nothing', () => {
    const m = model([]);
    expect(m.current).toBeNull();
    expect(m.expiresAtMs).toBeNull();
    expect(m.activeCount + m.offeredCount).toBe(0);
  });
  it('an offer from the phone needs an answer and is shown first', () => {
    const m = model([tx('d:1', { state: 'offered' })]);
    expect(m.current?.key).toBe('d:1');
    expect(m.offeredCount).toBe(1);
    expect(compactText(m.current!)).toEqual({ kind: 'offer', title: 'Nord wants to send photo.jpg', percent: null });
  });
  it('our own send waits for the phone, then becomes active', () => {
    expect(compactText(model([tx('d:2', { direction: 'send', state: 'waiting' })]).current!).kind).toBe('waiting');
    expect(model([tx('d:2', { direction: 'send', state: 'active' })]).current?.state).toBe('active');
  });
});

describe('progress updates', () => {
  it('percent follows the bytes and the current transfer does not change while it moves', () => {
    const a = tx('d:1', { doneBytes: 100 });
    const b = tx('d:3', { doneBytes: 0, startedMs: NOW - 5000 });
    const m1 = model([a, b]);
    const m2 = model([{ ...a, doneBytes: 640 }, b]);
    expect(m1.current?.key).toBe('d:1');
    expect(m2.current?.key).toBe('d:1');
    expect(compactText(m1.current!).percent).toBe(10);
    expect(compactText(m2.current!).percent).toBe(64);
  });
  it('the signature changes when a transfer appears or changes state, not on progress alone', () => {
    const a = tx('d:1', { doneBytes: 100 });
    expect(activitySignature(model([a]))).toBe(activitySignature(model([{ ...a, doneBytes: 900 }])));
    expect(activitySignature(model([a]))).not.toBe(activitySignature(model([{ ...a, state: 'done', finishedMs: NOW }])));
    expect(activitySignature(model([a]))).not.toBe(activitySignature(model([a, tx('d:3')])));
  });
  it('a zero-byte or fully transferred file reads as 100% only when done', () => {
    expect(compactText(tx('d:1', { totalBytes: 0 })).percent).toBe(0);
    expect(compactText(tx('d:1', { doneBytes: 1000 })).percent).toBe(100);
  });
});

describe('results: completed, failed, cancelled, declined', () => {
  const finished = (state: ConnectTransfer['state'], extra: Partial<ConnectTransfer> = {}) =>
    tx('d:1', { state, finishedMs: NOW - 1000, doneBytes: state === 'done' ? 1000 : 400, ...extra });

  it('a result is shown for the configured time and then leaves the collapsed island', () => {
    const t = finished('done');
    expect(model([t], { now: NOW }).current?.key).toBe('d:1');
    expect(model([t], { now: NOW }).expiresAtMs).toBe(NOW - 1000 + 5000);
    expect(model([t], { now: NOW + 3999 }).current?.key).toBe('d:1');
    expect(model([t], { now: NOW + 4000 }).current).toBeNull();
    expect(model([t], { now: NOW + 4000 }).expiresAtMs).toBeNull();
  });
  it('a longer delay keeps the result longer', () => {
    expect(model([finished('done')], { now: NOW + 4000, resultMs: 10_000 }).current).not.toBeNull();
  });
  it('wording for each end state', () => {
    expect(compactText(finished('done')).title).toBe('Received photo.jpg');
    expect(compactText(finished('done', { direction: 'send' })).title).toBe('Sent photo.jpg');
    expect(compactText(finished('failed', { reason: 'Wi-Fi lost' }))).toEqual({ kind: 'failed', title: 'Failed: photo.jpg', percent: null });
    expect(compactText(finished('cancelled')).kind).toBe('cancelled');
    expect(compactText(finished('declined')).kind).toBe('declined');
  });
  it('a finished transfer is never treated as active, even with bytes missing', () => {
    const m = model([finished('failed')]);
    expect(m.open).toHaveLength(0);
    expect(m.activeCount).toBe(0);
    expect(m.settled).toHaveLength(1);
  });
  it('old history from before this session never shows', () => {
    const old = tx('d:9', { state: 'done', finishedMs: NOW - 3_600_000 });
    const m = model([old]);
    expect(m.current).toBeNull();
    expect(m.finished).toHaveLength(1);
  });
  it('a result the user has already seen does not come back', () => {
    const t = finished('done');
    expect(model([t], { dismissed: new Set(['d:1']) }).current).toBeNull();
  });
  it('a result is shown while another transfer is still moving only if nothing active is waiting to be shown', () => {
    const m = model([finished('done'), tx('d:3')]);
    expect(m.current?.key).toBe('d:3');
    expect(m.settled).toHaveLength(1);
  });
});

describe('several transfers at once', () => {
  const three = [
    tx('d:1', { startedMs: NOW - 9000, direction: 'send', state: 'waiting' }),
    tx('d:3', { startedMs: NOW - 8000, state: 'active' }),
    tx('d:5', { startedMs: NOW - 7000, state: 'active', direction: 'send' }),
  ];
  it('counts them and keeps a stable oldest-first order', () => {
    const m = model(three);
    expect(m.open.map((t) => t.key)).toEqual(['d:1', 'd:3', 'd:5']);
    expect(m.activeCount).toBe(2);
    expect(model([...three].reverse()).open.map((t) => t.key)).toEqual(['d:1', 'd:3', 'd:5']);
  });
  it('shows an offer first, then the first active one, then a waiting one', () => {
    expect(model(three).current?.key).toBe('d:3');
    expect(model([...three, tx('d:7', { state: 'offered', startedMs: NOW - 1000 })]).current?.key).toBe('d:7');
    expect(model([three[0]]).current?.key).toBe('d:1');
  });
  it('the transfer the user picked stays current, until it is gone', () => {
    expect(model(three, { sel: 'd:5' }).current?.key).toBe('d:5');
    expect(model(three.slice(0, 2), { sel: 'd:5' }).current?.key).toBe('d:3');
  });
  it('a picked result stays only while it is showing', () => {
    const done = tx('d:5', { state: 'done', finishedMs: NOW - 1000 });
    expect(model([done, tx('d:3')], { sel: 'd:5' }).current?.key).toBe('d:5');
    expect(model([done, tx('d:3')], { sel: 'd:5', now: NOW + 9000 }).current?.key).toBe('d:3');
  });
  it('the next expiry is the earliest of the showing results', () => {
    const a = tx('d:1', { state: 'done', finishedMs: NOW - 4000 });
    const b = tx('d:3', { state: 'failed', finishedMs: NOW - 1000 });
    expect(model([a, b]).expiresAtMs).toBe(NOW - 4000 + 5000);
  });
});

describe('disconnect during a transfer and reconnection', () => {
  it('both transfers with the dropped phone end as failed and nothing stays active', () => {
    const before = [tx('d:1'), tx('d:3', { direction: 'send' }), tx('other:1')];
    expect(model(before).activeCount).toBe(3);
    const after = before.map((t) => (t.deviceId === 'd' ? { ...t, state: 'failed' as const, reason: 'Connection lost', finishedMs: NOW } : t));
    const m = model(after);
    expect(m.activeCount).toBe(1);
    expect(m.open.map((t) => t.key)).toEqual(['other:1']);
    expect(m.settled.map((t) => t.key).sort()).toEqual(['d:1', 'd:3']);
    expect(m.current?.key).toBe('other:1');
  });
  it('after the phone reconnects a new transfer is a fresh active one and the failed ones stay results', () => {
    const failed = tx('d:1', { state: 'failed', reason: 'Connection lost', finishedMs: NOW - 500 });
    const fresh = tx('d:5', { startedMs: NOW - 100 });
    const m = model([failed, fresh]);
    expect(m.current?.key).toBe('d:5');
    expect(m.settled.map((t) => t.key)).toEqual(['d:1']);
  });
});

describe('words and file types', () => {
  it('describes the direction in the right tense', () => {
    expect(directionText(tx('d:1'))).toBe('Receiving from Nord');
    expect(directionText(tx('d:1', { direction: 'send' }))).toBe('Sending to Nord');
    expect(directionText(tx('d:1', { state: 'done' }))).toBe('Received from Nord');
    expect(directionText(tx('d:1', { direction: 'send', state: 'failed' }))).toBe('Sent to Nord');
  });
  it('names several files together', () => {
    const t = tx('d:1', { files: [{ name: 'a.jpg', size: 1, done: 0, state: 'active' }, { name: 'b.jpg', size: 1, done: 0, state: 'active' }] });
    expect(compactText(t).title).toBe('2 files');
  });
  it('recognises common file types', () => {
    expect(fileKind('holiday.JPG')).toEqual({ kind: 'image', label: 'JPG image' });
    expect(fileKind('clip.mp4').label).toBe('MP4 video');
    expect(fileKind('report.pdf').label).toBe('PDF document');
    expect(fileKind('backup.zip').label).toBe('ZIP archive');
    expect(fileKind('notes.xyz').label).toBe('XYZ file');
    expect(fileKind('README').label).toBe('File');
    expect(fileKind('.hidden').label).toBe('File');
    expect(fileKind('weird.').label).toBe('File');
  });
});

describe('refresh coalescing', () => {
  it('a burst of events while a refresh runs causes exactly one more refresh', async () => {
    let runs = 0;
    let release: () => void = () => {};
    const gate = () => new Promise<void>((r) => (release = r));
    const trigger = createCoalescedRunner(async () => {
      runs++;
      await gate();
    });
    trigger();
    for (let i = 0; i < 50; i++) trigger();
    expect(runs).toBe(1);
    release();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(runs).toBe(2);
    release();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(runs).toBe(2);
  });
  it('a failing refresh does not stop later ones', async () => {
    let runs = 0;
    const trigger = createCoalescedRunner(async () => {
      runs++;
      throw new Error('hub unreachable');
    });
    trigger();
    await new Promise((r) => setTimeout(r, 0));
    trigger();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);
  });
});
