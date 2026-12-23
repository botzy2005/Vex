/**
 * TEST HARNESS — NOT PART OF THE SHIPPED APP.
 *
 * Browser stand-in for VEX Lens. Reading text and QR codes, prompts and the rules about what may be sent live in Rust
 * (`vex_core::lens`, `src-tauri/src/lens.rs`); this returns what a test sets up and records what the page asked for.
 */
import type { AiEvent, LensAsked, LensFound, LensInfo, LensTask, LensView, LensWebMatches, LensWord, Settings } from '../shared/types';
import type { Backend, Unsub } from './backend';

export interface LensHarness {
  /** Show another picture, as a new selection does. */
  show(p: { found?: Partial<LensFound>; image?: string | null; width?: number; height?: number }): void;
  setInfo(i: Partial<LensInfo>): void;
  setScript(s: { chunks?: string[]; error?: string; delayMs?: number }): void;
  /** Hold text recognition back until called with false. */
  holdReading(on: boolean): void;
  setWeb(m: LensWebMatches | string): void;
  readonly asks: Array<{ task: LensTask; once: boolean }>;
  readonly calls: Array<{ do: string; arg?: string | number }>;
  setKey(k: string | null): void;
  emitAssistantOpen(id: string): void;
}

/** Something to look at when a page is opened by hand: a note with a heading, drawn here so no picture is shipped. */
function sample(): { image: string; words: LensWord[] } {
  const c = document.createElement('canvas');
  c.width = 640;
  c.height = 300;
  const g = c.getContext('2d')!;
  g.fillStyle = '#f3efe6';
  g.fillRect(0, 0, 640, 300);
  g.fillStyle = '#26231d';
  const words: LensWord[] = [];
  SAMPLE.text.split('\n').forEach((text, line) => {
    const size = line ? 20 : 34;
    const y = line ? 94 + line * 36 : 80;
    g.font = `${line ? '' : '600 '}${size}px Georgia, serif`;
    g.fillText(text, 40, y);
    let x = 40;
    for (const w of text.split(' ')) {
      const wide = g.measureText(w).width;
      words.push({ text: w, line, glued: false, x: x / 640, y: (y - size * 0.85) / 300, w: wide / 640, h: (size * 1.1) / 300 });
      x += g.measureText(`${w} `).width;
    }
  });
  return { image: c.toDataURL('image/png'), words };
}

const SAMPLE: LensFound = {
  text: 'Bahnhof Museum\nGeöffnet Dienstag bis Sonntag, 10 bis 18 Uhr.\nFührungen beginnen jede Stunde am Eingang.\nKarten: www.bahnhof-museum.example.de',
  textProblem: null,
  words: [],
  codes: [],
  links: ['https://www.bahnhof-museum.example.de'],
};

export function createTestLens(getSettings: () => Settings): { api: Partial<Backend>; harness: LensHarness } {
  let picture: { id: number; image: string | null; width: number; height: number } | null = { id: 1, image: null, width: 640, height: 300 };
  let found = { ...SAMPLE, words: sample().words };
  let part = false;
  let base: Omit<LensInfo, 'allowed' | 'web'> = { provider: 'Ollama', model: 'llama3.2-vision', problem: null, local: true, sees: true };
  let script: { chunks?: string[]; error?: string; delayMs?: number } = { chunks: ['A sign for the ', '**Bahnhof Museum**, ', 'open Tuesday to Sunday.', '\nSEARCH: Bahnhof Museum opening hours'] };
  let web: LensWebMatches | string = { guess: null, about: [], pages: [] };
  let key: string | null = null;
  let held: Array<() => void> | null = null;
  let next = 1;
  let stopped = false;
  let turns = 0;
  const asks: LensHarness['asks'] = [];
  const calls: LensHarness['calls'] = [];
  const newSubs = new Set<() => void>();
  const aiSubs = new Set<(e: AiEvent) => void>();
  const openSubs = new Set<(id: string) => void>();
  const sub = <T>(set: Set<T>, cb: T): Promise<Unsub> => {
    set.add(cb);
    return Promise.resolve(() => void set.delete(cb));
  };
  const log = (name: string, arg?: string | number) => void calls.push(arg === undefined ? { do: name } : { do: name, arg });
  const need = () => {
    if (!picture) throw new Error('There is nothing to look at any more. Press the shortcut again.');
    return picture;
  };
  const info = (): LensInfo => {
    const s = getSettings().lens;
    return { ...base, model: s.model || base.model, allowed: base.local || s.cloud, web: s.webMatches && !!key };
  };

  /** Start the scripted answer; returns the number of the request. */
  const answer = (): number => {
    stopped = false;
    const requestId = next++;
    const emit = (e: Partial<AiEvent> & Pick<AiEvent, 'kind'>) => aiSubs.forEach((cb) => cb({ requestId, conversationId: 'lens', ...e }));
    const s = script;
    void (async () => {
      for (const text of s.chunks ?? []) {
        await new Promise((r) => setTimeout(r, s.delayMs ?? 20));
        if (stopped) return emit({ kind: 'cancelled' });
        emit({ kind: 'delta', text });
      }
      await new Promise((r) => setTimeout(r, s.delayMs ?? 20));
      if (stopped) emit({ kind: 'cancelled' });
      else if (s.error) emit({ kind: 'error', message: s.error, errorKind: 'provider' });
      else emit({ kind: 'done' });
    })();
    return requestId;
  };

  const api: Partial<Backend> = {
    async lensStart() {
      if (!getSettings().lens.enabled) throw new Error('Lens is switched off in Settings > Lens.');
      log('start');
    },
    lensOpenShot: async (id) => log('openShot', id),
    async lensView(): Promise<LensView> {
      const p = need();
      return { id: p.id, image: p.image ?? sample().image, part, width: p.width, height: p.height };
    },
    async lensRead() {
      const mine = found;
      if (held) await new Promise<void>((r) => held!.push(r));
      return mine;
    },
    async lensFocus(area) {
      log('focus', [area.x, area.y, area.w, area.h].map((v) => v.toFixed(2)).join(' '));
      part = true;
      turns = 0;
      newSubs.forEach((cb) => cb());
    },
    async lensWhole() {
      if (!part) throw new Error('This is all that was selected.');
      log('whole');
      part = false;
      newSubs.forEach((cb) => cb());
    },
    lensNote: async (text) => log('note', text),
    async lensAgain(once) {
      if (!turns) throw new Error('Ask something first.');
      if (!info().allowed && !once) throw new Error('VEX has not been allowed to send this.');
      log('again');
      return answer();
    },
    lensInfo: async () => info(),
    async lensAsk(task, once): Promise<LensAsked> {
      const i = info();
      if (!i.allowed && !once) throw new Error(`VEX has not been allowed to send this to ${i.provider}.`);
      if (i.problem) throw new Error(i.problem);
      asks.push({ task, once });
      turns++;
      const requestId = answer();
      const message = { identify: 'What is this?', explain: 'Explain this', summarize: 'Summarise this', translate: `Translate to ${task.type === 'translate' ? task.language : ''}`, ask: task.type === 'ask' ? task.question : '' }[task.type];
      const words = (task.type === 'translate' || task.type === 'summarize') && !!found.text;
      return { requestId, message, picture: i.sees && !words, cut: false };
    },
    async lensStop() {
      stopped = true;
    },
    async lensKeep() {
      if (!turns) throw new Error('Ask something first.');
      log('keep');
    },
    async lensWeb() {
      log('web');
      if (typeof web === 'string') throw new Error(web);
      return web;
    },
    async lensOpen(url) {
      const known = [...found.links, ...found.codes.flatMap((c) => (c.type === 'link' ? [c.url] : [])), ...(typeof web === 'string' ? [] : web.pages.map((p) => p.url))];
      if (!known.includes(url)) throw new Error('That link is not from this picture.');
      log('open', url);
    },
    lensSearch: async (text) => log('search', text),
    lensPictureSearch: async () => log('pictureSearch'),
    lensCopyPicture: async () => log('copyPicture'),
    lensSavePicture: async () => log('savePicture'),
    lensClose: async () => log('close'),
    lensKeyStatus: async () => !!key,
    async lensSetKey(k) {
      if (k.trim().length < 8) throw new Error('That does not look like an API key.');
      key = k.trim();
    },
    async lensClearKey() {
      key = null;
    },
    async lensCheckKey() {
      log('checkKey');
      if (typeof web === 'string') throw new Error(web);
    },
    onLensNew: (cb) => sub(newSubs, cb),
    onLensAi: (cb) => sub(aiSubs, cb),
    onAssistantOpen: (cb) => sub(openSubs, cb),
  };

  const harness: LensHarness = {
    show(p) {
      picture = p.image === null && p.width === 0 ? null : { id: next++, image: p.image ?? null, width: p.width ?? 640, height: p.height ?? 300 };
      found = { text: '', textProblem: null, words: [], codes: [], links: [], ...p.found };
      // a test that is about something else need not say where a code is
      found.codes = found.codes.map((c, i) => ({ ...c, area: c.area ?? { x: 0.1 + i * 0.4, y: 0.2, w: 0.25, h: 0.5 } }));
      part = false;
      turns = 0;
      newSubs.forEach((cb) => cb());
    },
    setInfo: (i) => void (base = { ...base, ...i }),
    setScript: (s) => void (script = s),
    holdReading(on) {
      const waiting = held;
      held = on ? [] : null;
      waiting?.forEach((r) => r());
    },
    setWeb: (m) => void (web = m),
    asks,
    calls,
    setKey: (k) => void (key = k),
    emitAssistantOpen: (id) => openSubs.forEach((cb) => cb(id)),
  };
  return { api, harness };
}
