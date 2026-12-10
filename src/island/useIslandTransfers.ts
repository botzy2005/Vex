import { useCallback, useEffect, useMemo, useState } from 'react';
import type { Backend } from '../backend/backend';
import type { ConnectTransfer } from '../shared/types';
import { buildModel, createCoalescedRunner, type IslandModel } from './transfers';

export interface IslandTransfers {
  model: IslandModel;
  /** Pick which transfer the island shows (null goes back to the automatic choice). */
  select(key: string | null): void;
  selectedKey: string | null;
  /** The results showing now have been seen: they do not come back on the collapsed island. */
  markSeen(): void;
}

/**
 * Keeps the island's view of VEX Connect transfers up to date.
 *
 * Nothing runs unless `enabled`: no subscription, no timer. While enabled it listens for the hub's change event, refetches
 * the short list (at most one request in flight, one more if events arrived meanwhile) and sets a single timer for the next
 * result to expire. The state of every transfer comes only from the hub; progress is never used to guess that one finished.
 */
export function useIslandTransfers(backend: Backend, enabled: boolean, resultSecs: number): IslandTransfers {
  const [list, setList] = useState<ConnectTransfer[]>([]);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(() => new Set());
  const [tick, setTick] = useState(0);
  const resultMs = resultSecs * 1000;

  useEffect(() => {
    if (!enabled) {
      setList((l) => (l.length === 0 ? l : []));
      return;
    }
    let dead = false;
    const refresh = createCoalescedRunner(async () => {
      const next = await backend.connectIslandTransfers();
      if (!dead) setList(next);
    });
    refresh();
    let off: (() => void) | undefined;
    void backend.onConnectChanged(refresh).then((u) => (dead ? u() : (off = u)));
    return () => {
      dead = true;
      off?.();
    };
  }, [backend, enabled]);

  // eslint-disable-next-line react-hooks/exhaustive-deps
  const model = useMemo(() => buildModel({ list, nowMs: Date.now(), resultMs, selectedKey, dismissed }), [list, resultMs, selectedKey, dismissed, tick]);

  // One timer, for the next result to stop showing. Nothing runs while no result is showing.
  const expiresAt = model.expiresAtMs;
  useEffect(() => {
    if (expiresAt === null) return;
    const wait = Math.min(Math.max(expiresAt - Date.now(), 50), resultMs + 1000);
    const t = window.setTimeout(() => setTick((n) => n + 1), wait);
    return () => window.clearTimeout(t);
  }, [expiresAt, resultMs]);

  const markSeen = useCallback(() => {
    setDismissed((d) => {
      const keys = model.settled.map((t) => t.key).filter((k) => !d.has(k));
      return keys.length === 0 ? d : new Set([...d, ...keys]);
    });
  }, [model.settled]);

  return { model, select: setSelectedKey, selectedKey, markSeen };
}
