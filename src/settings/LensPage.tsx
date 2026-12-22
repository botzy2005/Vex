import { useEffect, useState, type ReactNode } from 'react';
import { useBackend } from '../backend/hooks';
import { languagesWith } from '../lens/model';
import type { LensInfo, Settings, SettingsPatch } from '../shared/types';
import { CommitText, HotkeyInput, Row, Select, Toggle } from './controls';

const DEFAULT_HOTKEY = 'Alt+L';
const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function LensPage({ s, update }: { s: Settings; update(p: SettingsPatch): Promise<void> }) {
  const backend = useBackend();
  const l = s.lens;
  const set = (p: Partial<Settings['lens']>) => update({ lens: p });
  const [info, setInfo] = useState<LensInfo | null>(null);
  const [keyChanges, setKeyChanges] = useState(0);
  const [startError, setStartError] = useState<string | null>(null);
  useEffect(() => {
    let dead = false;
    backend.lensInfo().then((i) => !dead && setInfo(i), () => !dead && setInfo(null));
    return () => {
      dead = true;
    };
  }, [backend, s.ai, s.lens, keyChanges]);
  const clash = !!l.hotkey && [s.island.hotkey, s.screenshot.hotkey, s.launcher.hotkey].some((h) => h.toLowerCase() === l.hotkey.toLowerCase());

  return (
    <section>
      <p className="section-note" data-testid="lens-privacy">
        Lens looks at the screen only when you ask it to, and only at the area you select. Text and QR codes are read on this PC. The picture is never saved unless you keep it, and it is forgotten when the Lens window closes.
      </p>
      <Row label="Lens" hint="Select a part of the screen to copy its text, open a QR code, translate it, or ask what it is.">
        <Toggle label="Lens" testId="lens-enabled" checked={l.enabled} onChange={(v) => set({ enabled: v })} />
      </Row>
      {l.enabled && (
        <>
          <h3>What it can do</h3>
          <Row label="Copy text, open links, read QR codes" hint="Needs no key and no internet. Everything stays on this PC.">
            <State ok>Ready</State>
          </Row>
          <Row label="Identify, explain, summarise, translate, answer questions" hint={<span data-testid="lens-ai-state">{aiState(info)}</span>}>
            {info?.problem ? <button type="button" className="btn" data-testid="lens-setup-ai" onClick={() => void backend.openSettingsPage('assistant')}>Set up</button> : <State ok={!!info}>{info ? 'Ready' : '…'}</State>}
          </Row>
          <Row label="Find the same picture on the web" hint="Needs your own Google Cloud Vision key, set up below.">
            <State ok={!!info?.web} testId="lens-web-state">{info?.web ? 'Ready' : l.webMatches ? 'Key missing' : 'Off'}</State>
          </Row>
          <Row label="Search Google Images" hint="Needs no key. Google offers no way to send it a picture, so VEX copies the picture, opens the page and you paste it there.">
            <State ok>Ready</State>
          </Row>

          <h3>Using it</h3>
          <Row label="Shortcut" hint="Works in any app. Needs Ctrl, Alt or Win.">
            <span style={{ display: 'inline-flex', gap: 6 }}>
              <button className="reset" style={{ margin: 0 }} data-testid="lens-try" onClick={() => void backend.lensStart().then(() => setStartError(null), (e) => setStartError(errText(e)))}>Try it</button>
              {l.hotkey ? <HotkeyInput testId="lens-hotkey" value={l.hotkey} onChange={(v) => set({ hotkey: v })} /> : <span className="ed-dim" data-testid="lens-hotkey-off">Off</span>}
              {l.hotkey
                ? <button className="reset" style={{ margin: 0 }} data-testid="lens-hotkey-clear" onClick={() => void set({ hotkey: '' })}>Turn off</button>
                : <button className="reset" style={{ margin: 0 }} data-testid="lens-hotkey-default" onClick={() => void set({ hotkey: DEFAULT_HOTKEY })}>Set {DEFAULT_HOTKEY}</button>}
            </span>
          </Row>
          {startError && <div className="warning" role="alert">{startError}</div>}
          {clash && <div className="warning" role="alert" data-testid="lens-hotkey-clash">Another VEX shortcut is the same, so only one of them will work. Pick a different one.</div>}
          <Row label="Translate to" hint="You can also change this in the Lens window.">
            <Select<string> label="Translate to" testId="lens-language" value={l.translateTo} options={languagesWith(l.translateTo).map((x) => ({ value: x, label: x }))} onChange={(v) => set({ translateTo: v })} />
          </Row>

          <h3>Understanding pictures</h3>
          <Row label="Send to an online AI provider without asking" hint="Off: Lens asks for each picture before it goes to a provider that is not on this PC. A local Ollama never needs this.">
            <Toggle label="Send to an online AI provider without asking" testId="lens-cloud" checked={l.cloud} onChange={(v) => set({ cloud: v })} />
          </Row>
          <Row label="Model for Lens" hint="A model of the assistant's provider that can look at pictures. Empty uses the assistant's own model.">
            <CommitText label="Model for Lens" testId="lens-model" value={l.model} placeholder="Same as the assistant" width={220} onCommit={(v) => set({ model: v })} />
          </Row>

          <h3>Finding pictures on the web</h3>
          <Row label="Find on the web" hint="Adds a button that shows pages with the same picture and what Google thinks it is. The picture goes to Google each time you press it. Needs your own Google Cloud key; Google may charge for its use.">
            <Toggle label="Find on the web" testId="lens-web-on" checked={l.webMatches} onChange={(v) => set({ webMatches: v })} />
          </Row>
          {l.webMatches && <VisionKey onChange={() => setKeyChanges((n) => n + 1)} />}
        </>
      )}
    </section>
  );
}

function aiState(i: LensInfo | null): string {
  if (!i) return 'Checking the assistant…';
  if (i.problem) return `${i.problem} A model in Ollama on this PC is free and needs no key; OpenAI, Gemini, OpenRouter and Claude need your own API key.`;
  return `Questions go to ${i.model} ${i.local ? 'on this PC' : `through ${i.provider}`}. ${i.sees ? '' : 'This model cannot look at pictures, so it only gets the text. Choose one that can to identify things.'}`.trim();
}

function State({ ok, testId, children }: { ok: boolean; testId?: string; children: ReactNode }) {
  return <span className="row-state" data-ok={ok} data-testid={testId}>{children}</span>;
}

function VisionKey({ onChange }: { onChange(): void }) {
  const backend = useBackend();
  const [saved, setSaved] = useState(false);
  const [input, setInput] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [check, setCheck] = useState<'busy' | 'ok' | null>(null);
  useEffect(() => void backend.lensKeyStatus().then(setSaved, (e) => setError(errText(e))), [backend]);
  const run = async (f: () => Promise<void>, now: boolean) => {
    setError(null);
    setCheck(null);
    try {
      await f();
      setSaved(now);
      setInput('');
      onChange();
    } catch (e) {
      setError(errText(e));
    }
  };
  const test = async () => {
    setError(null);
    setCheck('busy');
    try {
      await backend.lensCheckKey();
      setCheck('ok');
    } catch (e) {
      setCheck(null);
      setError(errText(e));
    }
  };
  return (
    <Row label="Google Cloud Vision key" hint="In the Google Cloud console, create a project, turn on the Cloud Vision API and make an API key. Stored in Windows Credential Manager, never in VEX's settings file.">
      <div className="key-control">
        <div className="key-state" data-testid="lens-key-state" data-saved={saved}>{saved ? '● Key saved' : '○ No key saved'}</div>
        <div className="key-row">
          <input type="password" autoComplete="off" spellCheck={false} aria-label="Google Cloud Vision key" data-testid="lens-key" placeholder={saved ? 'Paste a new key to replace it' : 'Paste your key'} value={input} onChange={(e) => setInput(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && input.trim() && void run(() => backend.lensSetKey(input), true)} />
          <button type="button" className="btn" disabled={!input.trim()} data-testid="lens-key-save" onClick={() => void run(() => backend.lensSetKey(input), true)}>Save key</button>
          <button type="button" className="btn" disabled={!saved || check === 'busy'} data-testid="lens-key-check" title="Asks Google whether the key works. No picture is sent." onClick={() => void test()}>{check === 'busy' ? 'Checking…' : 'Check'}</button>
          <button type="button" className="btn danger" disabled={!saved} data-testid="lens-key-clear" onClick={() => void run(() => backend.lensClearKey(), false)}>Clear</button>
        </div>
        {check === 'ok' && <div className="status-line" data-ok="true" role="status" data-testid="lens-key-ok">Google accepts this key.</div>}
        {error && <div className="status-line bad" role="alert" data-testid="lens-key-error">{error}</div>}
      </div>
    </Row>
  );
}
