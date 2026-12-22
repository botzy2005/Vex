/** Pure rules for the Running apps card. */
import type { RunningApp } from '../../../shared/types';

export type SortBy = 'memory' | 'cpu';
export interface ProcsDoc {
  version: 1;
  sort: SortBy;
}
export const DEFAULT_DOC: ProcsDoc = { version: 1, sort: 'memory' };

export function normalize(raw: unknown): ProcsDoc {
  const sort = raw && typeof raw === 'object' ? (raw as { sort?: unknown }).sort : undefined;
  return { version: 1, sort: sort === 'cpu' ? 'cpu' : 'memory' };
}

/** Biggest first; ties keep the other measure's order, so rows do not swap places at random between readings. */
export function sorted(apps: readonly RunningApp[], by: SortBy): RunningApp[] {
  const cpu = (a: RunningApp) => a.cpuPercent ?? 0;
  return [...apps].sort((a, b) => (by === 'cpu' ? cpu(b) - cpu(a) || b.memBytes - a.memBytes : b.memBytes - a.memBytes || cpu(b) - cpu(a)) || a.exe.localeCompare(b.exe));
}

export function cpuText(percent: number | null): string {
  if (percent === null || !Number.isFinite(percent)) return '…';
  return percent > 0 && percent < 0.1 ? '<0.1%' : `${percent.toFixed(1)}%`;
}
