/**
 * TEST HARNESS — NOT PART OF THE SHIPPED APP.
 *
 * Browser stand-in for VEX Connect's native side. The real pairing, trust and session rules live in Rust
 * (`vex-link`, `vex_core::connect`, `src-tauri/src/connect`, unit- and loopback-tested there). This keeps just enough
 * behaviour for the UI tests, and lets a test play the phone: scan the code, answer the comparison, connect, disconnect.
 */
import type { ConnectDevice, ConnectPairing, ConnectStatus, ConnectTransfer, Settings } from '../shared/types';
import type { Backend, Unsub } from './backend';

export interface ConnectHarness {
  /** The phone scans the QR code and the 6-digit code appears on the PC. */
  phoneScans(name: string): void;
  /** The phone user answers the 6-digit comparison. */
  phoneAnswers(accept: boolean): void;
  /** Let the code run out. */
  expireCode(): void;
  /** Pretend a paired phone connected or dropped. */
  setConnected(id: string, on: boolean): void;
  /** Make the next action fail with this message. */
  failNext(message: string | null): void;
  setError(message: string | null): void;
  /** The phone offers files to the PC (they wait for the user's answer). Returns the transfer key. */
  phoneOffers(deviceId: string, files: { name: string; size: number }[]): string;
  /** This PC starts sending files to a connected phone (it waits for the phone to accept). Returns the transfer key. */
  pcSends(deviceId: string, files: { name: string; size: number }[]): string;
  /** Move an active transfer forward by this many bytes (spread over its files in order). */
  advance(key: string, bytes: number, speedBps?: number): void;
  /** Finish, fail or cancel a transfer from the phone's side. */
  finish(key: string, state: 'done' | 'failed' | 'cancelled' | 'declined', reason?: string): void;
  /** What the native folder dialog will return next (null = closed without choosing). */
  setNextFolder(dir: string | null): void;
  /** Add a paired phone without going through pairing. Returns its id. */
  seedDevice(name?: string, connected?: boolean): string;
  /** How many times the island asked for its transfer list (to check that bursts of progress are coalesced). */
  readonly islandFetches: number;
  readonly transfers: ConnectTransfer[];
  readonly devices: ConnectDevice[];
  readonly calls: string[];
  reset(): void;
}

const SAS = '482 913';

export function createTestConnect(getSettings: () => Settings) {
  let devices: ConnectDevice[] = [];
  let pairing: ConnectPairing | null = null;
  let mine: boolean | null = null;
  let theirs: boolean | null = null;
  let fail: string | null = null;
  let error: string | null = null;
  let counter = 0;
  let transfers: ConnectTransfer[] = [];
  let nextId = 0;
  let nextFolder: string | null = 'D:\\Received';
  let downloadDir = 'C:\\Users\\test\\Downloads\\VEX Connect';
  const calls: string[] = [];
  let islandFetches = 0;
  const subs = new Set<() => void>();
  const changed = () => subs.forEach((cb) => cb());
  const check = () => {
    if (fail) {
      const m = fail;
      fail = null;
      throw new Error(m);
    }
  };

  const settle = () => {
    if (!pairing || pairing.state === 'paired') return;
    if (mine === false || theirs === false) {
      pairing = { ...pairing, state: 'declined', sas: null, message: 'Pairing was declined.' };
    } else if (mine && theirs) {
      const name = pairing.peerName ?? 'Phone';
      const unique = devices.some((d) => d.name === name) ? `${name} (2)` : name;
      counter++;
      devices = [...devices, { id: `dev${counter}`, name: unique, fingerprint: `a1b2-c3d4-e5f6-${String(counter).padStart(4, '0')}`, addedMs: Date.now(), lastSeenMs: Date.now(), connected: false }];
      pairing = { ...pairing, state: 'paired', sas: null, peerName: unique };
    } else if (mine) {
      pairing = { ...pairing, state: 'waitingPeer' };
    }
  };

  const total = (t: ConnectTransfer) => t.files.reduce((n, f) => n + f.size, 0);
  const spread = (t: ConnectTransfer, bytes: number): ConnectTransfer => {
    let left = bytes;
    const files = t.files.map((f) => {
      if (f.state === 'done' || left <= 0) return f;
      const take = Math.min(left, f.size - f.done);
      left -= take;
      const done = f.done + take;
      return { ...f, done, state: (done >= f.size ? 'done' : 'active') as ConnectTransfer['files'][number]['state'] };
    });
    const doneBytes = files.reduce((n, f) => n + f.done, 0);
    return { ...t, files, doneBytes };
  };
  const put = (key: string, f: (t: ConnectTransfer) => ConnectTransfer) => {
    transfers = transfers.map((t) => (t.key === key ? f(t) : t));
    changed();
  };
  const startSend = (deviceId: string, files: { name: string; size: number }[]) => {
    const d = devices.find((x) => x.id === deviceId);
    if (!d) throw new Error('That phone is not paired.');
    if (!d.connected) throw new Error('This phone is not connected. Open VEX Connect on the phone and try again.');
    if (transfers.filter((t) => t.deviceId === deviceId && !['done', 'failed', 'cancelled', 'declined'].includes(t.state)).length >= 3)
      throw new Error('Three transfers are already running with this phone. Wait for one to finish.');
    nextId += 2;
    const key = `${deviceId}:${nextId}`;
    transfers = [
      {
        key, deviceId, deviceName: d.name, direction: 'send', state: 'waiting',
        files: files.map((f) => ({ name: f.name, size: f.size, done: 0, state: 'waiting' as const })),
        totalBytes: files.reduce((n, f) => n + f.size, 0), doneBytes: 0, speedBps: 0, etaSecs: null, reason: null,
        startedMs: Date.now(), finishedMs: null, canRetry: false, folder: null,
      },
      ...transfers,
    ];
    changed();
    return key;
  };

  const api: Pick<Backend, 'connectOpen' | 'connectStatus' | 'connectBeginPairing' | 'connectCancelPairing' | 'connectConfirmPairing' | 'connectRenameDevice' | 'connectDisconnectDevice' | 'connectRevokeDevice' | 'connectPickAndSend' | 'connectChooseDownloadDir' | 'connectTransferAction' | 'connectRetryTransfer' | 'connectClearTransfers' | 'connectIslandTransfers' | 'connectOpenFolder' | 'onConnectChanged'> = {
    async connectOpen() {
      calls.push('open');
    },
    async connectStatus(): Promise<ConnectStatus> {
      const c = getSettings().connect;
      return { enabled: c.enabled, listening: c.enabled && !error, port: c.port, name: c.deviceName || 'TEST-PC', error: c.enabled ? error : null, addresses: ['192.168.1.20'], pairing, devices, downloadDir: c.downloadDir || downloadDir, transfers };
    },
    async connectBeginPairing() {
      calls.push('begin');
      check();
      if (!getSettings().connect.enabled) throw new Error('Turn VEX Connect on first.');
      mine = theirs = null;
      pairing = {
        state: 'waiting',
        qrSvg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" data-testid="qr-svg"><rect width="10" height="10" fill="#fff"/><rect x="1" y="1" width="3" height="3"/></svg>',
        codeText: 'vexlink:TESTCODE',
        expiresMs: Date.now() + 120_000,
        sas: null,
        peerName: null,
        message: null,
      };
      changed();
    },
    async connectCancelPairing() {
      calls.push('cancel');
      pairing = null;
      changed();
    },
    async connectConfirmPairing(accept) {
      calls.push(`confirm:${accept}`);
      check();
      if (!pairing || pairing.state !== 'confirm') throw new Error('There is nothing to confirm.');
      mine = accept;
      settle();
      changed();
    },
    async connectRenameDevice(id, name) {
      calls.push(`rename:${id}:${name}`);
      check();
      const n = name.trim();
      if (!n) throw new Error('That name or device is not valid.');
      if (!devices.some((d) => d.id === id)) throw new Error('That name or device is not valid.');
      devices = devices.map((d) => (d.id === id ? { ...d, name: devices.some((o) => o.id !== id && o.name.toLowerCase() === n.toLowerCase()) ? `${n} (2)` : n } : d));
      changed();
    },
    async connectDisconnectDevice(id) {
      calls.push(`disconnect:${id}`);
      devices = devices.map((d) => (d.id === id ? { ...d, connected: false } : d));
      changed();
    },
    async connectRevokeDevice(id) {
      calls.push(`revoke:${id}`);
      check();
      if (!devices.some((d) => d.id === id)) throw new Error('That device is not paired.');
      devices = devices.filter((d) => d.id !== id);
      changed();
    },
    async connectPickAndSend(deviceId) {
      calls.push(`pick:${deviceId}`);
      check();
      startSend(deviceId, [{ name: 'holiday.jpg', size: 2_400_000 }, { name: 'notes.txt', size: 1_200 }]);
    },
    async connectChooseDownloadDir() {
      calls.push('chooseFolder');
      return nextFolder;
    },
    async connectTransferAction(key, action) {
      calls.push(`${action}:${key}`);
      check();
      const t = transfers.find((x) => x.key === key);
      if (!t) throw new Error('That transfer no longer exists.');
      if (action === 'accept') {
        if (t.state !== 'offered') throw new Error('That transfer is no longer waiting for you.');
        put(key, (x) => ({ ...x, state: 'active', folder: getSettings().connect.downloadDir || downloadDir }));
      } else if (action === 'decline') {
        put(key, (x) => ({ ...x, state: 'declined', finishedMs: Date.now() }));
      } else {
        put(key, (x) => ({ ...x, state: 'cancelled', finishedMs: Date.now(), speedBps: 0, etaSecs: null, canRetry: x.direction === 'send' }));
      }
    },
    async connectRetryTransfer(key) {
      calls.push(`retry:${key}`);
      check();
      const t = transfers.find((x) => x.key === key);
      if (!t || !t.canRetry) throw new Error('That transfer cannot be retried.');
      startSend(t.deviceId, t.files.map((f) => ({ name: f.name, size: f.size })));
    },
    async connectClearTransfers() {
      calls.push('clear');
      transfers = transfers.filter((t) => ['offered', 'waiting', 'active'].includes(t.state));
      changed();
    },
    async connectIslandTransfers() {
      islandFetches++;
      // Same rule as the native side: everything unfinished plus the three most recent results; nothing while Connect is off.
      if (!getSettings().connect.enabled) return [];
      const open = transfers.filter((t) => ['offered', 'waiting', 'active'].includes(t.state));
      const done = transfers.filter((t) => !['offered', 'waiting', 'active'].includes(t.state)).sort((a, b) => (b.finishedMs ?? 0) - (a.finishedMs ?? 0)).slice(0, 3);
      return [...open, ...done].map((t) => ({ ...t, files: t.files.map((f) => ({ ...f })) }));
    },
    async connectOpenFolder(key) {
      calls.push(`open:${key}`);
      check();
      if (!transfers.find((x) => x.key === key)?.folder) throw new Error('That folder is not known.');
    },
    async onConnectChanged(cb): Promise<Unsub> {
      subs.add(cb);
      return () => void subs.delete(cb);
    },
  };

  const harness: ConnectHarness = {
    phoneScans(name) {
      if (!pairing || pairing.state !== 'waiting') throw new Error('no code is showing');
      pairing = { ...pairing, state: 'confirm', qrSvg: '', codeText: '', sas: SAS, peerName: name };
      changed();
    },
    phoneAnswers(accept) {
      theirs = accept;
      settle();
      changed();
    },
    expireCode() {
      if (pairing?.state === 'waiting') pairing = { ...pairing, state: 'expired', qrSvg: '', codeText: '', message: 'This code has expired.' };
      changed();
    },
    setConnected(id, on) {
      devices = devices.map((d) => (d.id === id ? { ...d, connected: on, lastSeenMs: Date.now() } : d));
      changed();
    },
    phoneOffers(deviceId, files) {
      const d = devices.find((x) => x.id === deviceId);
      if (!d) throw new Error('no such phone');
      nextId += 2;
      const key = `${deviceId}:${nextId - 1}`;
      transfers = [
        {
          key, deviceId, deviceName: d.name, direction: 'receive', state: 'offered',
          files: files.map((f) => ({ name: f.name, size: f.size, done: 0, state: 'waiting' as const })),
          totalBytes: files.reduce((n, f) => n + f.size, 0), doneBytes: 0, speedBps: 0, etaSecs: null, reason: null,
          startedMs: Date.now(), finishedMs: null, canRetry: false, folder: null,
        },
        ...transfers,
      ];
      changed();
      return key;
    },
    pcSends(deviceId, files) {
      return startSend(deviceId, files);
    },
    advance(key, bytes, speedBps = 1_000_000) {
      put(key, (t) => {
        const n = spread(t.state === 'waiting' ? { ...t, state: 'active' } : t, bytes);
        const left = total(n) - n.doneBytes;
        return { ...n, speedBps, etaSecs: speedBps > 0 ? Math.ceil(left / speedBps) : null };
      });
    },
    finish(key, state, reason) {
      put(key, (t) => {
        const files = state === 'done' ? t.files.map((f) => ({ ...f, done: f.size, state: 'done' as const })) : t.files;
        return {
          ...t, state, files, doneBytes: files.reduce((n, f) => n + f.done, 0), speedBps: 0, etaSecs: null,
          reason: reason ?? null, finishedMs: Date.now(),
          canRetry: t.direction === 'send' && (state === 'failed' || state === 'cancelled'),
          folder: t.direction === 'receive' && state === 'done' ? (getSettings().connect.downloadDir || downloadDir) : t.folder,
        };
      });
    },
    setNextFolder(d) {
      nextFolder = d;
    },
    seedDevice(name = 'Nord', connected = true) {
      counter++;
      const id = `dev${counter}`;
      devices = [...devices, { id, name, fingerprint: `a1b2-c3d4-e5f6-${String(counter).padStart(4, '0')}`, addedMs: Date.now(), lastSeenMs: Date.now(), connected }];
      changed();
      return id;
    },
    get islandFetches() {
      return islandFetches;
    },
    get transfers() {
      return transfers;
    },
    failNext(m) {
      fail = m;
    },
    setError(m) {
      error = m;
      changed();
    },
    get devices() {
      return devices;
    },
    get calls() {
      return calls;
    },
    reset() {
      devices = [];
      transfers = [];
      nextId = 0;
      nextFolder = 'D:\\Received';
      pairing = null;
      mine = theirs = fail = error = null;
      calls.length = 0;
      islandFetches = 0;
      changed();
    },
  };
  return { api, harness };
}
