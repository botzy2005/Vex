import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useBackend, useNotices, useResolvedTheme, useSettings, useWindowMaterial } from '../backend/hooks';
import { DEFAULT_ACCENT } from '../island/accent';
import { BellIcon, CameraIcon, ClipboardIcon, IslandIcon, LensIcon, LyricsIcon, PowerIcon, SearchIcon } from '../island/icons';
import { HotkeyInput, Segmented, Select, Toggle } from '../settings/controls';
import { IslandPreview } from '../settings/IslandPreview';
import { activePreset, PRESETS } from '../settings/presets';
import type { Settings, SettingsPatch, StartupState } from '../shared/types';

type StepProps = { s: Settings; update(p: SettingsPatch): Promise<void> };

/** An island that arrives and opens, so the first thing seen is what VEX is. Decoration only. */
function Scene() {
  return (
    <div className="scene" aria-hidden>
      <div className="scene-island">
        <span className="scene-art" />
        <span className="scene-text"><b>Night Drive</b><i>Counting down the miles</i></span>
        <span className="scene-eq"><i /><i /><i /><i /></span>
      </div>
      <svg className="scene-pointer" viewBox="-1 -1 18 24" aria-hidden><path d="M0 0v18l3.7-4.2 2.9 8.2 2.5-1.5-2.8-8h5.2z" /></svg>
    </div>
  );
}

function Item({ icon, title, hint, children }: { icon: ReactNode; title: string; hint: ReactNode; children: ReactNode }) {
  return (
    <div className="wl-item">
      <span className="wl-icon" aria-hidden>{icon}</span>
      <div><b>{title}</b><p>{hint}</p></div>
      <div className="wl-control">{children}</div>
    </div>
  );
}

function Look({ s, update }: StepProps) {
  const a = s.appearance;
  const theme = useResolvedTheme(a.theme);
  const current = activePreset(a);
  return (
    <>
      <IslandPreview a={{ ...a, sizeScale: 0.8 }} theme={theme} accent={a.customAccent || DEFAULT_ACCENT} />
      <div className="presets wl-presets" role="group" aria-label="Look">
        {PRESETS.map((p) => (
          <button key={p.id} className="preset" data-active={current === p.id} aria-pressed={current === p.id} data-testid={`preset-${p.id}`} title={p.blurb} onClick={() => void update({ appearance: p.look })}>
            <span className="preset-swatch" data-theme={p.look.theme} data-shape={p.look.shape} style={{ ['--sw' as string]: p.look.customAccent }}><i /></span>
            <span className="preset-name">{p.name}</span>
          </button>
        ))}
      </div>
      <Item icon={<IslandIcon />} title="When nothing is happening" hint="Hidden, it comes back when you move the pointer to the top edge.">
        <Segmented<'always' | 'auto'> label="Visibility" testId="visibility" value={s.island.visibility} onChange={(v) => update({ island: { visibility: v } })}
          options={[{ value: 'always', label: 'Stay' }, { value: 'auto', label: 'Hide' }]} />
      </Item>
    </>
  );
}

function Features({ s, update }: StepProps) {
  const backend = useBackend();
  const [startup, setStartup] = useState<StartupState | null>(null);
  const [error, setError] = useState('');
  useEffect(() => void backend.startupGet().then(setStartup).catch(() => setStartup('unsupported')), [backend]);
  return (
    <>
      <Item icon={<BellIcon />} title="Windows notifications" hint="New ones appear on the island. Windows asks you once to allow it.">
        <Toggle label="Windows notifications" testId="wl-notifications" checked={s.notifications.enabled} onChange={(v) => void update({ notifications: { enabled: v } })} />
      </Item>
      <Item icon={<ClipboardIcon />} title="Clipboard history" hint="The last things you copied, one click away. Kept on this PC and gone when VEX closes; passwords are skipped.">
        <Toggle label="Clipboard history" testId="wl-clipboard" checked={s.clipboard.enabled} onChange={(v) => void update({ clipboard: { enabled: v } })} />
      </Item>
      <Item icon={<LyricsIcon />} title="Find lyrics" hint="Sends the song’s title, artist, album and length to the free service LRCLIB.">
        <Toggle label="Find lyrics" testId="wl-lyrics" checked={s.music.lyricsOnline} onChange={(v) => void update({ music: { lyricsOnline: v } })} />
      </Item>
      <Item icon={<PowerIcon />} title="Start with Windows" hint={error || (startup === 'blocked' ? 'Switched off in Task Manager. Turn it on here to allow it again.' : 'VEX is there when you sign in.')}>
        <Toggle label="Start with Windows" testId="wl-startup" checked={startup === 'on'} disabled={startup === null || startup === 'unsupported'}
          onChange={(v) => void backend.startupSet(v).then(setStartup).catch((e) => setError(String(e instanceof Error ? e.message : e)))} />
      </Item>
    </>
  );
}

type Choice = 'none' | 'local' | 'key';

function Assistant({ s, update, choice, choose }: StepProps & { choice: Choice; choose(c: Choice): void }) {
  const backend = useBackend();
  const [models, setModels] = useState<string[] | null>(null);
  const [state, setState] = useState<'idle' | 'looking' | 'missing'>('idle');
  const look = async () => {
    setState('looking');
    try {
      const m = await backend.aiListModels('ollama');
      setModels(m);
      setState('idle');
      const now = s.ai.models.ollama;
      await update({ ai: { provider: 'ollama', ...(m.length && !(now && m.includes(now)) ? { models: { ollama: m[0] } } : {}) } });
    } catch {
      setModels(null);
      setState('missing');
    }
  };
  const pick = (c: Choice) => {
    choose(c);
    if (c === 'local') void look();
  };
  const Option = ({ id, title, text }: { id: Choice; title: string; text: string }) => (
    <button type="button" role="radio" aria-checked={choice === id} className="wl-option" data-testid={`wl-ai-${id}`} onClick={() => pick(id)}>
      <i aria-hidden /><span><b>{title}</b><em>{text}</em></span>
    </button>
  );
  return (
    <div role="radiogroup" aria-label="Assistant" className="wl-options">
      <Option id="none" title="Not now" text="Everything else works without it." />
      <Option id="local" title="On this PC, with Ollama" text="Free and private: nothing you ask leaves this PC. Needs the Ollama app." />
      {choice === 'local' && (
        <div className="wl-detail" role="status" data-testid="wl-ollama">
          {state === 'looking' && <p>Looking for Ollama…</p>}
          {state === 'missing' && (
            <p>Ollama is not running. Get it from ollama.com and start it, then <button type="button" className="link-btn" onClick={() => void look()}>look again</button>.</p>
          )}
          {state === 'idle' && models && (models.length === 0
            ? <p>Ollama is running, but has no model yet. Install one in Ollama, then <button type="button" className="link-btn" onClick={() => void look()}>look again</button>.</p>
            : <><p>Ollama is ready. Answer with</p><Select label="Model" testId="wl-model" value={s.ai.models.ollama ?? models[0]} options={models.map((m) => ({ value: m, label: m }))} onChange={(v) => void update({ ai: { models: { ollama: v } } })} /></>)}
        </div>
      )}
      <Option id="key" title="With my own key" text="OpenAI, Gemini, Claude or OpenRouter. The Assistant settings open when you finish, where the key is stored safely." />
    </div>
  );
}

function Shortcuts({ s, update }: StepProps) {
  const { notices } = useNotices();
  const taken = notices.filter((n) => n.id.startsWith('shortcut'));
  return (
    <>
      <Item icon={<IslandIcon />} title="Open the island" hint="Or just point at it."><HotkeyInput testId="wl-key-island" value={s.island.hotkey} onChange={(v) => void update({ island: { hotkey: v } })} /></Item>
      <Item icon={<SearchIcon />} title="Search everything" hint="Apps, files, settings, calculations, the web."><HotkeyInput testId="wl-key-launcher" value={s.launcher.hotkey} onChange={(v) => void update({ launcher: { hotkey: v } })} /></Item>
      <Item icon={<LensIcon />} title="Look at something with Lens" hint="Copy text from the screen, scan a code, translate, ask."><HotkeyInput testId="wl-key-lens" value={s.lens.hotkey} onChange={(v) => void update({ lens: { hotkey: v } })} /></Item>
      <Item icon={<CameraIcon />} title="Take a screenshot" hint="Choose an area, then mark it up, copy or save it."><HotkeyInput testId="wl-key-screenshot" value={s.screenshot.hotkey} onChange={(v) => void update({ screenshot: { hotkey: v } })} /></Item>
      {taken.map((n) => <p key={n.id} className="wl-problem" role="alert" data-testid="wl-problem">{n.text}</p>)}
    </>
  );
}

const STEPS = [
  { title: 'Meet your island', text: 'It lives at the top of your screen, shows what is playing, what finished and what needs you, and opens when you point at it.' },
  { title: 'Make it yours', text: 'The island at the top of your screen changes as you choose.' },
  { title: 'What should it show?', text: 'Each of these can be changed later in Settings.' },
  { title: 'An assistant, if you want one', text: 'It answers questions on the island, in search and in Lens.' },
  { title: 'Four keys to remember', text: 'They work in every app. Click one to change it.' },
];

export function WelcomeApp() {
  const backend = useBackend();
  const { settings, update } = useSettings();
  const theme = useResolvedTheme(settings?.appearance.theme);
  const [step, setStep] = useState(0);
  const [choice, setChoice] = useState<Choice>('none');
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.dataset.motion = settings?.appearance.motion ?? 'normal';
  }, [theme, settings?.appearance.motion]);
  useWindowMaterial(settings?.appearance.windowMaterial, theme);
  // A new step is announced, and the keyboard starts at its top.
  const moved = useRef(false);
  useEffect(() => {
    if (moved.current) heading.current?.focus();
  }, [step]);
  if (!settings) return null;

  const last = step === STEPS.length - 1;
  const to = (n: number) => {
    moved.current = true;
    setStep(n);
  };
  const finish = () => void backend.welcomeDone(choice === 'key' ? 'assistant' : null);
  const props = { s: settings, update };
  return (
    <main className="wl" data-testid="welcome" data-step={step}>
      <div className="wl-body" key={step}>
        {step === 0 && <Scene />}
        <h1 ref={heading} tabIndex={-1}>{STEPS[step].title}</h1>
        <p className="wl-lead">{STEPS[step].text}</p>
        {step === 1 && <Look {...props} />}
        {step === 2 && <Features {...props} />}
        {step === 3 && <Assistant {...props} choice={choice} choose={setChoice} />}
        {step === 4 && <Shortcuts {...props} />}
      </div>
      <footer>
        {step === 0
          ? <button type="button" className="btn quiet" data-testid="wl-skip" onClick={() => void backend.welcomeDone(null)}>Skip</button>
          : <button type="button" className="btn quiet" data-testid="wl-back" onClick={() => to(step - 1)}>Back</button>}
        <ol className="wl-dots" aria-label={`Step ${step + 1} of ${STEPS.length}`}>{STEPS.map((x, i) => <li key={x.title} data-on={i === step} />)}</ol>
        <button type="button" className="btn primary" data-testid="wl-next" onClick={() => (last ? finish() : to(step + 1))}>
          {last ? (choice === 'key' ? 'Finish and add my key' : 'Start using VEX') : step === 0 ? 'Set it up' : 'Next'}
        </button>
      </footer>
    </main>
  );
}
