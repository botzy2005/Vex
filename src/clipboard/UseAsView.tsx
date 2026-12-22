import { useEffect, useRef, useState } from 'react';
import { useBackend, useSubscription } from '../backend/hooks';
import { PanelHeader } from '../island/PanelHeader';
import { Button, EmptyState, Spinner } from '../shared/ui/primitives';
import type { AiEvent, ClipboardItem, ClipOffer, ClipTransform, LauncherAiInfo, LauncherAiKind } from '../shared/types';

const NAMES: Record<ClipTransform, string> = {
  jsonPretty: 'Tidy JSON',
  jsonCompact: 'Compact JSON',
  markdownTable: 'Markdown table',
  cleanLinks: 'Links without tracking',
  links: 'Only the links',
  emails: 'Only the email addresses',
  cleanUp: 'Clean up spacing',
  plainText: 'Without Markdown',
  oneLine: 'One line',
  bulletList: 'Bullet list',
  codeBlock: 'Code block',
  sortLines: 'Sort lines A to Z',
  uniqueLines: 'Remove repeated lines',
  sentenceCase: 'Sentence case',
  titleCase: 'Title Case',
  upper: 'UPPERCASE',
  lower: 'lowercase',
};
type AiAction = Exclude<LauncherAiKind, 'ask'>;
const AI: Array<{ kind: AiAction; name: string }> = [
  { kind: 'summarize', name: 'Summarise' },
  { kind: 'rewrite', name: 'Improve writing' },
  { kind: 'translate', name: 'Translate' },
  { kind: 'explain', name: 'Explain' },
];
const LANGUAGES = ['English', 'Spanish', 'French', 'German', 'Portuguese', 'Italian', 'Hindi', 'Tamil', 'Arabic', 'Chinese', 'Japanese', 'Korean'];

type Pick = { type: 'local'; offer: ClipOffer } | { type: 'ai'; kind: AiAction };
interface Answer {
  requestId: number | null;
  state: 'busy' | 'done' | 'error';
  text: string;
  error: string | null;
}

const message = (e: unknown) => String(e instanceof Error ? e.message : e);
const keyOf = (p: Pick) => (p.type === 'local' ? p.offer.transform : `ai-${p.kind}`);

/**
 * One copied text, offered in the other forms it can be used in. Everything in the first group happens on this PC. The
 * AI group is there only when the user switched it on, and nothing is sent until Send is pressed.
 */
export function UseAsView({ item, ai, onBack, onCopied }: { item: ClipboardItem; ai: boolean; onBack(): void; onCopied(): void }) {
  const backend = useBackend();
  const [offers, setOffers] = useState<ClipOffer[] | null>(null);
  const [picked, setPicked] = useState<Pick | null>(null);
  const [info, setInfo] = useState<LauncherAiInfo | null>(null);
  const [language, setLanguage] = useState(LANGUAGES[0]!);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const answerRef = useRef(answer);
  answerRef.current = answer;

  useEffect(() => {
    let alive = true;
    backend
      .clipboardTransforms(item.id)
      .then((o) => {
        if (!alive) return;
        setOffers(o);
        setPicked((p) => p ?? (o[0] ? { type: 'local', offer: o[0] } : null));
        requestAnimationFrame(() => list.current?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus());
      })
      .catch((e) => {
        if (!alive) return;
        setOffers([]);
        setError(message(e));
      });
    return () => {
      alive = false;
    };
  }, [backend, item.id]);

  useEffect(() => {
    if (ai) backend.launcherAiInfo().then(setInfo).catch(() => setInfo(null));
  }, [backend, ai]);

  useSubscription<AiEvent>(
    (cb) => backend.onClipboardAi(cb),
    (e) =>
      setAnswer((a) => {
        if (!a || a.state !== 'busy' || (a.requestId !== null && a.requestId !== e.requestId)) return a;
        const next = { ...a, requestId: e.requestId };
        if (e.kind === 'delta') return { ...next, text: a.text + (e.text ?? '') };
        if (e.kind === 'done') return { ...next, state: 'done' };
        if (e.kind === 'cancelled') return null;
        if (e.kind === 'error') return { ...next, state: 'error', error: e.message ?? 'The AI request failed.' };
        return next;
      }),
  );

  const stop = () => {
    if (answerRef.current?.state === 'busy') void backend.aiCancel().catch(() => undefined);
    setAnswer(null);
  };
  // Leaving the view while an answer is on its way stops it: nobody would see it.
  useEffect(() => () => {
    if (answerRef.current?.state === 'busy') void backend.aiCancel().catch(() => undefined);
  }, [backend]);

  const choose = (p: Pick) => {
    if (picked && keyOf(p) === keyOf(picked)) return;
    stop();
    setError(null);
    setPicked(p);
  };
  const send = async (kind: AiAction) => {
    setError(null);
    setAnswer({ requestId: null, state: 'busy', text: '', error: null });
    try {
      const id = await backend.clipboardAiSend(item.id, kind, kind === 'translate' ? language : null);
      setAnswer((a) => (a && a.requestId === null ? { ...a, requestId: id } : a));
    } catch (e) {
      setAnswer({ requestId: null, state: 'error', text: '', error: message(e) });
    }
  };
  const finish = async (f: () => Promise<void>) => {
    setError(null);
    try {
      await f();
      onCopied();
    } catch (e) {
      setError(message(e));
    }
  };
  const copyLocal = (o: ClipOffer) => finish(() => backend.clipboardCopyAs(item.id, o.transform));

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onBack();
    }
  };
  const onListKey = (e: React.KeyboardEvent) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const all = [...(list.current?.querySelectorAll<HTMLButtonElement>('button') ?? [])];
    const next = all[all.indexOf(document.activeElement as HTMLButtonElement) + (e.key === 'ArrowDown' ? 1 : -1)];
    next?.focus();
    next?.click();
  };

  const option = (p: Pick, name: string) => (
    <button key={keyOf(p)} type="button" className="useas-option" aria-pressed={picked !== null && keyOf(picked) === keyOf(p)} data-testid={`useas-${keyOf(p)}`} onClick={() => choose(p)} onDoubleClick={() => p.type === 'local' && void copyLocal(p.offer)}>
      {name}
    </button>
  );

  return (
    <div className="clip-panel" data-testid="clip-useas" onKeyDown={onKeyDown}>
      <PanelHeader title="Use as" meta={<span className="useas-source">{item.preview.split('\n')[0]}</span>} actions={<Button variant="quiet" size="sm" data-testid="useas-back" onClick={onBack}>Back</Button>} />
      {error && <div className="notif-note" role="alert" data-testid="useas-error">{error}</div>}
      {offers === null ? (
        <div className="useas-wait"><Spinner /></div>
      ) : offers.length === 0 && !ai ? (
        <EmptyState testId="useas-empty" title="Nothing to change" body="This text is already in every form VEX can offer." />
      ) : (
        <div className="useas-body">
          <div className="useas-list" ref={list} onKeyDown={onListKey} role="group" aria-label="Forms">
            {offers.map((o) => option({ type: 'local', offer: o }, NAMES[o.transform]))}
            {ai && <div className="useas-group">AI</div>}
            {ai && AI.map((a) => option({ type: 'ai', kind: a.kind }, a.name))}
          </div>
          <div className="useas-result">
            {picked?.type === 'local' && (
              <>
                <pre className="useas-preview" data-testid="useas-preview" tabIndex={0}>{picked.offer.preview}{picked.offer.more && '…'}</pre>
                <div className="useas-foot">
                  <span className="clip-meta">{picked.offer.more ? 'Only the beginning is shown' : ''}</span>
                  <Button variant="primary" size="sm" data-testid="useas-copy" onClick={() => void copyLocal(picked.offer)}>Copy</Button>
                </div>
              </>
            )}
            {picked?.type === 'ai' && (
              <>
                <div className="useas-preview" data-testid="useas-answer" data-state={answer?.state ?? 'ready'} aria-live="polite" tabIndex={0}>
                  {answer?.text}
                  {answer?.state === 'busy' && !answer.text && <span className="useas-dim">Waiting for {info?.provider ?? 'the model'}…</span>}
                  {answer?.state === 'error' && <span className="useas-fail" role="alert">{answer.error}</span>}
                  {!answer && (
                    <span className="useas-dim" data-testid="useas-disclosure">
                      {info?.ready === false ? info.problem : `Sends this text to ${info ? `${info.provider}${info.model ? ` (${info.model})` : ''}` : 'your AI provider'}. Nothing is sent until you press Send.`}
                    </span>
                  )}
                </div>
                <div className="useas-foot">
                  {picked.kind === 'translate' && answer?.state !== 'busy' ? (
                    <select className="useas-lang" aria-label="Translate into" data-testid="useas-language" value={language} onChange={(e) => { setLanguage(e.target.value); setAnswer(null); }}>
                      {LANGUAGES.map((l) => <option key={l}>{l}</option>)}
                    </select>
                  ) : <span />}
                  {answer?.state === 'busy' ? (
                    <Button size="sm" data-testid="useas-stop" onClick={stop}>Stop</Button>
                  ) : answer?.state === 'done' && answer.text.trim() ? (
                    <Button variant="primary" size="sm" data-testid="useas-copy" onClick={() => void finish(() => backend.clipboardWrite(answer.text.trim()))}>Copy</Button>
                  ) : (
                    <Button variant="primary" size="sm" data-testid="useas-send" disabled={info?.ready === false} onClick={() => void send(picked.kind)}>{answer ? 'Try again' : 'Send'}</Button>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
