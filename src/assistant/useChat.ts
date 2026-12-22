import { useCallback, useEffect, useRef, useState } from 'react';
import type { Backend } from '../backend/backend';
import type { AiEvent, ChatMessage, ContextPayload, ConversationSummary } from '../shared/types';
import type { AssistantHook } from '../backend/hooks';

export interface ChatError {
  message: string;
  /** Provider error kind from the backend ('auth', 'network', 'config'…) when known. */
  kind: string | null;
}

export interface ChatHook {
  conversationId: string | null;
  title: string;
  messages: ChatMessage[];
  /** Text of the reply that is arriving right now (null when nothing is streaming). */
  streaming: string | null;
  /**
   * 'waiting' = request sent, nothing back yet (e.g. the model is loading);
   * 'thinking' = the model is reasoning (hidden), no answer text yet; 'streaming' = answer text arriving.
   */
  phase: 'idle' | 'waiting' | 'thinking' | 'streaming';
  /** When the current request was sent (ms since epoch), for an elapsed-time readout. */
  startedAt: number | null;
  error: ChatError | null;
  history: ConversationSummary[];
  send(text: string, context: ContextPayload | null): Promise<boolean>;
  /** Ask for a new answer to the last message (after an error, or because the answer was no good). */
  again(): Promise<void>;
  /** The last answer is being replaced: it is hidden while the new one arrives. */
  replacing: boolean;
  stop(): void;
  newChat(): void;
  open(id: string): Promise<void>;
  remove(id: string): Promise<void>;
  clearAll(): Promise<void>;
  dismissError(): void;
}

/**
 * Chat state for the island. Conversations live in the native app (so they survive restarts);
 * this hook mirrors the open one and applies streaming events. After every finished or stopped
 * reply it re-reads the stored conversation, so what you see is always what was saved.
 */
export function useChat(backend: Backend, assistant: AssistantHook): ChatHook {
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [title, setTitle] = useState('New chat');
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [streaming, setStreaming] = useState<string | null>(null);
  const [phase, setPhase] = useState<ChatHook['phase']>('idle');
  const [error, setError] = useState<ChatError | null>(null);
  const [history, setHistory] = useState<ConversationSummary[]>([]);
  const [replacing, setReplacing] = useState(false);
  const [startedAt, setStartedAt] = useState<number | null>(null);

  // Streamed text is collected here and shown at most once per frame: a fast model can send
  // dozens of chunks a second, and re-parsing Markdown for each one would make the UI the bottleneck.
  const pending = useRef('');
  const raf = useRef<number | null>(null);
  const flush = useCallback(() => {
    raf.current = null;
    if (!pending.current) return;
    const add = pending.current;
    pending.current = '';
    setStreaming((s) => (s ?? '') + add);
  }, []);
  const dropPending = () => {
    pending.current = '';
    if (raf.current !== null) cancelAnimationFrame(raf.current);
    raf.current = null;
  };

  const requestId = useRef<number | null>(null);
  // A request can fail (or answer) before the call that started it has returned its number. Those events wait here;
  // dropping them would leave the chat waiting for ever.
  const early = useRef<AiEvent[] | null>(null);
  const handle = useRef<(e: AiEvent) => void>(() => {});
  const begin = useCallback(async (call: () => Promise<{ conversationId: string; requestId: number }>, started: (conversationId: string) => void) => {
    early.current = [];
    try {
      const r = await call();
      requestId.current = r.requestId;
      started(r.conversationId);
      const waiting = early.current ?? [];
      early.current = null;
      return { id: r.conversationId, replay: () => waiting.forEach((e) => handle.current(e)) };
    } finally {
      early.current = null;
    }
  }, []);
  const convRef = useRef<string | null>(null);
  convRef.current = conversationId;
  const setFace = useRef(assistant.set);
  setFace.current = assistant.set;

  const refreshHistory = useCallback(async () => {
    try {
      setHistory(await backend.chatList());
    } catch {
      /* history list is a convenience */
    }
  }, [backend]);

  const load = useCallback(
    async (id: string) => {
      const c = await backend.chatGet(id);
      if (!c) return false;
      setConversationId(c.id);
      setTitle(c.title);
      setMessages(c.messages);
      return true;
    },
    [backend],
  );

  // Reopen the most recent conversation on start, so chats survive a restart.
  useEffect(() => {
    let dead = false;
    (async () => {
      try {
        const list = await backend.chatList();
        if (dead) return;
        setHistory(list);
        if (list[0]) await load(list[0].id);
      } catch {
        /* start empty */
      }
    })();
    return () => {
      dead = true;
    };
  }, [backend, load]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let dead = false;
    handle.current = (e: AiEvent) => {
      if (early.current) {
        early.current.push(e);
        return;
      }
      if (e.requestId !== requestId.current) return;
      if (e.kind === 'thinking') {
        setPhase((p) => (p === 'streaming' ? p : 'thinking'));
        return;
      }
      if (e.kind === 'delta') {
        setPhase('streaming');
        pending.current += e.text ?? '';
        if (raf.current === null) raf.current = requestAnimationFrame(flush);
        return;
      }
      // finished in some way: the stored conversation is the source of truth
      dropPending();
      requestId.current = null;
      setStreaming(null);
      setPhase('idle');
      setStartedAt(null);
      void load(e.conversationId).then(refreshHistory).finally(() => setReplacing(false));
      if (e.kind === 'error') {
        setError({ message: e.message ?? 'The request failed.', kind: e.errorKind ?? null });
        setFace.current('error', e.message ?? 'The request failed.');
      } else {
        setFace.current('idle');
      }
    };
    backend
      .onAiEvent((e) => handle.current(e))
      .then((u) => (dead ? u() : (off = u)));
    return () => {
      dead = true;
      off?.();
    };
  }, [backend, load, refreshHistory, flush]);

  const send = useCallback(
    async (text: string, context: ContextPayload | null) => {
      setError(null);
      try {
        const r = await begin(() => backend.aiSend({ conversationId: convRef.current, text, context }), (id) => {
          setConversationId(id);
          dropPending();
          setPhase('waiting');
          setStartedAt(Date.now());
          setStreaming(null);
          setFace.current('thinking');
        });
        r.replay();
        await load(r.id); // shows the stored user message immediately
        void refreshHistory();
        return true;
      } catch (e) {
        // Nothing was started and nothing was stored (not configured, still answering…).
        const message = e instanceof Error ? e.message : String(e);
        setError({ message, kind: 'config' });
        return false;
      }
    },
    [backend, load, refreshHistory, begin],
  );

  const again = useCallback(async () => {
    if (requestId.current !== null || !convRef.current) return;
    setError(null);
    try {
      const id = convRef.current;
      const r = await begin(() => backend.aiAgain(id), () => {
        dropPending();
        setReplacing(true);
        setPhase('waiting');
        setStartedAt(Date.now());
        setStreaming(null);
        setFace.current('thinking');
      });
      r.replay();
    } catch (e) {
      setError({ message: e instanceof Error ? e.message : String(e), kind: 'config' });
    }
  }, [backend, begin]);

  const stop = useCallback(() => void backend.aiCancel(), [backend]);

  const newChat = useCallback(() => {
    if (requestId.current !== null) return; // finish or stop the current answer first
    setConversationId(null);
    setTitle('New chat');
    setMessages([]);
    setError(null);
  }, []);

  const open = useCallback(
    async (id: string) => {
      if (requestId.current !== null) return;
      setError(null);
      await load(id);
    },
    [load],
  );

  const remove = useCallback(
    async (id: string) => {
      await backend.chatDelete(id);
      if (convRef.current === id) {
        setConversationId(null);
        setTitle('New chat');
        setMessages([]);
      }
      await refreshHistory();
    },
    [backend, refreshHistory],
  );

  const clearAll = useCallback(async () => {
    await backend.chatClearAll();
    setConversationId(null);
    setTitle('New chat');
    setMessages([]);
    setError(null);
    await refreshHistory();
  }, [backend, refreshHistory]);

  return { conversationId, title, messages, streaming, phase, startedAt, error, history, send, again, replacing, stop, newChat, open, remove, clearAll, dismissError: () => setError(null) };
}
