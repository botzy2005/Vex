/**
 * What the Dynamic Island shows about VEX Connect transfers. Pure (the clock is passed in), so every state is unit-tested.
 *
 * The records themselves are the Stage 3 transfer history kept by the native hub: this file only decides which of them
 * to show, in what order and for how long. It never keeps a history of its own.
 */
import type { ConnectTransfer } from '../shared/types';
import { isOpen, percent, titleOf } from '../connect/transferFormat';

export type FileKind = 'image' | 'video' | 'audio' | 'pdf' | 'document' | 'archive' | 'other';

const KINDS: Record<string, FileKind> = {
  jpg: 'image', jpeg: 'image', png: 'image', gif: 'image', webp: 'image', heic: 'image', heif: 'image', bmp: 'image', svg: 'image', avif: 'image',
  mp4: 'video', mkv: 'video', mov: 'video', avi: 'video', webm: 'video', '3gp': 'video', m4v: 'video',
  mp3: 'audio', m4a: 'audio', wav: 'audio', flac: 'audio', ogg: 'audio', opus: 'audio', aac: 'audio',
  pdf: 'pdf',
  doc: 'document', docx: 'document', xls: 'document', xlsx: 'document', ppt: 'document', pptx: 'document', txt: 'document', rtf: 'document', odt: 'document', csv: 'document', md: 'document',
  zip: 'archive', rar: 'archive', '7z': 'archive', tar: 'archive', gz: 'archive',
};

const KIND_WORD: Record<FileKind, string> = { image: 'image', video: 'video', audio: 'audio', pdf: 'document', document: 'document', archive: 'archive', other: 'file' };

/** "JPG image", "MP4 video", "PDF document"; "File" when there is no extension. */
export function fileKind(name: string): { kind: FileKind; label: string } {
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 && dot < name.length - 1 ? name.slice(dot + 1).toLowerCase() : '';
  if (!ext || ext.length > 8) return { kind: 'other', label: 'File' };
  const kind = KINDS[ext] ?? 'other';
  return { kind, label: `${ext.toUpperCase()} ${KIND_WORD[kind]}` };
}

export interface ModelInput {
  /** Straight from the hub: everything unfinished plus the most recent results. */
  list: ConnectTransfer[];
  nowMs: number;
  /** How long a result stays on the collapsed island. */
  resultMs: number;
  /** The transfer the user picked, if any. */
  selectedKey: string | null;
  /** Results the user has already seen (they do not come back on the collapsed island). */
  dismissed: ReadonlySet<string>;
}

export interface IslandModel {
  /** Offered, waiting and active, oldest first so the order never shuffles while progress moves. */
  open: ConnectTransfer[];
  /** Finished less than `resultMs` ago and not dismissed, newest first. */
  settled: ConnectTransfer[];
  /** Every finished transfer in the list, newest first (the panel lists these). */
  finished: ConnectTransfer[];
  /** What the collapsed island shows: null means nothing to show. */
  current: ConnectTransfer | null;
  activeCount: number;
  /** Incoming offers waiting for the user's answer. */
  offeredCount: number;
  /** When the next result stops being shown (the hook sets one timer for it); null when no result is showing. */
  expiresAtMs: number | null;
}

const finishedAt = (t: ConnectTransfer) => t.finishedMs ?? t.startedMs;

export function buildModel(i: ModelInput): IslandModel {
  const open = i.list.filter(isOpen).sort((a, b) => a.startedMs - b.startedMs || a.key.localeCompare(b.key));
  const finished = i.list.filter((t) => !isOpen(t)).sort((a, b) => finishedAt(b) - finishedAt(a));
  const settled = finished.filter((t) => !i.dismissed.has(t.key) && i.nowMs - finishedAt(t) < i.resultMs);
  const activeCount = open.filter((t) => t.state === 'active').length;
  const offeredCount = open.filter((t) => t.state === 'offered').length;

  const picked = i.selectedKey ? [...open, ...finished].find((t) => t.key === i.selectedKey) ?? null : null;
  // A picked result only counts while it is still showing; a picked open transfer always does.
  const pickedShown = picked && (isOpen(picked) || settled.some((t) => t.key === picked.key)) ? picked : null;
  const current =
    pickedShown ??
    open.find((t) => t.state === 'offered') ?? // needs an answer
    open.find((t) => t.state === 'active') ??
    open.find((t) => t.state === 'waiting') ??
    settled[0] ??
    null;

  return {
    open,
    settled,
    finished,
    current,
    activeCount,
    offeredCount,
    expiresAtMs: settled.length > 0 ? Math.min(...settled.map((t) => finishedAt(t) + i.resultMs)) : null,
  };
}

/** A signature of what is showing that changes when a transfer appears or changes state but not on every progress update. */
export function activitySignature(m: IslandModel): string {
  return [...m.open, ...m.settled].map((t) => `${t.key}:${t.state}`).join('|');
}

export type CompactKind = 'offer' | 'waiting' | 'active' | 'done' | 'failed' | 'cancelled' | 'declined';

export interface CompactText {
  kind: CompactKind;
  title: string;
  /** Whole-number percent, only while active. */
  percent: number | null;
}

/** Short wording for the collapsed pill (the full sentence is in `headline`, used as the tooltip). */
export function compactText(t: ConnectTransfer): CompactText {
  const what = titleOf(t);
  switch (t.state) {
    case 'offered': return { kind: 'offer', title: `${t.deviceName} wants to send ${what}`, percent: null };
    case 'waiting': return { kind: 'waiting', title: `Waiting for ${t.deviceName}`, percent: null };
    case 'active': return { kind: 'active', title: what, percent: percent(t) };
    case 'done': return { kind: 'done', title: `${t.direction === 'send' ? 'Sent' : 'Received'} ${what}`, percent: null };
    case 'failed': return { kind: 'failed', title: `Failed: ${what}`, percent: null };
    case 'cancelled': return { kind: 'cancelled', title: `Cancelled: ${what}`, percent: null };
    case 'declined': return { kind: 'declined', title: `Declined: ${what}`, percent: null };
  }
}

/** "Receiving from Phone" / "Sending to Phone" (in the past tense once it is over). */
export function directionText(t: Pick<ConnectTransfer, 'direction' | 'deviceName' | 'state'>): string {
  const over = t.state === 'done' || t.state === 'failed' || t.state === 'cancelled' || t.state === 'declined';
  if (t.direction === 'send') return over ? `Sent to ${t.deviceName}` : `Sending to ${t.deviceName}`;
  return over ? `Received from ${t.deviceName}` : `Receiving from ${t.deviceName}`;
}

/**
 * Runs `run` for the first trigger and, while it is still running, remembers that another was asked for and runs exactly
 * once more afterwards. A burst of progress events therefore never queues up work: at most one request is in flight and one
 * is waiting.
 */
export function createCoalescedRunner(run: () => Promise<void>): () => void {
  let running = false;
  let again = false;
  const go = async () => {
    running = true;
    try {
      await run();
    } catch {
      /* the caller shows its own errors; a failed refresh just waits for the next event */
    } finally {
      running = false;
      if (again) {
        again = false;
        void go();
      }
    }
  };
  return () => {
    if (running) again = true;
    else void go();
  };
}
