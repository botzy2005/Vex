/**
 * TEST HARNESS — NOT PART OF THE SHIPPED APP.
 *
 * Browser stand-in for notices, backups and the introduction. What a backup may hold and how a file is checked is
 * decided and tested in Rust (`vex_core::backup`, `src-tauri/src/data.rs`).
 */
import type { BackupContents, BackupPart, Notice } from '../shared/types';
import type { Backend, Unsub } from './backend';

export interface DataHarness {
  setNotices(n: Notice[]): void;
  /** What "Open a backup" finds: a file, a reason it is refused, or null for a closed dialog. */
  setBackup(b: BackupContents | string | null): void;
  /** Where the next backup is saved; null closes the dialog, an Error text fails. */
  setSaveTo(to: string | null, error?: string): void;
  setRestoreProblems(p: string[]): void;
  readonly calls: Array<{ do: string; parts?: BackupPart[]; page?: string | null; id?: string }>;
}

type DataBackend = Pick<Backend, 'notices' | 'noticeDismiss' | 'onNotices' | 'backupSave' | 'backupOpen' | 'backupRestore' | 'backupUndoInfo' | 'backupUndo' | 'welcomeOpen' | 'welcomeDone'>;

export function createTestData(): { backend: DataBackend; harness: DataHarness } {
  let notices: Notice[] = [];
  const subs = new Set<(n: Notice[]) => void>();
  const calls: DataHarness['calls'] = [];
  let saveTo: string | null = 'C:\\Users\\Test\\Documents\\VEX backup 2026-01-02.json';
  let saveError: string | null = null;
  let problems: string[] = [];
  let undo: number | null = null;
  let file: BackupContents | string | null = {
    createdMs: 1767355200000,
    parts: [
      { part: 'settings', detail: 'Appearance, shortcuts and every other setting', notes: ['Clipboard history turns on.'] },
      { part: 'widgets', detail: '6 widgets, 3 notes', notes: [] },
      { part: 'routines', detail: '2 routines', notes: ['One starts by itself. It is restored switched off, so you can look first.'] },
      { part: 'launcher', detail: '4 pinned apps', notes: [] },
      { part: 'chats', detail: '12 conversations', notes: [] },
    ],
  };
  const tell = () => subs.forEach((cb) => cb(notices));
  const sub = (cb: (n: Notice[]) => void): Unsub => {
    subs.add(cb);
    return () => subs.delete(cb);
  };
  return {
    backend: {
      notices: async () => notices,
      onNotices: async (cb) => sub(cb),
      async noticeDismiss(id) {
        calls.push({ do: 'dismiss', id });
        notices = notices.filter((n) => n.id !== id);
        tell();
      },
      async backupSave(parts) {
        calls.push({ do: 'save', parts });
        if (saveError) throw saveError;
        return saveTo;
      },
      async backupOpen() {
        calls.push({ do: 'open' });
        if (typeof file === 'string') throw file;
        return file;
      },
      async backupRestore(parts) {
        calls.push({ do: 'restore', parts });
        undo = Date.now();
        return problems;
      },
      backupUndoInfo: async () => undo,
      async backupUndo() {
        calls.push({ do: 'undo' });
        undo = null;
        return [];
      },
      welcomeOpen: async () => void calls.push({ do: 'welcome' }),
      welcomeDone: async (page) => void calls.push({ do: 'welcomeDone', page }),
    },
    harness: {
      setNotices(n) {
        notices = n;
        tell();
      },
      setBackup: (b) => void (file = b),
      setSaveTo(to, error) {
        saveTo = to;
        saveError = error ?? null;
      },
      setRestoreProblems: (p) => void (problems = p),
      calls,
    },
  };
}
