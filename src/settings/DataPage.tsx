import { useCallback, useEffect, useState } from 'react';
import { useBackend } from '../backend/hooks';
import type { BackupContents, BackupPart } from '../shared/types';
import { Row } from './controls';

const PARTS: Array<{ part: BackupPart; label: string; hint: string }> = [
  { part: 'settings', label: 'Settings', hint: 'Appearance, shortcuts and every other setting' },
  { part: 'widgets', label: 'Widgets', hint: 'The Hub’s layout, notes, tasks, cities and links' },
  { part: 'routines', label: 'Routines', hint: 'Everything on the Routines page' },
  { part: 'launcher', label: 'Pinned apps', hint: 'The apps pinned in the launcher' },
  { part: 'chats', label: 'Assistant chats', hint: 'Your saved conversations, readable by anyone who has the file' },
];
const NAME = Object.fromEntries(PARTS.map((p) => [p.part, p.label])) as Record<BackupPart, string>;

function Choose({ items, chosen, onChange, testId }: { items: Array<{ part: BackupPart; hint: string; notes?: string[] }>; chosen: BackupPart[]; onChange(p: BackupPart[]): void; testId: string }) {
  return (
    <div className="checks" data-testid={testId}>
      {items.map(({ part, hint, notes }) => (
        <label key={part} className="check">
          <input type="checkbox" checked={chosen.includes(part)} data-testid={`${testId}-${part}`} onChange={(e) => onChange(e.target.checked ? [...chosen, part] : chosen.filter((p) => p !== part))} />
          <span>
            <b>{NAME[part]}</b>
            <em>{hint}</em>
            {notes?.map((n) => <strong key={n}>{n}</strong>)}
          </span>
        </label>
      ))}
    </div>
  );
}

const when = (ms: number) => new Date(ms).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });

export function DataPage() {
  const backend = useBackend();
  const [parts, setParts] = useState<BackupPart[]>(['settings', 'widgets', 'routines', 'launcher']);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<{ ok: boolean; text: string } | null>(null);
  const [found, setFound] = useState<BackupContents | null>(null);
  const [wanted, setWanted] = useState<BackupPart[]>([]);
  const [restored, setRestored] = useState<{ ok: boolean; text: string } | null>(null);
  const [undo, setUndo] = useState<number | null>(null);
  const [dir, setDir] = useState('');
  const text = (e: unknown) => String(e instanceof Error ? e.message : e);

  const readUndo = useCallback(() => void backend.backupUndoInfo().then(setUndo).catch(() => setUndo(null)), [backend]);
  useEffect(() => {
    readUndo();
    backend.appInfo().then((i) => setDir(i.dataDir)).catch(() => {});
  }, [backend, readUndo]);

  const run = async (f: () => Promise<void>, fail: (t: string) => void) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      fail(text(e));
    }
    setBusy(false);
  };
  const save = () =>
    run(async () => {
      setSaved(null);
      const to = await backend.backupSave(parts);
      if (to) setSaved({ ok: true, text: `Saved to ${to}` });
    }, (t) => setSaved({ ok: false, text: t }));
  const open = () =>
    run(async () => {
      setRestored(null);
      const c = await backend.backupOpen();
      if (!c) return;
      setFound(c);
      setWanted(c.parts.map((p) => p.part));
    }, (t) => setRestored({ ok: false, text: t }));
  const say = (done: string, problems: string[]) => setRestored(problems.length ? { ok: false, text: problems.join(' ') } : { ok: true, text: done });
  const restore = () =>
    run(async () => {
      say('Restored.', await backend.backupRestore(wanted));
      setFound(null);
      readUndo();
    }, (t) => setRestored({ ok: false, text: t }));
  const goBack = () =>
    run(async () => {
      say('Everything is as it was before you restored.', await backend.backupUndo());
      readUndo();
    }, (t) => setRestored({ ok: false, text: t }));

  return (
    <section data-testid="data">
      <Row label="Back up" hint="One file with what you choose here. API keys and phone pairings are never in it; they stay in Windows Credential Manager on this PC.">
        <button type="button" className="btn" data-testid="backup-save" disabled={busy || !parts.length} onClick={() => void save()}>Save a backup…</button>
      </Row>
      <Choose items={PARTS} chosen={parts} onChange={setParts} testId="backup-part" />
      {saved && <div className="status-line" role="status" data-ok={saved.ok} data-testid="backup-saved">{saved.text}</div>}

      <Row label="Restore" hint="Open a backup from this or another PC. You see what is in it before anything changes.">
        <button type="button" className="btn" data-testid="backup-open" disabled={busy} onClick={() => void open()}>Open a backup…</button>
      </Row>
      {found && (
        <div className="restore" data-testid="restore">
          <p>Made {when(found.createdMs)}. What you choose replaces what is here now.</p>
          <Choose items={found.parts.map((p) => ({ part: p.part, hint: p.detail, notes: p.notes }))} chosen={wanted} onChange={setWanted} testId="restore-part" />
          <div className="confirm">
            <button type="button" className="btn primary" data-testid="restore-go" disabled={busy || !wanted.length} onClick={() => void restore()}>Restore</button>
            <button type="button" className="btn" data-testid="restore-cancel" onClick={() => setFound(null)}>Cancel</button>
          </div>
        </div>
      )}
      {restored && <div className="status-line" role="status" data-ok={restored.ok} data-testid="backup-restored">{restored.text}</div>}
      {undo !== null && !found && (
        <Row label="Undo the last restore" hint={`Goes back to what was here on ${when(undo)}.`}>
          <button type="button" className="btn" data-testid="backup-undo" disabled={busy} onClick={() => void goBack()}>Undo</button>
        </Row>
      )}

      <Row label="Data folder" hint="Settings, notes, timers, chats and saved history are here, on this PC only. VEX keeps the version before the last change and goes back to it if a file is ever damaged. If something goes wrong, vex.log in it says what.">
        <button type="button" className="btn" data-testid="open-data" onClick={() => void backend.appOpenDataDir().catch((e) => setSaved({ ok: false, text: text(e) }))}>Open folder</button>
      </Row>
      {dir && <div className="status-line" data-testid="data-dir">{dir}</div>}
    </section>
  );
}
