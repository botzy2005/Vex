/** Which timer the collapsed island shows. Pure, so the choices are unit-tested; the native side owns the clock. */
import type { HubTimer } from '../shared/types';

export type RunningTimer = Extract<HubTimer, { state: 'running' }>;
export type FinishedTimer = Extract<HubTimer, { state: 'finished' }>;

/** How long "Time's up" stays on the collapsed island when nobody opens it. */
export const DONE_MS = 60_000;

/** The running timer that ends first. */
export function soonestRunning(timers: HubTimer[]): RunningTimer | null {
  let best: RunningTimer | null = null;
  for (const t of timers) if (t.state === 'running' && (!best || t.endsAt < best.endsAt)) best = t;
  return best;
}

/** One finished run of one timer: restarting it and finishing again is a new alert. */
export const doneKey = (t: FinishedTimer): string => `${t.id}@${t.at}`;

/**
 * The most recent timer that ended within the last minute and has not been looked at. An end from long ago (VEX was
 * closed, the PC slept) is not news, so it stays in the list only.
 */
export function justFinished(timers: HubTimer[], now: number, seen: ReadonlySet<string>): FinishedTimer | null {
  let best: FinishedTimer | null = null;
  for (const t of timers) {
    if (t.state !== 'finished' || now - t.at >= DONE_MS || seen.has(doneKey(t))) continue;
    if (!best || t.at > best.at) best = t;
  }
  return best;
}

/** 0..1 of the way through. */
export function elapsedShare(t: RunningTimer, now: number): number {
  return t.durationMs > 0 ? Math.min(1, Math.max(0, 1 - (t.endsAt - now) / t.durationMs)) : 1;
}
