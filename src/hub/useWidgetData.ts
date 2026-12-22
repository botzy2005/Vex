import { useCallback, useEffect, useRef, useState } from 'react';
import { useBackend, useSubscription } from '../backend/hooks';

const SAVE_DELAY_MS = 400;

/**
 * A widget's persisted document. Loads once, saves a moment after the last change, and saves any
 * unsaved change when the widget unmounts or the window closes. Shape checking is the widget's job:
 * pass `normalize` to repair or reject whatever was stored (older versions, hand edits). When something else changes the
 * document (a note added from the launcher), unsaved edits are saved first and the merged result is read back.
 */
export function useWidgetData<T>(kind: string, initial: T, normalize?: (raw: unknown) => T) {
  const backend = useBackend();
  const [value, setValue] = useState<T>(initial);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(value);
  const dirty = useRef(false);
  const timer = useRef<number | undefined>(undefined);

  const flush = useCallback((): Promise<void> => {
    window.clearTimeout(timer.current);
    if (!dirty.current) return Promise.resolve();
    dirty.current = false;
    return backend.hubDataSet(kind, latest.current).then(
      () => setError(null),
      (e) => setError(String(e)),
    );
  }, [backend, kind]);

  useEffect(() => {
    let live = true;
    backend.hubDataGet(kind).then(
      (raw) => {
        if (!live) return;
        const next = raw == null ? initial : normalize ? normalize(raw) : (raw as T);
        latest.current = next;
        setValue(next);
        setLoaded(true);
      },
      (e) => {
        if (!live) return;
        setError(String(e));
        setLoaded(true);
      },
    );
    return () => {
      live = false;
    };
    // `initial` and `normalize` are read once on purpose.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [backend, kind]);

  useEffect(() => {
    const save = () => void flush();
    window.addEventListener('pagehide', save);
    return () => {
      window.removeEventListener('pagehide', save);
      save();
    };
  }, [flush]);

  useSubscription<string>(
    (cb) => backend.onHubDataChanged(cb),
    (changed) => {
      if (changed !== kind) return;
      void (async () => {
        // Typing may continue while the save is on its way; read back only once nothing is unsaved.
        for (let i = 0; i < 5; i++) {
          await flush();
          const raw = await backend.hubDataGet(kind);
          if (dirty.current) continue;
          if (raw != null) {
            const next = normalize ? normalize(raw) : (raw as T);
            latest.current = next;
            setValue(next);
          }
          return;
        }
      })().catch((e) => setError(String(e)));
    },
  );

  const update = useCallback(
    (next: T | ((prev: T) => T)) => {
      const v = typeof next === 'function' ? (next as (p: T) => T)(latest.current) : next;
      latest.current = v;
      dirty.current = true;
      setValue(v);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(flush, SAVE_DELAY_MS);
    },
    [flush],
  );

  return { value, update, loaded, error, flush };
}
