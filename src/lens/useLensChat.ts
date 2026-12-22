import { useCallback, useEffect, useRef, useState } from 'react';
import { useBackend } from '../backend/hooks';
import type { AiEvent, LensAsked, LensTask } from '../shared/types';

export interface LensTurn {
  role: 'you' | 'vex';
  text: string;
  /** Under a question: what was sent. */
  note?: string;
}

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));
export const sentNote = (a: LensAsked) => [a.picture ? null : 'Only the text was sent', a.cut ? 'The text was long, so only the beginning was sent' : null].filter(Boolean).join('. ') || undefined;

/** The conversation about one picture. It lives here and in the native app's memory; nothing of it is saved. */
export function useLensChat() {
  const backend = useBackend();
  const [turns, setTurns] = useState<LensTurn[]>([]);
  const [streaming, setStreaming] = useState('');
  const [phase, setPhase] = useState<'idle' | 'waiting' | 'thinking' | 'streaming'>('idle');
  const [error, setError] = useState<{ message: string; task: LensTask } | null>(null);
  const request = useRef<number | null>(null);
  const text = useRef('');
  const task = useRef<LensTask | null>(null);
  // Answers can begin before the call that started them has returned its number.
  const early = useRef<AiEvent[] | null>(null);
  const run = useRef(0);

  const on = useCallback((e: AiEvent) => {
    if (early.current) return void early.current.push(e);
    if (e.requestId !== request.current) return;
    if (e.kind === 'thinking') return setPhase((p) => (p === 'streaming' ? p : 'thinking'));
    if (e.kind === 'delta') {
      text.current += e.text ?? '';
      setStreaming(text.current);
      return setPhase('streaming');
    }
    request.current = null;
    const answer = text.current;
    if (answer) setTurns((t) => [...t, { role: 'vex', text: answer }]);
    if (e.kind === 'error') setError({ message: e.message ?? 'The request failed.', task: task.current! });
    setStreaming('');
    setPhase('idle');
  }, []);

  useEffect(() => {
    let dead = false;
    let off: (() => void) | undefined;
    void backend.onLensAi(on).then((u) => (dead ? u() : (off = u)));
    return () => {
      dead = true;
      off?.();
    };
  }, [backend, on]);

  const ask = useCallback(async (t: LensTask, once: boolean): Promise<boolean> => {
    const mine = ++run.current;
    task.current = t;
    text.current = '';
    early.current = [];
    setError(null);
    setPhase('waiting');
    try {
      const a = await backend.lensAsk(t, once);
      if (mine !== run.current) return false;
      request.current = a.requestId;
      setTurns((all) => [...all, { role: 'you', text: a.message, note: sentNote(a) }]);
      const waiting: AiEvent[] = early.current ?? [];
      early.current = null;
      waiting.forEach(on);
      return true;
    } catch (e) {
      if (mine !== run.current) return false;
      early.current = null;
      setPhase('idle');
      setError({ message: errText(e), task: t });
      return false;
    }
  }, [backend, on]);

  /** A new picture: whatever was said belongs to the old one. */
  const reset = useCallback(() => {
    run.current++;
    request.current = null;
    early.current = null;
    text.current = '';
    setTurns([]);
    setStreaming('');
    setPhase('idle');
    setError(null);
  }, []);

  return { turns, streaming, phase, error, ask, reset, stop: () => void backend.lensStop(), dismiss: () => setError(null) };
}
