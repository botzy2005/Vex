import type { HubStatusEntry } from '../shared/types';

/** The status line worth showing on the collapsed island: highest priority first (ambient 0 stays in the Hub). A line
 *  from a routine is shown even when widget statuses are switched off: the user asked for that one by making the routine. */
export function pickStatus(list: HubStatusEntry[], enabled: boolean): HubStatusEntry | null {
  let best: HubStatusEntry | null = null;
  for (const s of list) if ((enabled || s.kind === 'routine') && s.priority >= 1 && (!best || s.priority > best.priority)) best = s;
  return best;
}

export function statusText(s: HubStatusEntry): string {
  return s.detail ? `${s.label} · ${s.detail}` : s.label;
}
