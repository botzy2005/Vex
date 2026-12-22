import { useCallback, useEffect, useRef, useState } from 'react';
import { useBackend } from '../../../backend/hooks';
import type { RunningApp } from '../../../shared/types';
import type { WidgetProps } from '../../registry';
import { useWidgetData } from '../../useWidgetData';
import { formatBytes } from '../sysmon/logic';
import { cpuText, DEFAULT_DOC, normalize, sorted, type ProcsDoc, type SortBy } from './logic';
import './procs.css';

const REFRESH_MS = 3000;
/** The second reading comes sooner, because CPU numbers need two. */
const FIRST_REFRESH_MS = 1000;
const SORTS: Array<{ id: SortBy; label: string }> = [
  { id: 'memory', label: 'Memory' },
  { id: 'cpu', label: 'CPU' },
];
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export default function Procs({ size, active }: WidgetProps) {
  const backend = useBackend();
  const { value: doc, update, loaded } = useWidgetData<ProcsDoc>('procs', DEFAULT_DOC, normalize);
  const [apps, setApps] = useState<RunningApp[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  // The list must not move under the pointer while the user is deciding about a row.
  const hold = useRef(false);
  hold.current = asking !== null;

  const read = useCallback(async () => {
    try {
      const list = await backend.procsList();
      if (!hold.current) setApps(list);
      setError(null);
    } catch (e) {
      setError(message(e));
    }
  }, [backend]);

  useEffect(() => {
    if (!active || !loaded) return;
    let dead = false;
    let t: number;
    let first = true;
    const tick = async () => {
      await read();
      if (dead) return;
      t = window.setTimeout(tick, first ? FIRST_REFRESH_MS : REFRESH_MS);
      first = false;
    };
    void backend.procsReset().catch(() => undefined).then(() => (dead ? undefined : tick()));
    return () => {
      dead = true;
      window.clearTimeout(t);
    };
  }, [active, loaded, backend, read]);

  const end = async (a: RunningApp) => {
    setNote(null);
    try {
      const r = await backend.procsEnd(a.exe);
      setNote(r.failed ? { text: `${a.name}: ${r.failed} of its processes could not be ended.`, bad: true } : { text: `${a.name} ended` });
    } catch (e) {
      setNote({ text: `${a.name} was not ended. ${message(e)}`, bad: true });
    }
    hold.current = false;
    setAsking(null);
    void read();
  };

  return (
    <div className="pr" data-size={size} data-testid="widget-procs" data-view={apps ? 'ready' : error ? 'error' : 'loading'} onKeyDown={(e) => e.key === 'Escape' && asking && (e.stopPropagation(), setAsking(null))}>
      <div className="pr-head">
        <span className="pr-note" role="status" data-testid="pr-note" data-bad={note?.bad || undefined}>{note?.text ?? ''}</span>
        <span>Sort by</span>
        {SORTS.map((s) => (
          <button key={s.id} className="chip" data-testid={`pr-sort-${s.id}`} aria-pressed={doc.sort === s.id} onClick={() => update({ ...doc, sort: s.id })}>{s.label}</button>
        ))}
      </div>
      {error && <div className="pr-problem" role="alert" data-testid="pr-error">{error}</div>}
      {!apps && !error && <div className="pr-wait">Reading the running apps…</div>}
      {apps && (
        <ul className="pr-list" data-testid="pr-list" tabIndex={0} aria-label="Running apps">
          {sorted(apps, doc.sort).map((a) =>
            asking === a.exe ? (
              <li key={a.exe} className="pr-row pr-ask" data-testid="pr-ask">
                <span className="pr-name">End {a.name}? Unsaved work in it is lost.</span>
                <button className="hub-btn" autoFocus data-testid="pr-cancel" onClick={() => setAsking(null)}>Cancel</button>
                <button className="hub-btn danger" data-testid="pr-confirm" onClick={() => void end(a)}>End</button>
              </li>
            ) : (
              <li key={a.exe} className="pr-row" data-testid="pr-row" data-exe={a.exe}>
                <span className="pr-name" title={a.exe}>
                  {a.name}
                  {a.count > 1 && <small> {a.count} processes</small>}
                </span>
                {a.canEnd && <button className="pr-end" data-testid="pr-end" aria-label={`End ${a.name}`} onClick={() => { setNote(null); setAsking(a.exe); }}>End</button>}
                <span className="pr-num" data-on={doc.sort === 'cpu' || undefined}>{cpuText(a.cpuPercent)}</span>
                <span className="pr-num" data-on={doc.sort === 'memory' || undefined}>{formatBytes(a.memBytes)}</span>
              </li>
            ),
          )}
        </ul>
      )}
    </div>
  );
}
