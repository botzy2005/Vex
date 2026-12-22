import { describe, expect, it } from 'vitest';
import type { RunningApp } from '../src/shared/types';
import { cpuText, normalize, sorted } from '../src/hub/widgets/procs/logic';

const app = (exe: string, cpuPercent: number | null, memBytes: number): RunningApp => ({ exe, name: exe, count: 1, cpuPercent, memBytes, canEnd: true });

describe('running apps logic', () => {
  it('sorts by either measure without touching the input', () => {
    const list = [app('a', 1, 10), app('b', 5, 5), app('c', null, 20)];
    expect(sorted(list, 'memory').map((a) => a.exe)).toEqual(['c', 'a', 'b']);
    expect(sorted(list, 'cpu').map((a) => a.exe)).toEqual(['b', 'a', 'c']);
    expect(list[0]!.exe).toBe('a');
  });
  it('keeps equal rows in a fixed order', () => {
    const list = [app('b', 0, 5), app('a', 0, 5)];
    expect(sorted(list, 'cpu').map((a) => a.exe)).toEqual(['a', 'b']);
  });
  it('writes CPU so that a little is not shown as nothing', () => {
    expect([null, 0, 0.04, 0.1, 41.52].map(cpuText)).toEqual(['…', '0.0%', '<0.1%', '0.1%', '41.5%']);
  });
  it('repairs saved settings', () => {
    expect(normalize({ sort: 'cpu' }).sort).toBe('cpu');
    for (const bad of [null, 5, { sort: 'x' }]) expect(normalize(bad).sort).toBe('memory');
  });
});
