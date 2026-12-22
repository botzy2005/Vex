import { useEffect, useLayoutEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import type { AssistantHook } from '../backend/hooks';
import type { AiProvider, ChatMessage, ContextPayload, Settings } from '../shared/types';
import { CheckIcon, ClipboardIcon, ClockIcon, LensIcon, PlusIcon, RepeatIcon, SendIcon, StopIcon, TrashIcon } from '../island/icons';
import { PanelHeader } from '../island/PanelHeader';
import { AssistantFace } from './AssistantFace';
import { detectContextRequest, type ContextWants } from './context';
import { Markdown } from './Markdown';
import { PROVIDER_NAMES, ProviderMenu } from './ProviderMenu';
import type { ChatHook } from './useChat';

export { PROVIDER_NAMES };

/** The composer grows with its text up to this many lines, then scrolls. */
const COMPOSER_MAX_LINES = 4;

const timeLabel = (ms: number) => {
  const d = new Date(ms);
  const today = new Date();
  const hm = d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  return d.toDateString() === today.toDateString() ? hm : `${d.toLocaleDateString([], { month: 'short', day: 'numeric' })}, ${hm}`;
};

function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      /* clipboard may be unavailable; the text can still be selected */
    }
  };
  return (
    <button type="button" className="msg-copy" aria-label={copied ? 'Copied' : 'Copy answer'} title={copied ? 'Copied' : 'Copy answer'} data-testid="copy-msg" data-copied={copied || undefined} onClick={copy}>
      {copied ? <CheckIcon width={12} height={12} /> : <ClipboardIcon width={12} height={12} />}
    </button>
  );
}

function Bubble({ m, onAgain }: { m: ChatMessage; onAgain?: (() => void) | undefined }) {
  return (
    <div className="msg" data-role={m.role} data-testid={`msg-${m.role}`}>
      {m.role === 'user' ? <div className="bubble">{m.content}</div> : <Markdown text={m.content} />}
      <div className="msg-meta">
        {m.contextLabel && <span className="ctx-chip" title="This was sent to the model along with your message" data-testid="ctx-chip">Shared: {m.contextLabel}</span>}
        {m.partial && m.role === 'assistant' && <span data-testid="partial-note">stopped early</span>}
        <time title={new Date(m.tsMs).toLocaleString()}>{timeLabel(m.tsMs)}</time>
        {m.role === 'assistant' && m.content && <CopyButton text={m.content} />}
        {onAgain && (
          <button type="button" className="msg-copy" aria-label="Answer again" title="Answer again" data-testid="again" onClick={onAgain}>
            <RepeatIcon width={12} height={12} />
          </button>
        )}
      </div>
    </div>
  );
}

/** What the reader sees while no answer text exists yet: dots plus honest elapsed time. */
function WaitNote({ phase, startedAt }: { phase: 'waiting' | 'thinking'; startedAt: number | null }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 500);
    return () => window.clearInterval(id);
  }, []);
  const secs = startedAt ? Math.max(0, Math.floor((now - startedAt) / 1000)) : 0;
  const label = phase === 'thinking' ? 'Thinking' : secs >= 4 ? 'Waiting for the model (it may be loading)' : 'Starting';
  return (
    <div className="msg" data-role="assistant" data-testid="typing" data-phase={phase}>
      <div className="typing" aria-label="VEX is thinking"><i /><i /><i /></div>
      <div className="wait-note" data-testid="wait-note">{label}{secs >= 2 ? ` · ${secs}s` : ''}</div>
    </div>
  );
}

export function AssistantPanel({
  assistant,
  chat,
  ai,
  hasSession,
  buildContext,
  onOpenSettings,
  onLens,
  onProviderChange,
  onFocusChange,
}: {
  assistant: AssistantHook;
  chat: ChatHook;
  ai: Settings['ai'];
  hasSession: boolean;
  /** Builds the context for ONE message from what it asks for. Called only at send time. */
  buildContext(wants: ContextWants): ContextPayload | null;
  onOpenSettings(): void;
  /** Look at a part of the screen. Absent while Lens is switched off. */
  onLens?: (() => void) | undefined;
  /** Switches the active provider (each keeps its own model). */
  onProviderChange(p: AiProvider): void;
  onFocusChange(focused: boolean): void;
}) {
  const [text, setText] = useState('');
  const [showHistory, setShowHistory] = useState(false);
  const [find, setFind] = useState('');
  const [confirmClear, setConfirmClear] = useState(false);
  const [attach, setAttach] = useState<ContextWants>({ song: false, lyrics: false });
  const scroller = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const stick = useRef(true);

  const busy = chat.phase !== 'idle';
  const model = ai.models[ai.provider] ?? '';
  const shown = chat.replacing && chat.messages.at(-1)?.role === 'assistant' ? chat.messages.slice(0, -1) : chat.messages;
  const again = () => {
    stick.current = true;
    void chat.again();
  };
  const found = find.trim() ? chat.history.filter((h) => h.title.toLowerCase().includes(find.trim().toLowerCase())) : chat.history;
  const empty = chat.messages.length === 0 && chat.streaming === null && chat.phase === 'idle';

  // keep the newest text in view unless the reader scrolled up
  useEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [chat.messages, chat.streaming, chat.phase, chat.error]);

  // grow the composer with its text, up to COMPOSER_MAX_LINES
  useLayoutEffect(() => {
    const el = composer.current;
    if (!el) return;
    el.style.height = 'auto';
    const cs = getComputedStyle(el);
    const line = parseFloat(cs.lineHeight) || 18;
    const pad = parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom) + parseFloat(cs.borderTopWidth) + parseFloat(cs.borderBottomWidth);
    const max = line * COMPOSER_MAX_LINES + pad;
    const want = el.scrollHeight + parseFloat(cs.borderTopWidth) + parseFloat(cs.borderBottomWidth);
    el.style.height = `${Math.min(want, max)}px`;
    el.dataset.scrolls = String(want > max + 1);
  }, [text]);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    const t = text.trim();
    if (!t || busy) return;
    // Context goes out only when the person asked about the music (their words, or a chip they pressed).
    const auto = ai.contextOnRequest ? detectContextRequest(t) : { song: false, lyrics: false };
    const wants = { song: attach.song || auto.song, lyrics: attach.lyrics || auto.lyrics };
    const ok = await chat.send(t, buildContext(wants));
    if (ok) {
      setText('');
      setAttach({ song: false, lyrics: false });
      stick.current = true;
    }
  };

  // Enter sends, Shift+Enter starts a new line; never while an IME is composing
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      void submit();
    }
  };

  // One error at a time: a chat error (with its own actions) replaces the face's error line and the setup hint.
  const status = assistant.state === 'error' && assistant.message && !chat.error ? assistant.message : { idle: 'Ask me anything', listening: 'Listening…', thinking: 'Thinking…', speaking: 'Speaking…', error: chat.error ? 'Ask me anything' : 'Something went wrong' }[assistant.state];
  const needsSetup = chat.error?.kind === 'config' || chat.error?.kind === 'auth';

  return (
    <div className="assistant-panel chat" data-testid="assistant-panel">
      <PanelHeader
        title={chat.messages.length ? chat.title : 'Assistant'}
        titleTestId="chat-title"
        meta={<ProviderMenu ai={ai} busy={busy} onPick={onProviderChange} onOpenSettings={onOpenSettings} />}
        actions={
          <>
            {onLens && (
              <button type="button" className="vx-icon-btn" data-size="sm" aria-label="Look at the screen with Lens" data-tip="Look at the screen" data-tip-align="end" data-testid="btn-lens" onClick={onLens}>
                <LensIcon width={15} height={15} />
              </button>
            )}
            <button type="button" className="vx-icon-btn" data-size="sm" aria-label="Chat history" data-tip="Chat history" data-tip-align="end" aria-pressed={showHistory} data-active={showHistory || undefined} data-testid="btn-history" onClick={() => { setShowHistory((v) => !v); setConfirmClear(false); setFind(''); }}>
              <ClockIcon width={15} height={15} />
            </button>
            <button type="button" className="vx-icon-btn" data-size="sm" aria-label="New chat" data-tip="New chat" data-tip-align="end" disabled={busy} data-testid="btn-new-chat" onClick={() => { chat.newChat(); setShowHistory(false); }}>
              <PlusIcon width={15} height={15} />
            </button>
          </>
        }
      />

      {showHistory ? (
        <div className="history" data-testid="history-panel">
          {chat.history.length === 0 && <div className="empty-note">No saved chats yet.</div>}
          {chat.history.length > 5 && (
            <input type="text" className="history-find" aria-label="Search chats" placeholder="Search chats" data-testid="history-find" value={find} onChange={(e) => setFind(e.target.value)} onFocus={() => onFocusChange(true)} onBlur={() => onFocusChange(false)} />
          )}
          {find.trim() && found.length === 0 && <div className="empty-note" data-testid="history-none">No chat with that name.</div>}
          <ul>
            {found.map((h) => (
              <li key={h.id} data-active={h.id === chat.conversationId}>
                <button type="button" className="h-open" disabled={busy} onClick={() => { void chat.open(h.id); setShowHistory(false); }} data-testid="history-item">
                  <span className="h-title">{h.title}</span>
                  <span className="h-meta">{timeLabel(h.updatedMs)} · {h.messageCount} messages</span>
                </button>
                <button type="button" className="icon-btn small" aria-label={`Delete chat ${h.title}`} title="Delete" data-testid="history-delete" onClick={() => void chat.remove(h.id)}>
                  <TrashIcon width={14} height={14} />
                </button>
              </li>
            ))}
          </ul>
          {chat.history.length > 0 && (
            <div className="history-foot">
              {confirmClear ? (
                <>
                  <span>Delete all saved chats?</span>
                  <button type="button" className="pill-btn danger" data-testid="confirm-clear-history" onClick={() => { void chat.clearAll(); setConfirmClear(false); setShowHistory(false); }}>Delete all</button>
                  <button type="button" className="link-btn" onClick={() => setConfirmClear(false)}>Cancel</button>
                </>
              ) : (
                <button type="button" className="link-btn" data-testid="clear-history" onClick={() => setConfirmClear(true)}>Clear all history…</button>
              )}
            </div>
          )}
        </div>
      ) : (
        <div
          className="chat-scroll"
          ref={scroller}
          data-testid="chat-scroll"
          onScroll={(e) => {
            const el = e.currentTarget;
            stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
          }}
        >
          {empty && (
            <div className="chat-empty">
              <AssistantFace state={assistant.state} size={72} />
              <div className="assistant-status" data-testid="assistant-status" data-state={chat.error ? 'idle' : assistant.state}>{status}</div>
              {!model && !needsSetup && <div className="setup-hint" data-testid="setup-hint">Pick a provider and model in <button type="button" className="link-btn" onClick={onOpenSettings}>Settings</button> to start chatting.</div>}
            </div>
          )}
          {shown.map((m, i) => <Bubble key={`${m.tsMs}-${i}`} m={m} onAgain={!busy && m.role === 'assistant' && i === shown.length - 1 ? again : undefined} />)}
          {(chat.phase === 'waiting' || chat.phase === 'thinking') && <WaitNote phase={chat.phase} startedAt={chat.startedAt} />}
          {chat.streaming !== null && (
            <div className="msg streaming" data-role="assistant" data-testid="msg-streaming">
              <Markdown text={chat.streaming} />
            </div>
          )}
          {chat.error && (
            <div className="chat-error" role="alert" data-testid="chat-error">
              <span>{chat.error.message}</span>
              <span className="chat-error-actions">
                {chat.error.kind !== 'config' && chat.messages.length > 0 && <button type="button" className="link-btn" data-testid="try-again" onClick={again}>Try again</button>}
                {needsSetup && <button type="button" className="link-btn" onClick={onOpenSettings}>Open Settings</button>}
                <button type="button" className="link-btn" onClick={chat.dismissError}>Dismiss</button>
              </span>
            </div>
          )}
        </div>
      )}

      {hasSession && (
        <div className="attach-row">
          <button type="button" className="chip-toggle" aria-pressed={attach.song} data-on={attach.song} data-testid="attach-song" onClick={() => setAttach((a) => ({ ...a, song: !a.song }))} title="Share the song that's playing with your next message">♪ Share song</button>
          <button type="button" className="chip-toggle" aria-pressed={attach.lyrics} data-on={attach.lyrics} data-testid="attach-lyrics" onClick={() => setAttach((a) => ({ ...a, lyrics: !a.lyrics }))} title="Share the current lyrics with your next message">Share lyrics</button>
          <span className="attach-note">{ai.contextOnRequest ? 'Music is shared only when you ask about it.' : 'Music is never shared unless you press a button.'}</span>
        </div>
      )}
      <form className="assistant-form composer" onSubmit={submit}>
        <textarea
          ref={composer}
          rows={1}
          data-testid="assistant-input"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKeyDown}
          onFocus={() => onFocusChange(true)}
          onBlur={() => onFocusChange(false)}
          placeholder={busy ? 'VEX is answering…' : 'Message VEX (Shift+Enter for a new line)'}
          aria-label="Message to the assistant"
          maxLength={2000}
        />
        {busy ? (
          <button type="button" className="icon-btn accent" aria-label="Stop" title="Stop answering" data-testid="assistant-stop" onClick={chat.stop}>
            <StopIcon />
          </button>
        ) : (
          <button type="submit" className="icon-btn accent" disabled={!text.trim()} aria-label="Send" data-testid="assistant-send">
            <SendIcon />
          </button>
        )}
      </form>
    </div>
  );
}
