import { useEffect, useRef, useState } from 'react';
import { useBackend, useSubscription } from '../backend/hooks';
import type { Routine, RoutineBook, RoutineChoices, RoutineStep } from '../shared/types';
import { fill, Row, Select, Toggle } from './controls';
import { blank, dayName, DAYS, describeStep, describeTrigger, fromClock, newStep, newTrigger, runResult, stepName, STEPS, toClock, TRIGGERS, type StepType } from './routines';

const message = (e: unknown) => String(e instanceof Error ? e.message : e);
const when = (ms: number) => new Date(ms).toLocaleString([], { weekday: 'short', hour: '2-digit', minute: '2-digit' });

export function RoutinesPage() {
  const backend = useBackend();
  const [book, setBook] = useState<RoutineBook | null>(null);
  const [editing, setEditing] = useState<Routine | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [said, setSaid] = useState<{ id: string; text: string; bad: boolean } | null>(null);

  useEffect(() => {
    backend.routinesGet().then(setBook).catch((e) => setError(message(e)));
  }, [backend]);
  useSubscription<RoutineBook>((cb) => backend.onRoutines(cb), setBook);

  const run = async (r: Routine) => {
    setBusy(r.id);
    setSaid(null);
    try {
      const out = await backend.routineRun(r.id);
      setSaid({ id: r.id, text: runResult(out), bad: out.problems.length > 0 });
    } catch (e) {
      setSaid({ id: r.id, text: message(e), bad: true });
    }
    setBusy(null);
  };
  const toggle = async (r: Routine, enabled: boolean) => {
    setError(null);
    await backend.routineSave({ ...r, enabled }).catch((e) => setError(message(e)));
  };

  if (editing) return <Editor start={editing} onClose={() => setEditing(null)} />;
  if (!book) return error ? <div className="status-line bad" role="alert">{error}</div> : null;

  return (
    <section>
      <div className="rt-top">
        <p>Start one from here, or type its name in the launcher. With a trigger it also starts by itself.</p>
        <button className="btn" data-testid="rt-new" onClick={() => setEditing(blank())}>New routine</button>
      </div>
      {error && <div className="status-line bad" role="alert" data-testid="rt-error">{error}</div>}
      {book.routines.length === 0 ? (
        <div className="rt-empty" data-testid="rt-empty">
          <strong>No routines yet</strong>
          <p>For example: “Study” opens your notes, a web page and a 25 minute timer. Or: pause the music when you unplug the PC.</p>
        </div>
      ) : (
        <ul className="rt-list" data-testid="rt-list">
          {book.routines.map((r) => (
            <li key={r.id} className="rt-item" data-testid="rt-item" data-off={!r.enabled || undefined}>
              <div className="rt-text">
                <div className="row-label">{r.name}</div>
                <div className="row-hint" data-testid="rt-when">{describeTrigger(r)}</div>
                <div className="row-hint rt-steps" title={r.steps.map(describeStep).join(', ')}>{r.steps.map(describeStep).join(', ')}</div>
                {said?.id === r.id && <div className="row-hint" role="status" data-testid="rt-said" data-bad={said.bad || undefined}>{said.text}</div>}
              </div>
              {r.trigger && <Toggle label={`${r.name} starts by itself`} testId="rt-enabled" checked={r.enabled} onChange={(v) => void toggle(r, v)} />}
              <button className="btn" data-testid="rt-edit" aria-label={`Edit ${r.name}`} onClick={() => setEditing(r)}>Edit</button>
              <button className="btn" data-testid="rt-run" aria-label={`Run ${r.name}`} disabled={busy !== null} onClick={() => void run(r)}>{busy === r.id ? 'Running…' : 'Run'}</button>
            </li>
          ))}
        </ul>
      )}
      {book.log.length > 0 && (
        <>
          <h3 className="sub">Recent runs</h3>
          <ul className="rt-log" data-testid="rt-log">
            {book.log.slice(0, 8).map((l, i) => (
              <li key={`${l.atMs}-${i}`} data-bad={l.problems.length > 0 || undefined}>
                <span>{when(l.atMs)}</span>
                <span>{l.name}</span>
                <span>{l.automatic ? 'By itself' : 'Started by you'}</span>
                <span>{runResult(l)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

function Editor({ start, onClose }: { start: Routine; onClose(): void }) {
  const backend = useBackend();
  const [r, setR] = useState(start);
  const [choices, setChoices] = useState<RoutineChoices>({ apps: [], running: [], loading: true });
  const [error, setError] = useState<string | null>(null);
  const [sure, setSure] = useState(false);
  const name = useRef<HTMLInputElement>(null);
  // Steps have no id of their own; these keep each row's fields with it while rows move.
  const nextKey = useRef(start.steps.length);
  const [keys, setKeys] = useState(() => start.steps.map((_, i) => i));

  useEffect(() => name.current?.focus(), []);
  useEffect(() => {
    let dead = false;
    let t: number;
    const read = () =>
      backend.routineChoices().then((c) => {
        if (dead) return;
        setChoices(c);
        // The first list of installed apps can take a few seconds to make.
        if (c.loading && c.apps.length === 0) t = window.setTimeout(read, 1000);
      }).catch((e) => !dead && setError(message(e)));
    void read();
    return () => {
      dead = true;
      window.clearTimeout(t);
    };
  }, [backend]);

  const put = (p: Partial<Routine>) => setR((o) => ({ ...o, ...p }));
  const setStep = (i: number, s: RoutineStep) => put({ steps: r.steps.map((o, j) => (j === i ? s : o)) });
  const add = (type: StepType) => {
    put({ steps: [...r.steps, newStep(type)] });
    setKeys((k) => [...k, nextKey.current++]);
  };
  const remove = (i: number) => {
    put({ steps: r.steps.filter((_, j) => j !== i) });
    setKeys((k) => k.filter((_, j) => j !== i));
  };
  const move = (i: number, by: -1 | 1) => {
    const swap = <T,>(l: T[]) => { const o = [...l]; [o[i], o[i + by]] = [o[i + by]!, o[i]!]; return o; };
    put({ steps: swap(r.steps) });
    setKeys(swap);
  };
  const save = async () => {
    setError(null);
    try {
      await backend.routineSave(r);
      onClose();
    } catch (e) {
      setError(message(e));
    }
  };
  const del = async () => {
    try {
      await backend.routineDelete(r.id);
      onClose();
    } catch (e) {
      setError(message(e));
    }
  };

  const t = r.trigger;
  return (
    <section data-testid="rt-editor">
      <Row label="Name" hint="What you type in the launcher to start it.">
        <input ref={name} type="text" aria-label="Name" data-testid="rt-name" maxLength={40} placeholder="Study" value={r.name} onChange={(e) => put({ name: e.target.value })} />
      </Row>
      <Row label="Starts">
        <Select label="Starts" testId="rt-trigger" value={t?.type ?? 'none'} options={TRIGGERS} onChange={(v) => put({ trigger: newTrigger(v) })} />
        {t?.type === 'time' && <input type="time" aria-label="Time" data-testid="rt-time" value={toClock(t.minute)} onChange={(e) => { const m = fromClock(e.target.value); if (m !== null) put({ trigger: { ...t, minute: m } }); }} />}
        {(t?.type === 'appOpened' || t?.type === 'appClosed') && (
          <>
            <input type="text" list="rt-running" aria-label="App file name" data-testid="rt-exe" placeholder="spotify.exe" value={t.exe} onChange={(e) => put({ trigger: { ...t, exe: e.target.value } })} />
            <datalist id="rt-running">{choices.running.map((x) => <option key={x} value={x} />)}</datalist>
          </>
        )}
        {t?.type === 'batteryBelow' && (
          <Select label="Battery level" testId="rt-battery" value={t.percent} options={[...new Set([10, 15, 20, 30, 40, 50, t.percent])].sort((a, b) => a - b).map((p) => ({ value: p, label: `Below ${p}%` }))} onChange={(p) => put({ trigger: { ...t, percent: p } })} />
        )}
      </Row>
      {t && (
        <Row label="Days">
          <div className="rt-days" role="group" aria-label="Days">
            {DAYS.map((d, i) => (
              <button key={d} className="rt-day" aria-pressed={r.days[i]} aria-label={dayName(i)} data-testid={`rt-day-${i}`} onClick={() => put({ days: r.days.map((on, j) => (j === i ? !on : on)) })}>{d}</button>
            ))}
          </div>
        </Row>
      )}
      {t && t.type !== 'time' && (
        <Row label="Only between certain hours">
          {r.hours && (
            <>
              <input type="time" aria-label="From" data-testid="rt-from" value={toClock(r.hours.from)} onChange={(e) => { const m = fromClock(e.target.value); if (m !== null) put({ hours: { ...r.hours!, from: m } }); }} />
              <input type="time" aria-label="To" data-testid="rt-to" value={toClock(r.hours.to)} onChange={(e) => { const m = fromClock(e.target.value); if (m !== null) put({ hours: { ...r.hours!, to: m } }); }} />
            </>
          )}
          <Toggle label="Only between certain hours" testId="rt-hours" checked={r.hours !== null} onChange={(v) => put({ hours: v ? { from: 9 * 60, to: 17 * 60 } : null })} />
        </Row>
      )}

      <h3 className="sub">Steps</h3>
      {r.steps.length > 0 && (
        <ol className="rt-edit" data-testid="rt-steps">
          {r.steps.map((s, i) => (
            <li key={keys[i]} className="rt-step" data-testid="rt-step" data-type={s.type}>
              <span className="rt-step-name">{stepName(s.type)}</span>
              <span className="rt-step-fields"><Fields step={s} choices={choices} onChange={(n) => setStep(i, n)} onError={setError} /></span>
              <button className="rt-mini" aria-label={`Move step ${i + 1} up`} disabled={i === 0} data-testid="rt-up" onClick={() => move(i, -1)}>↑</button>
              <button className="rt-mini" aria-label={`Move step ${i + 1} down`} disabled={i === r.steps.length - 1} data-testid="rt-down" onClick={() => move(i, 1)}>↓</button>
              <button className="rt-mini" aria-label={`Remove step ${i + 1}`} data-testid="rt-remove" onClick={() => remove(i)}>×</button>
            </li>
          ))}
        </ol>
      )}
      <select className="rt-add" aria-label="Add a step" data-testid="rt-add" value="" onChange={(e) => e.target.value && add(e.target.value as StepType)}>
        <option value="">Add a step…</option>
        {STEPS.map((s) => <option key={s.value} value={s.value}>{s.label}</option>)}
      </select>

      {error && <div className="status-line bad" role="alert" data-testid="rt-problem">{error}</div>}
      <div className="rt-actions">
        <button className="btn primary" data-testid="rt-save" onClick={() => void save()}>Save</button>
        <button className="btn" data-testid="rt-cancel" onClick={onClose}>Cancel</button>
        <span className="grow" />
        {r.id && (sure ? (
          <button className="btn danger" autoFocus data-testid="rt-delete-sure" onClick={() => void del()} onBlur={() => setSure(false)}>Delete “{start.name}”</button>
        ) : (
          <button className="btn" data-testid="rt-delete" onClick={() => setSure(true)}>Delete</button>
        ))}
      </div>
    </section>
  );
}

function Fields({ step: s, choices, onChange, onError }: { step: RoutineStep; choices: RoutineChoices; onChange(s: RoutineStep): void; onError(m: string): void }) {
  const backend = useBackend();
  const pick = (folder: boolean) => void backend.routinePickPath(folder).then((p) => p && onChange({ type: 'openPath', path: p })).catch((e) => onError(message(e)));
  switch (s.type) {
    case 'openApp':
      return (
        <select aria-label="App" data-testid="rt-app" value={s.id} onChange={(e) => { const a = choices.apps.find((x) => x.id === e.target.value); if (a) onChange({ type: 'openApp', id: a.id, name: a.name }); }}>
          {!s.id && <option value="">{choices.loading && choices.apps.length === 0 ? 'Looking for your apps…' : 'Choose an app'}</option>}
          {s.id && !choices.apps.some((a) => a.id === s.id) && <option value={s.id}>{s.name}</option>}
          {choices.apps.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
        </select>
      );
    case 'openPath':
      return (
        <>
          {s.path && <span className="rt-path" title={s.path} data-testid="rt-path">{s.path}</span>}
          <button className="btn" data-testid="rt-pick-file" onClick={() => pick(false)}>File…</button>
          <button className="btn" data-testid="rt-pick-folder" onClick={() => pick(true)}>Folder…</button>
        </>
      );
    case 'openLink':
      return <input type="text" className="wide" aria-label="Web address" data-testid="rt-url" value={s.url} onChange={(e) => onChange({ ...s, url: e.target.value })} />;
    case 'timer':
      return (
        <>
          <input type="number" min={1} max={1440} aria-label="Minutes" data-testid="rt-minutes" value={s.minutes || ''} onChange={(e) => onChange({ ...s, minutes: Math.max(0, Math.floor(Number(e.target.value) || 0)) })} />
          <span>minutes</span>
          <input type="text" aria-label="Timer name" placeholder="Name (optional)" maxLength={40} value={s.label} onChange={(e) => onChange({ ...s, label: e.target.value })} />
        </>
      );
    case 'volume':
      return (
        <>
          <input type="range" min={0} max={100} step={5} aria-label="Volume" data-testid="rt-volume" style={fill(s.percent, 0, 100)} value={s.percent} onChange={(e) => onChange({ ...s, percent: Number(e.target.value) })} />
          <span className="slider-val">{s.percent}%</span>
        </>
      );
    case 'message':
      return <input type="text" className="wide" aria-label="Message" data-testid="rt-message" maxLength={80} placeholder="Time for a break" value={s.text} onChange={(e) => onChange({ ...s, text: e.target.value })} />;
    default:
      return null;
  }
}
