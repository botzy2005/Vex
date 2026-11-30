/** Pure display helpers for transfers. No React, so they are unit-tested directly. */
import type { ConnectTransfer, ConnectTransferState } from '../shared/types';

/** Decimal units (kB, MB, GB), like Explorer and most network tools. */
export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return '–';
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} kB`;
  return `${Math.round(n)} B`;
}

export function formatSpeed(bps: number): string {
  return `${formatBytes(bps)}/s`;
}

/** "12 s", "4 min", "1 h 5 min". Null when there is no reliable estimate. */
export function formatEta(secs: number | null): string | null {
  if (secs === null || !Number.isFinite(secs) || secs < 0) return null;
  if (secs < 60) return `${Math.max(1, Math.round(secs))} s`;
  if (secs < 3600) return `${Math.round(secs / 60)} min`;
  const h = Math.floor(secs / 3600);
  const m = Math.round((secs % 3600) / 60);
  return m === 60 ? `${h + 1} h` : m === 0 ? `${h} h` : `${h} h ${m} min`;
}

/** 0 to 100, whole numbers. An empty transfer is 100 only once it is done. */
export function percent(t: Pick<ConnectTransfer, 'doneBytes' | 'totalBytes' | 'state'>): number {
  if (t.totalBytes <= 0) return t.state === 'done' ? 100 : 0;
  return Math.max(0, Math.min(100, Math.floor((t.doneBytes / t.totalBytes) * 100)));
}

export const OPEN_STATES: ConnectTransferState[] = ['offered', 'waiting', 'active'];
export const isOpen = (t: Pick<ConnectTransfer, 'state'>): boolean => OPEN_STATES.includes(t.state);

/** "holiday.jpg", or "3 files". */
export function titleOf(t: Pick<ConnectTransfer, 'files'>): string {
  if (t.files.length === 1) return t.files[0].name;
  return `${t.files.length} files`;
}

/** What the card says in words, from the user's point of view. */
export function headline(t: Pick<ConnectTransfer, 'direction' | 'state' | 'deviceName' | 'files'>): string {
  const who = t.deviceName;
  const what = titleOf(t);
  switch (t.state) {
    case 'offered': return `${who} wants to send you ${what}`;
    case 'waiting': return `Waiting for ${who} to accept ${what}`;
    case 'active': return t.direction === 'send' ? `Sending ${what} to ${who}` : `Receiving ${what} from ${who}`;
    case 'done': return t.direction === 'send' ? `Sent ${what} to ${who}` : `Received ${what} from ${who}`;
    case 'failed': return t.direction === 'send' ? `Could not send ${what} to ${who}` : `Could not receive ${what} from ${who}`;
    case 'cancelled': return `Cancelled ${what} ${t.direction === 'send' ? 'to' : 'from'} ${who}`;
    case 'declined': return t.direction === 'send' ? `${who} declined ${what}` : `You declined ${what} from ${who}`;
  }
}

/** Open transfers first (newest first), then history (most recently finished first). */
export function ordered(list: ConnectTransfer[]): ConnectTransfer[] {
  const open = list.filter(isOpen).sort((a, b) => b.startedMs - a.startedMs);
  const done = list.filter((t) => !isOpen(t)).sort((a, b) => (b.finishedMs ?? b.startedMs) - (a.finishedMs ?? a.startedMs));
  return [...open, ...done];
}
