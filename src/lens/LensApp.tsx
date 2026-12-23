import { type CSSProperties, type FormEvent, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Markdown } from '../assistant/Markdown';
import { useBackend, useResolvedTheme, useSettings, useSubscription } from '../backend/hooks';
import { DEFAULT_ACCENT, onAccent, readableAccent } from '../island/accent';
import { CloseIcon, LensIcon, SearchIcon, SendIcon, SparkIcon, StopIcon } from '../island/icons';
import { CopyIcon, CropIcon, SaveIcon } from '../screenshot/icons';
import { Button, IconButton, Spinner } from '../shared/ui/primitives';
import type { Area, LensCode, LensCodeAt, LensFound, LensInfo, LensTask, LensView, LensWebMatches } from '../shared/types';
import { AgainIcon, BackIcon, ChevronIcon, GlobeIcon, ListIcon, NoteIcon, TranslateIcon } from './icons';
import { actionsFor, codeText, explainPart, followUps, hostOf, languagesWith, type Pick, pickedText, splitSearch } from './model';
import { Picture } from './Picture';
import { useLensChat } from './useLensChat';

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));
const LABEL: Record<Exclude<LensTask['type'], 'translate' | 'ask'>, string> = { identify: 'What is this?', explain: 'Explain', summarize: 'Summarise' };
const ICON = { identify: LensIcon, explain: SparkIcon, summarize: ListIcon };

/** What is in the part of the screen that was selected. Everything here is dropped when the window closes. */
export function LensApp() {
  const backend = useBackend();
  const { settings, update } = useSettings();
  const theme = useResolvedTheme(settings?.appearance.theme);
  const a = settings?.appearance;
  const accent = readableAccent(a?.accentSource === 'custom' && a.customAccent ? a.customAccent : DEFAULT_ACCENT, theme);
  // before the first paint, or a light window opens with a dark frame
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  const chat = useLensChat();
  const { reset } = chat;

  const [view, setView] = useState<LensView | null>(null);
  const [found, setFound] = useState<LensFound | null>(null);
  const [info, setInfo] = useState<LensInfo | null>(null);
  const [web, setWeb] = useState<{ state: 'busy' } | { state: 'done'; matches: LensWebMatches } | { state: 'error'; message: string } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [note, setNote] = useState<{ text: string; kind: 'ok' | 'error' } | null>(null);
  /** The action waiting for permission to send the picture away. */
  const [consent, setConsent] = useState<LensTask | 'again' | null>(null);
  /** Permission for this picture only. */
  const [once, setOnce] = useState(false);
  const [question, setQuestion] = useState('');
  /** Chosen on the picture: words, or else a part of it. */
  const [pick, setPick] = useState<Pick | null>(null);
  const [area, setArea] = useState<Area | null>(null);
  /** The text section, when the user has opened or closed it. */
  const [textOpen, setTextOpen] = useState<boolean | null>(null);
  /** Going between a part and the whole: the old picture stays until the new one is there. */
  const swapping = useRef(false);
  const current = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);

  // A provider, model or key chosen meanwhile in Settings counts from now on.
  const refreshInfo = useCallback(async () => {
    try {
      const i = await backend.lensInfo();
      setInfo(i);
      return i;
    } catch {
      return null;
    }
  }, [backend]);
  const load = useCallback(async () => {
    const mine = ++current.current;
    reset();
    if (!swapping.current) setView(null);
    swapping.current = false;
    setFound(null);
    setPick(null);
    setArea(null);
    setTextOpen(null);
    setWeb(null);
    setProblem(null);
    setNote(null);
    setConsent(null);
    setOnce(false);
    setQuestion('');
    try {
      const v = await backend.lensView();
      if (mine !== current.current) return;
      setView(v);
      void refreshInfo();
      const [f] = await Promise.allSettled([backend.lensRead()]);
      if (mine !== current.current) return;
      setFound(f.status === 'fulfilled' ? f.value : { text: '', textProblem: errText(f.reason), words: [], codes: [], links: [] });
    } catch (e) {
      if (mine === current.current) setProblem(errText(e));
    }
  }, [backend, reset, refreshInfo]);
  // Listening comes first: the window is made while the user is still selecting, and the picture may arrive any moment.
  useSubscription<null>(async (cb) => {
    const off = await backend.onLensNew(() => cb(null));
    cb(null);
    return off;
  }, () => void load());
  useEffect(() => void refreshInfo(), [settings?.ai, settings?.lens, refreshInfo]);
  useEffect(() => {
    window.addEventListener('focus', refreshInfo);
    return () => window.removeEventListener('focus', refreshInfo);
  }, [refreshInfo]);

  const busy = chat.phase !== 'idle';
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as Element).closest?.('input, select, pre');
      if ((e.ctrlKey || e.metaKey) && !typing && !e.isComposing) {
        const n = found?.words.length ?? 0;
        if (e.key === 'a' && n) {
          e.preventDefault();
          setPick({ a: 0, b: n - 1 });
        } else if (e.key === 'c' && pick) {
          e.preventDefault();
          void copy(pickedText(found!.words, pick), 'Text copied');
        }
        return;
      }
      if (e.key !== 'Escape' || e.isComposing) return;
      e.preventDefault();
      if (consent) setConsent(null);
      else if (pick || area) {
        setPick(null);
        setArea(null);
      } else if (busy) chat.stop();
      else void backend.lensClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
  useEffect(() => {
    if (!note || note.kind === 'error') return;
    const t = window.setTimeout(() => setNote(null), 2400);
    return () => window.clearTimeout(t);
  }, [note]);
  useEffect(() => {
    const el = scroller.current;
    if (el && (chat.turns.length || chat.streaming || chat.error || consent)) el.scrollTop = el.scrollHeight;
  }, [chat.turns.length, chat.streaming, chat.error, consent]);

  const act = async (f: () => Promise<unknown>, ok?: string) => {
    try {
      await f();
      if (ok) setNote({ text: ok, kind: 'ok' });
    } catch (e) {
      setNote({ text: errText(e), kind: 'error' });
    }
  };
  const copy = (text: string, ok = 'Copied') => act(() => navigator.clipboard.writeText(text), ok);

  const ask = async (task: LensTask, allowed = once) => {
    if (busy) return;
    const i = info ?? (await refreshInfo());
    if (i && !i.problem && !i.allowed && !allowed) return setConsent(task);
    if ((await chat.ask(task, allowed)) && task.type === 'ask') setQuestion('');
  };
  /** Show another cut of the same picture. */
  const recut = async (f: () => Promise<void>) => {
    swapping.current = true;
    try {
      await f();
    } catch (e) {
      swapping.current = false;
      setNote({ text: errText(e), kind: 'error' });
    }
  };
  const again = async (allowed = once) => {
    if (busy) return;
    const i = info ?? (await refreshInfo());
    if (i && !i.problem && !i.allowed && !allowed) return setConsent('again');
    await chat.again(allowed);
  };
  const allow = async (always: boolean) => {
    const task = consent!;
    setConsent(null);
    if (always) {
      await update({ lens: { cloud: true } });
      await refreshInfo();
    } else setOnce(true);
    await (task === 'again' ? again(true) : ask(task, true));
  };
  const findOnWeb = async () => {
    setWeb({ state: 'busy' });
    const mine = current.current;
    try {
      const matches = await backend.lensWeb();
      if (mine === current.current) setWeb({ state: 'done', matches });
    } catch (e) {
      if (mine === current.current) setWeb({ state: 'error', message: errText(e) });
    }
  };

  const text = found?.text.trim() ?? '';
  const language = settings?.lens.translateTo ?? 'English';
  const actions = actionsFor(info, !!text);
  const picked = pick && found ? pickedText(found.words, pick) : '';
  const canAsk = !!info && !info.problem;
  const talking = chat.turns.length > 0 || busy;
  /** Needs its own key and no AI provider. */
  const find = info?.web && <button type="button" className="ln-chip" disabled={web?.state === 'busy' || !view} data-testid="lens-find" onClick={() => void findOnWeb()}><GlobeIcon />Find on the web</button>;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (question.trim()) void ask({ type: 'ask', question: question.trim() });
  };

  return (
    <div className="ln" data-testid="lens" data-motion={a?.motion ?? 'normal'} style={{ '--accent': accent, '--on-accent': onAccent(accent) } as CSSProperties}>
      <div className="ln-panel" role="dialog" aria-label="VEX Lens">
        <header className="ln-head" data-tauri-drag-region>
          <LensIcon width={16} height={16} />
          <h1 data-tauri-drag-region>Lens</h1>
          <span className="grow" data-tauri-drag-region />
          <Button size="sm" variant="quiet" data-testid="lens-again" onClick={() => void act(() => backend.lensStart())}>New selection</Button>
          <IconButton size="sm" label="Close" tipSide="bottom" data-testid="lens-close" onClick={() => void backend.lensClose()}><CloseIcon /></IconButton>
        </header>

        {problem ? (
          <div className="ln-gone" role="alert" data-testid="lens-problem">
            <p>{problem}</p>
            <Button variant="primary" onClick={() => void act(() => backend.lensStart())}>Select an area</Button>
          </div>
        ) : (
          <>
            <div className="ln-scroll" ref={scroller} data-testid="lens-scroll">
              {view
                ? <Picture view={view} found={found} small={talking} pick={pick} area={area} onPick={setPick} onArea={setArea} onCode={(c: LensCodeAt) => (c.type === 'link' ? void act(() => backend.lensOpen(c.url)) : void copy(codeText(c).copy))} />
                : <div className="ln-picture"><Spinner label="Loading the picture" /></div>}
              <div className="ln-tools" data-mode={picked ? 'text' : area ? 'area' : 'picture'} role="toolbar" aria-label={picked ? 'Selected text' : area ? 'Selected part' : 'Picture'}>
                {picked ? (
                  <>
                    <Button size="sm" variant="quiet" icon={<CopyIcon />} data-testid="pick-copy" onClick={() => void copy(picked, 'Text copied')}>Copy</Button>
                    <Button size="sm" variant="quiet" icon={<SearchIcon />} data-testid="pick-search" onClick={() => void act(() => backend.lensSearch(picked))}>Search</Button>
                    {canAsk && <Button size="sm" variant="quiet" disabled={busy} icon={<TranslateIcon />} data-testid="pick-translate" onClick={() => void ask({ type: 'translate', language, text: picked })}>Translate</Button>}
                    {canAsk && <Button size="sm" variant="quiet" disabled={busy} icon={<SparkIcon />} data-testid="pick-explain" onClick={() => void ask({ type: 'ask', question: explainPart(picked) })}>Explain</Button>}
                    <Button size="sm" variant="quiet" icon={<NoteIcon />} data-testid="pick-note" onClick={() => void act(() => backend.lensNote(picked), 'Added to your notes')}>Note</Button>
                  </>
                ) : area ? (
                  <>
                    <Button size="sm" variant="primary" icon={<CropIcon />} data-testid="lens-focus" onClick={() => void recut(() => backend.lensFocus(area))}>Look at this part</Button>
                    <Button size="sm" variant="quiet" onClick={() => setArea(null)}>Cancel</Button>
                  </>
                ) : (
                  <>
                    {view?.part && <Button size="sm" variant="quiet" icon={<BackIcon />} data-testid="lens-whole" onClick={() => void recut(() => backend.lensWhole())}>Whole picture</Button>}
                    <span className="ln-hint">{found && (found.words.length > 0 ? 'Drag over the text to select it' : 'Drag to look at one part')}</span>
                    <IconButton size="sm" tipSide="top" label="Copy picture" data-testid="lens-copy-picture" onClick={() => void act(() => backend.lensCopyPicture(), 'Picture copied')}><CopyIcon /></IconButton>
                    <IconButton size="sm" tipSide="top" label="Keep as screenshot" data-testid="lens-save-picture" onClick={() => void act(() => backend.lensSavePicture(), 'Added to your screenshots')}><SaveIcon /></IconButton>
                    <IconButton size="sm" tipSide="top" data-tip-align="end" label="Search Google Images" data-testid="lens-picture-search" onClick={() => void act(() => backend.lensPictureSearch(), 'Picture copied. Paste it into Google Images with Ctrl+V.')}><GlobeIcon /></IconButton>
                  </>
                )}
              </div>

              {found?.codes.map((c, i) => <CodeCard key={i} code={c} onOpen={(u) => void act(() => backend.lensOpen(u))} onCopy={(t) => void copy(t)} />)}

              <TextSection key={view?.id} found={found} text={text} open={textOpen ?? !talking} onToggle={setTextOpen} onCopy={(t) => void copy(t, 'Text copied')} onSearch={(t) => void act(() => backend.lensSearch(t))} onOpen={(u) => void act(() => backend.lensOpen(u))} />

              {web && (
                <section className="ln-section" data-testid="lens-web">
                  <h2>On the web</h2>
                  {web.state === 'busy' && <p className="ln-dim"><Spinner size="sm" label="Searching" /> Asking Google Cloud Vision…</p>}
                  {web.state === 'error' && <p className="ln-error" role="alert">{web.message}</p>}
                  {web.state === 'done' && <Matches m={web.matches} onOpen={(u) => void act(() => backend.lensOpen(u))} onSearch={(t) => void act(() => backend.lensSearch(t))} />}
                </section>
              )}

              {chat.turns.map((t, i) => t.role === 'you'
                ? <div key={i} className="ln-you" data-testid="lens-question"><span>{t.text}</span>{t.note && <small>{t.note}</small>}</div>
                : <Answer key={i} text={t.text} onAgain={i === chat.turns.length - 1 && !busy ? () => void again() : undefined} onCopy={(a) => void copy(a, 'Answer copied')} onSearch={(q) => void act(() => backend.lensSearch(q))} />)}
              {!busy && !chat.error && !consent && canAsk && chat.turns[chat.turns.length - 1]?.role === 'vex' && (
                <div className="ln-row ln-follow" role="group" aria-label="Ask further">
                  {followUps(chat.last, language).map((f) => <button type="button" key={f.label} className="ln-chip" data-testid="lens-follow" onClick={() => void ask({ type: 'ask', question: f.question })}>{f.label}</button>)}
                </div>
              )}
              {(chat.phase === 'waiting' || chat.phase === 'thinking') && <p className="ln-dim" role="status" data-testid="lens-waiting"><span className="ln-dots" aria-hidden><i /><i /><i /></span> {chat.phase === 'thinking' ? 'Thinking…' : 'Looking…'}</p>}
              {chat.streaming && <div className="ln-answer" data-live data-testid="lens-streaming"><Markdown text={splitSearch(chat.streaming).text} /></div>}
              {chat.error && (
                <div className="ln-error" role="alert" data-testid="lens-error">
                  <p>{chat.error.message}</p>
                  <Button size="sm" data-testid="lens-retry" onClick={() => void (chat.error!.again ? again() : ask(chat.error!.task))}>Try again</Button>
                </div>
              )}

              {consent && info && (
                <section className="ln-consent" role="alertdialog" aria-label={`Send this to ${info.provider}?`} data-testid="lens-consent">
                  <h2>Send this to {info.provider}?</h2>
                  <p>The area you selected and the text in it would leave this PC. VEX sends nothing until you allow it.</p>
                  <div className="ln-row">
                    <Button size="sm" variant="primary" autoFocus data-testid="lens-allow-once" onClick={() => void allow(false)}>For this picture</Button>
                    <Button size="sm" data-testid="lens-allow-always" onClick={() => void allow(true)}>Always allow</Button>
                    <Button size="sm" variant="quiet" data-testid="lens-deny" onClick={() => setConsent(null)}>Cancel</Button>
                  </div>
                </section>
              )}
            </div>

            <footer className="ln-foot">
              {note && <p className="ln-note" role={note.kind === 'error' ? 'alert' : 'status'} data-kind={note.kind} data-testid="lens-note">{note.text}</p>}
              {info?.problem ? (
                <div className="ln-setup" data-testid="lens-setup">
                  <p>{info.problem} Reading text and QR codes works without it.</p>
                  <div className="ln-row">
                    {find}
                    <Button size="sm" data-testid="lens-open-settings" onClick={() => void act(() => backend.openSettingsPage('assistant'))}>Open Settings</Button>
                  </div>
                </div>
              ) : (
                <>
                  <div className="ln-actions" role="group" aria-label="Ask about this">
                    {actions.map((a) => a === 'translate' ? (
                      <span className="ln-split" key={a}>
                        <button type="button" className="ln-chip" disabled={busy || !view} data-testid="lens-translate" onClick={() => void ask({ type: 'translate', language })}><TranslateIcon />Translate</button>
                        <select aria-label="Translate to" value={language} disabled={busy} data-testid="lens-language" onChange={(e) => void update({ lens: { translateTo: e.target.value } })}>
                          {languagesWith(language).map((l) => <option key={l}>{l}</option>)}
                        </select>
                      </span>
                    ) : a !== 'ask' && (
                      <button type="button" key={a} className="ln-chip" disabled={busy || !view} data-testid={`lens-${a}`} onClick={() => void ask({ type: a })}>{(() => { const I = ICON[a]; return <I />; })()}{LABEL[a]}</button>
                    ))}
                    {find}
                  </div>
                  <form className="ln-ask" onSubmit={submit}>
                    <input type="text" aria-label="Ask about this" placeholder={talking ? 'Ask something else about it' : 'Ask about this'} maxLength={2000} value={question} data-testid="lens-input" onChange={(e) => setQuestion(e.target.value)} />
                    {busy
                      ? <IconButton size="sm" label="Stop" data-testid="lens-stop" onClick={chat.stop}><StopIcon /></IconButton>
                      : <IconButton size="sm" type="submit" label="Ask" disabled={!question.trim() || !view} data-testid="lens-send"><SendIcon /></IconButton>}
                  </form>
                  <p className="ln-where" data-testid="lens-where">
                    <span>{info && where(info)}</span>
                    {chat.turns.length > 1 && !busy && <button type="button" className="ln-link" data-testid="lens-keep" onClick={() => void act(() => backend.lensKeep())}>Continue in the assistant</button>}
                  </p>
                </>
              )}
            </footer>
          </>
        )}
      </div>
    </div>
  );
}

const where = (i: LensInfo) => `${i.model}, ${i.local ? 'on this PC' : `through ${i.provider}`}${i.sees ? '' : '. It reads text but cannot look at pictures'}`;

function CodeCard({ code, onOpen, onCopy }: { code: LensCode; onOpen(url: string): void; onCopy(text: string): void }) {
  const t = codeText(code);
  return (
    <section className="ln-section ln-code" data-testid="lens-code" data-type={code.type}>
      <div>
        <h2>{code.type === 'wifi' ? 'Wi-Fi QR code' : 'QR code'}</h2>
        <p className="ln-strong">{t.title}</p>
        <p className="ln-dim ln-break">{t.detail}</p>
      </div>
      <div className="ln-row">
        {code.type === 'link' && <Button size="sm" variant="primary" data-testid="lens-code-open" onClick={() => onOpen(code.url)}>Open</Button>}
        <Button size="sm" data-testid="lens-code-copy" onClick={() => onCopy(t.copy)}>{t.copyLabel}</Button>
      </div>
    </section>
  );
}

function TextSection({ found, text, open, onToggle, onCopy, onSearch, onOpen }: { found: LensFound | null; text: string; open: boolean; onToggle(open: boolean): void; onCopy(t: string): void; onSearch(t: string): void; onOpen(u: string): void }) {
  const box = useRef<HTMLPreElement>(null);
  /** The part of the text that is selected, or all of it. */
  const chosen = () => {
    const s = window.getSelection();
    const part = s && box.current && s.anchorNode && box.current.contains(s.anchorNode) ? s.toString().trim() : '';
    return part || text;
  };
  const keep = (e: { preventDefault(): void }) => e.preventDefault(); // a click must not drop the selection
  if (!found) return <p className="ln-dim" role="status" data-testid="lens-reading"><Spinner size="sm" label="Reading" /> Reading the text…</p>;
  if (!text) {
    if (found.codes.length && !found.textProblem) return null;
    return <p className="ln-dim" data-testid="lens-no-text">{found.textProblem ?? 'There is no text in this picture.'}</p>;
  }
  return (
    <section className="ln-section" data-testid="lens-text-section">
      <div className="ln-section-head">
        <button type="button" className="ln-fold" aria-expanded={open} data-testid="lens-text-toggle" onClick={() => onToggle(!open)}><h2>Text</h2><ChevronIcon /></button>
        <div className="ln-row">
          <Button size="sm" variant="quiet" onMouseDown={keep} data-testid="lens-search-text" onClick={() => onSearch(chosen())}>Search</Button>
          <Button size="sm" onMouseDown={keep} data-testid="lens-copy-text" onClick={() => onCopy(chosen())}>Copy</Button>
        </div>
      </div>
      {open && <pre className="ln-text" ref={box} tabIndex={0} aria-label="Text in the picture" data-testid="lens-text">{text}</pre>}
      {open && found.links.length > 0 && (
        <div className="ln-links">
          {found.links.map((u) => <button type="button" className="ln-link" key={u} title={u} data-testid="lens-link" onClick={() => onOpen(u)}>Open {hostOf(u)}</button>)}
        </div>
      )}
    </section>
  );
}

function Answer({ text, onCopy, onSearch, onAgain }: { text: string; onCopy(t: string): void; onSearch(t: string): void; onAgain?(): void }) {
  const a = splitSearch(text);
  return (
    <div className="ln-answer" data-testid="lens-answer">
      <Markdown text={a.text} />
      <div className="ln-row">
        {a.search && <Button size="sm" icon={<SearchIcon />} data-testid="lens-search-answer" onClick={() => onSearch(a.search!)}>Search “{a.search}”</Button>}
        <IconButton size="sm" label="Copy" tipSide="top" data-testid="lens-copy-answer" onClick={() => onCopy(a.text)}><CopyIcon /></IconButton>
        {onAgain && <IconButton size="sm" label="Answer again" tipSide="top" data-testid="lens-answer-again" onClick={onAgain}><AgainIcon /></IconButton>}
      </div>
    </div>
  );
}

function Matches({ m, onOpen, onSearch }: { m: LensWebMatches; onOpen(u: string): void; onSearch(t: string): void }) {
  if (!m.guess && !m.pages.length && !m.about.length) return <p className="ln-dim">Google found nothing that matches this picture.</p>;
  return (
    <>
      {m.guess && <p className="ln-strong">{m.guess} <button type="button" className="ln-link" onClick={() => onSearch(m.guess!)}>Search</button></p>}
      {m.about.length > 0 && <p className="ln-dim">{m.about.join(', ')}</p>}
      <ul className="ln-pages">
        {m.pages.map((p) => (
          <li key={p.url}><button type="button" title={p.url} data-testid="lens-page" onClick={() => onOpen(p.url)}><span>{p.title}</span><small>{p.site}</small></button></li>
        ))}
      </ul>
    </>
  );
}
