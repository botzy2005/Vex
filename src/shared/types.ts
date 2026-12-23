// TypeScript mirror of the Rust settings schema (crates/vex-core/src/settings.rs).
// src/shared/defaults.json is verified against Rust's Settings::default() by a cargo test.

export type Theme = 'dark' | 'light' | 'system';
export type Shape = 'pill' | 'notch';
export type AccentSource = 'artwork' | 'custom';
export type LyricsStyle = 'letters' | 'line';
export type Motion = 'off' | 'subtle' | 'normal' | 'bouncy';
export type ImageFormat = 'png' | 'jpeg';
export type CaptureMode = 'region' | 'screen' | 'window';
export type ShotHistory = 'off' | 'session' | 'keep';
export type AiProvider = 'ollama' | 'openai' | 'gemini' | 'claude' | 'openrouter' | 'openai-compatible';

export interface Settings {
  version: number;
  appearance: {
    theme: Theme;
    shape: Shape;
    glassOpacity: number;
    cornerRadius: number;
    accentSource: AccentSource;
    customAccent: string;
    motion: Motion;
    sizeScale: number;
    /** Backdrop of the Settings, Hub and Connect windows: Mica on Windows 11, solid elsewhere. */
    windowMaterial: 'mica' | 'solid';
  };
  island: {
    monitorIndex: number;
    offsetX: number;
    marginTop: number;
    hoverToExpand: boolean;
    hoverDelayMs: number;
    collapseDelayMs: number;
    hotkey: string;
    visibility: 'always' | 'auto';
    autoHideDelayMs: number;
    volumeButton: boolean;
    volumeStep: number;
    showWidgetStatus: boolean;
  };
  music: {
    artwork: boolean;
    visualizer: boolean;
    lyricsEnabled: boolean;
    lyricsOnline: boolean;
    lyricsStyle: LyricsStyle;
    lyricsInCollapsed: boolean;
    lyricsFont: string;
    lyricsFontSize: number;
    lyricsAnimationSpeed: number;
    karaoke: boolean;
    lyricsOffsetMs: number;
  };
  ai: {
    provider: AiProvider;
    /** Chosen model per provider id; a provider with no entry has no model chosen. */
    models: Record<string, string>;
    systemPrompt: string;
    ollamaEndpoint: string;
    compatibleBaseUrl: string;
    contextOnRequest: boolean;
    ollamaThink: boolean;
    ollamaKeepAlive: string;
    ollamaNumCtx: number;
  };
  notifications: {
    enabled: boolean;
    showPreviews: boolean;
    grouping: boolean;
    historyLimit: number;
    /** Application ids whose notifications are ignored. */
    blockedApps: string[];
  };
  clipboard: {
    enabled: boolean;
    /** Keep the history but stop recording new copies. */
    paused: boolean;
    maxItems: number;
    images: boolean;
    /** Keep the history on disk across restarts (not encrypted). */
    persist: boolean;
    /** Skip things that look like passwords, API keys, card numbers or private keys. */
    skipSensitive: boolean;
    /** Offer AI actions on an entry; each sends that one entry to the assistant's provider when clicked. */
    ai: boolean;
  };
  screenshot: {
    format: ImageFormat;
    /** Folder for saved screenshots; empty means Pictures\\VEX Screenshots. */
    saveDir: string;
    /** Global shortcut that takes a screenshot (empty disables it). */
    hotkey: string;
    hotkeyMode: CaptureMode;
    sound: boolean;
    history: ShotHistory;
  };
  /** VEX Lens: look at a part of the screen. */
  lens: {
    enabled: boolean;
    /** Empty turns the shortcut off. */
    hotkey: string;
    /** Pictures may go to an AI provider that is not on this PC without asking each time. */
    cloud: boolean;
    /** Empty means the assistant's own model. */
    model: string;
    translateTo: string;
    /** "Find on the web" with the user's Google Cloud Vision key. */
    webMatches: boolean;
  };
  /** VEX Connect (phone pairing). Off by default. */
  connect: {
    enabled: boolean;
    /** Empty means this computer's name. */
    deviceName: string;
    port: number;
    /** Where received files are saved. Empty means Downloads\VEX Connect. */
    downloadDir: string;
    /** Show transfers on the island and its Transfers tab. */
    islandTransfers: boolean;
    /** A transfer starting or finishing brings back an island hidden by Auto-Hide. Off by default. */
    revealOnTransfer: boolean;
    /** Seconds a finished transfer's result stays on the collapsed island (2 to 30). */
    resultDelaySecs: number;
  };
  launcher: {
    enabled: boolean;
    /** Global shortcut that opens the launcher (empty disables it). */
    hotkey: string;
    apps: boolean;
    files: boolean;
    commands: boolean;
    web: boolean;
    webEngine: WebEngine;
    /** `https://…%s…`, used when `webEngine` is `custom`. */
    customEngine: string;
    windowsSettings: boolean;
    clipboard: boolean;
    preview: boolean;
    ai: boolean;
    /** 3..=12 rows. */
    maxResults: number;
    rememberRecents: boolean;
    /** Folders the file index covers; empty means the standard user folders. */
    fileFolders: string[];
  };
}

export type WebEngine = 'duckduckgo' | 'google' | 'bing' | 'brave' | 'startpage' | 'ecosia' | 'custom';

export type DeepPartial<T> = { [K in keyof T]?: T[K] extends object ? DeepPartial<T[K]> : T[K] };
/** RFC 7386 merge patch: `null` resets a field to its default. */
export type SettingsPatch = DeepPartial<Settings>;

export interface UpdateResult {
  settings: Settings;
}

/** A problem the user should hear about (a damaged file, a shortcut another app has, settings that cannot be saved). */
export interface Notice {
  id: string;
  text: string;
}

export type BackupPart = 'settings' | 'widgets' | 'routines' | 'launcher' | 'chats';

/** What a backup file that was opened and checked holds. */
export interface BackupContents {
  createdMs: number;
  parts: Array<{ part: BackupPart; detail: string; notes: string[] }>;
}

export interface MonitorInfo {
  index: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scale: number;
  primary: boolean;
}

// ---- media (implemented by the Windows backend in Milestone 2) ----

export type PlaybackStatus = 'playing' | 'paused' | 'stopped';

export interface MediaCapabilities {
  play: boolean;
  pause: boolean;
  next: boolean;
  previous: boolean;
  seek: boolean;
}

/** The developer playback-timing log (Settings > Developer). */
export interface TimingStatus {
  enabled: boolean;
  /** The CSV file being written, or the last one written. */
  path: string | null;
  /** Rows in the last log, once it is stopped. */
  rows: number | null;
}

export interface MediaSession {
  appId: string;
  title: string;
  artist: string;
  album?: string;
  /** data: or blob: URL for the artwork, if the player provides one. */
  artworkUrl?: string;
  durationMs: number | null;
  /** Playback position at `positionUpdatedAt`. */
  positionMs: number;
  /** Epoch milliseconds (Date.now()) when positionMs was sampled. */
  positionUpdatedAt: number;
  playbackRate: number;
  status: PlaybackStatus;
  capabilities: MediaCapabilities;
}

/** The Windows master volume as the island panel shows it. */
export interface VolumeState {
  available: boolean;
  /** 0-100, the OS level rounded to a whole percent. */
  percent: number;
  muted: boolean;
  device?: string | null;
  /** A short user-facing message (no device, or the last command failed). */
  error?: string | null;
}

/** "Start with Windows". `blocked`: registered, but switched off in Task Manager. */
export type StartupState = 'on' | 'off' | 'blocked' | 'unsupported';

export interface AppInfo {
  version: string;
  /** Folder that holds everything VEX saves on this PC. */
  dataDir: string;
}

/** One System Monitor reading (rates are None until two readings exist). */
export interface SysBattery {
  percent: number;
  charging: boolean;
  plugged: boolean;
  minutesLeft: number | null;
}
export interface SysSnapshot {
  available: boolean;
  cpuPercent: number | null;
  memPercent: number;
  memUsedBytes: number;
  memTotalBytes: number;
  downBps: number | null;
  upBps: number | null;
  battery: SysBattery | null;
  /** The busiest part of the graphics card; null when Windows has no such number. */
  gpuPercent: number | null;
  /** How much of the time the disks were working. */
  diskPercent: number | null;
  error?: string | null;
}

export type RoutineTrigger =
  | { type: 'time'; minute: number }
  | { type: 'appOpened' | 'appClosed'; exe: string }
  | { type: 'pluggedIn' | 'unplugged' | 'vexStarted' }
  | { type: 'batteryBelow'; percent: number };
export type RoutineStep =
  | { type: 'openApp'; id: string; name: string }
  | { type: 'openPath'; path: string }
  | { type: 'openLink'; url: string }
  | { type: 'timer'; minutes: number; label: string }
  | { type: 'volume'; percent: number }
  | { type: 'pauseMedia' | 'playMedia' }
  | { type: 'message'; text: string };
export interface Routine {
  /** Empty for one that has not been saved yet. */
  id: string;
  name: string;
  enabled: boolean;
  /** null: runs only when the user starts it. */
  trigger: RoutineTrigger | null;
  /** Monday first. */
  days: boolean[];
  /** Minutes after midnight in which it may start by itself; null: any time. */
  hours: { from: number; to: number } | null;
  steps: RoutineStep[];
}
export interface RoutineRun {
  name: string;
  atMs: number;
  automatic: boolean;
  done: number;
  problems: string[];
}
export interface RoutineBook {
  routines: Routine[];
  /** Newest first. */
  log: RoutineRun[];
}
export interface RoutineChoices {
  apps: Array<{ id: string; name: string; kind: string }>;
  /** File names of programs running now. */
  running: string[];
  loading: boolean;
}

/** All running processes of one program, added up. */
export interface RunningApp {
  exe: string;
  name: string;
  count: number;
  /** Share of the whole PC; null until two readings exist. */
  cpuPercent: number | null;
  memBytes: number;
  /** False for parts of Windows, other users' programs and VEX itself. */
  canEnd: boolean;
}

export interface MediaState {
  session: MediaSession | null;
}

export type TransportCommand =
  | { type: 'play' | 'pause' | 'toggle' | 'next' | 'previous' }
  | { type: 'seek'; positionMs: number };

// ---- assistant ----

export type AssistantState = 'idle' | 'listening' | 'thinking' | 'speaking' | 'error';

// ---- lyrics ----

export interface LyricWord {
  timeMs: number;
  text: string;
}

export interface LyricLine {
  timeMs: number;
  text: string;
  /** Present only when the source provides word-level timing (enhanced LRC). */
  words?: LyricWord[];
  /** When the last word ends, if the source marks it (a closing `<mm:ss.xx>` tag in enhanced LRC). */
  wordsEndMs?: number;
}

export interface LyricsDoc {
  lines: LyricLine[];
  source: string;
  /** The LRCLIB record the lyrics came from (diagnostics only). */
  recordId?: number;
}

export interface LyricsQuery {
  title: string;
  artist: string;
  album?: string;
  durationMs: number | null;
}

export interface LyricsFetchResult {
  /** Raw LRC text (parse with parseLrc). */
  synced: string | null;
  plain: string | null;
  instrumental: boolean;
  source: string;
  /** The LRCLIB record the lyrics came from (diagnostics only). */
  recordId?: number;
}

// ---- AI chat ----

export type ChatRole = 'user' | 'assistant';

export interface ChatMessage {
  role: ChatRole;
  content: string;
  tsMs: number;
  /** App context shared with this message (only when the user asked about it). */
  context?: string | null;
  contextLabel?: string | null;
  /** A reply that was stopped or cut off. */
  partial?: boolean;
}

export interface Conversation {
  id: string;
  title: string;
  createdMs: number;
  updatedMs: number;
  messages: ChatMessage[];
}

export interface ConversationSummary {
  id: string;
  title: string;
  updatedMs: number;
  messageCount: number;
}

export interface ContextPayload {
  label: string;
  text: string;
}

export interface SendResult {
  conversationId: string;
  requestId: number;
}

export type AiEventKind = 'delta' | 'thinking' | 'done' | 'error' | 'cancelled';

export interface AiEvent {
  requestId: number;
  conversationId: string;
  kind: AiEventKind;
  text?: string | null;
  message?: string | null;
  errorKind?: string | null;
  /** For 'thinking' events: how much hidden reasoning has arrived so far, in characters. */
  thinkingChars?: number | null;
}

export interface AiTestResult {
  ok: boolean;
  message: string;
  models: string[];
  /** Ollama only: the endpoint is on this PC. */
  local: boolean;
}

// ---- AI performance measurements (numbers only; never message text or keys)

/** What Ollama itself reports for a reply. */
export interface UsageStats {
  totalMs: number | null;
  /** Loading the model into memory (0 = it was already loaded). */
  loadMs: number | null;
  promptTokens: number | null;
  promptEvalMs: number | null;
  /** Includes hidden thinking tokens. */
  generatedTokens: number | null;
  generationMs: number | null;
  tokensPerSec: number | null;
  doneReason: string | null;
}

export interface RequestTiming {
  headersMs: number | null;
  firstThinkingMs: number | null;
  firstTokenMs: number | null;
  totalMs: number;
  thinkingChunks: number;
  textChunks: number;
  thinkingChars: number;
  textChars: number;
}

export interface RequestMetrics {
  seq: number;
  startedAtMs: number;
  provider: string;
  model: string;
  outcome: 'done' | 'cancelled' | 'error';
  errorKind: string | null;
  payloadBytes: number;
  messagesSent: number;
  contextChars: number;
  historyTrimmed: boolean;
  think: boolean | null;
  numCtx: number | null;
  keepAlive: string | null;
  prepareMs: number;
  timing: RequestTiming;
  usage: UsageStats | null;
}

export interface MetricsView {
  requests: RequestMetrics[];
  requestsSent: number;
}

export interface BenchRow {
  model: string;
  think: boolean;
  mode: 'preload' | 'direct' | 'vex';
  ok: boolean;
  error: string | null;
  wallMs: number;
  headersMs: number | null;
  firstThinkingMs: number | null;
  firstTokenMs: number | null;
  visibleChars: number;
  thinkingChars: number;
  payloadBytes: number;
  usage: UsageStats | null;
}

export type NotificationAccess =
  | { state: 'idle' }
  | { state: 'allowed' }
  | { state: 'denied' }
  | { state: 'unavailable'; reason: string };

export interface NotificationEntry {
  id: number;
  appId: string;
  appName: string;
  title: string;
  body: string;
  tsMs: number;
  unread: boolean;
}

export interface NotificationApp {
  id: string;
  name: string;
  icon: string | null;
  blocked: boolean;
}

export interface NotificationsView {
  access: NotificationAccess;
  /** Newest first. */
  entries: NotificationEntry[];
  apps: NotificationApp[];
  unread: number;
}

export interface ClipboardItem {
  id: number;
  tsMs: number;
  pinned: boolean;
  kind: 'text' | 'image';
  /** A short readable preview (text only; empty for images). */
  preview: string;
  chars: number;
  lines: number;
  width: number;
  height: number;
  bytes: number;
  /** `data:image/png;base64,…` thumbnail (images only). */
  thumb: string | null;
}

export interface ClipboardStatus {
  enabled: boolean;
  paused: boolean;
  /** True only while copies are actually being recorded. */
  recording: boolean;
  count: number;
  pinned: number;
  imageBytes: number;
  skippedSensitive: number;
  /** The latest thing worth telling the user. */
  note: string | null;
  persist: boolean;
}

export interface ShotView {
  id: number;
  tsMs: number;
  width: number;
  height: number;
  bytes: number;
  /** `data:image/png;base64,…` */
  thumb: string;
}

/** What a screenshot action works on: a capture VEX holds, or an image the editor produced (a PNG data URL). */
export type ShotSource = { id: number; data?: undefined } | { id?: undefined; data: string };

// ---- Quick Launcher

/** The text found in a picture. `words` is 0 when there was none (nothing was copied then). */
export interface RecognizedText {
  text: string;
  words: number;
}

export type ClipTransform =
  | 'jsonPretty' | 'jsonCompact' | 'markdownTable' | 'cleanLinks' | 'links' | 'emails' | 'cleanUp' | 'plainText' | 'oneLine'
  | 'bulletList' | 'codeBlock' | 'sortLines' | 'uniqueLines' | 'sentenceCase' | 'titleCase' | 'upper' | 'lower';

/** One form a copied text can be used in. `more`: the preview is only the beginning of the result. */
export interface ClipOffer {
  transform: ClipTransform;
  preview: string;
  more: boolean;
}

export type LauncherAiKind = 'ask' | 'explain' | 'summarize' | 'rewrite' | 'translate';
export type LauncherFolder = 'downloads' | 'documents' | 'desktop' | 'pictures' | 'videos' | 'music';

/** What a command row does. Mirrors vex_core::launcher::commands::Action. */
export type LauncherAction =
  | { type: 'calc'; expression: string; result: string }
  | { type: 'time' }
  | { type: 'date' }
  | { type: 'openFolder'; folder: LauncherFolder }
  | { type: 'openVexSettings' }
  | { type: 'openWindowsSettings' }
  | { type: 'webSearch'; query: string }
  | { type: 'siteSearch'; site: string; query: string }
  | { type: 'control'; what: LauncherControl }
  | { type: 'timer'; seconds: number; label: string }
  | { type: 'note'; text: string }
  | { type: 'ai'; kind: LauncherAiKind; text: string; language: string | null }
  | { type: 'fill'; text: string }
  | { type: 'invalid' };

export type LauncherTarget =
  | { type: 'app'; id: string }
  | { type: 'file'; path: string }
  | { type: 'command'; action: LauncherAction }
  | { type: 'routine'; id: string }
  | { type: 'clip'; id: number };

/** A VEX action, a system control or a settings page. Mirrors vex_core::launcher::catalog::Control. */
export type LauncherControl =
  | { do: 'screenshot'; mode: 'region' | 'screen' | 'window' }
  | { do: 'theme'; theme: 'dark' | 'light' | 'system' }
  | { do: 'openWidget'; widget: string }
  | { do: 'vexPage'; page: string }
  | { do: 'windowsPage'; id: string }
  | { do: 'volume'; percent: number }
  | { do: 'mute'; on: boolean }
  | { do: 'lens' | 'showIsland' | 'openHub' | 'openConnect' | 'playPause' | 'play' | 'pause' | 'nextTrack' | 'previousTrack' | 'lock' };

export type LauncherFilter = 'all' | 'apps' | 'files' | 'settings' | 'clipboard' | 'actions';
export type LauncherCategory = 'app' | 'file' | 'folder' | 'command' | 'web' | 'ai' | 'setting' | 'clip';
export type LauncherFileKind = 'folder' | 'document' | 'image' | 'video' | 'audio' | 'archive' | 'code' | 'other';

export interface LauncherRow {
  key: string;
  /** Group heading. */
  section: string;
  category: LauncherCategory;
  title: string;
  subtitle: string;
  target: LauncherTarget;
  available: boolean;
  reason: string | null;
  pinned: boolean;
  appKind: 'desktop' | 'store' | null;
  fileKind: LauncherFileKind | null;
}

export interface LauncherSearchResult {
  rows: LauncherRow[];
  /** First-time app discovery has not finished. */
  appsLoading: boolean;
  /** The file index has not been built yet. */
  filesLoading: boolean;
}

/** What is inside the selected row. */
export interface LauncherPreview {
  /** A data URL. */
  image: string | null;
  text: string | null;
  /** What is in a folder, folders first, and how much there is in all. */
  items: Array<{ name: string; file: boolean }>;
  count: number | null;
  path: string | null;
  bytes: number | null;
  /** Unix milliseconds. */
  modified: number | null;
}

export interface LauncherRunOutcome {
  message: string | null;
}

export interface LauncherPin {
  id: string;
  name: string;
  kind: 'desktop' | 'store';
}

export interface LauncherView {
  pins: LauncherPin[];
  recents: Array<LauncherPin & { at: number }>;
  history: string[];
  appsCount: number;
  appsUpdated: number | null;
  filesCount: number;
  filesUpdated: number | null;
  filesTruncated: boolean;
  filesUnreadable: number;
  refreshing: boolean;
}

export interface LauncherAiInfo {
  provider: string;
  model: string;
  ready: boolean;
  problem: string | null;
}

// ---------------------------------------------------------------- Widgets Hub

/** 1x1, 2x1, 1x2 and 2x2 cells. */
export type WidgetSize = 's' | 'm' | 't' | 'l';

/** One entry of `src/shared/widgets.json` (the same file Rust embeds). */
export interface WidgetDef {
  id: string;
  title: string;
  description: string;
  sizes: WidgetSize[];
  defaultSize: WidgetSize;
}

export interface HubPlaced {
  kind: string;
  size: WidgetSize;
  pinned: boolean;
}

/** The saved dashboard. Array order is display order; presence means visible. */
export interface HubLayout {
  version: number;
  widgets: HubPlaced[];
}

export type HubTimerState =
  | { state: 'idle' }
  /** `endsAt` is an absolute unix time in ms. */
  | { state: 'running'; endsAt: number }
  | { state: 'paused'; remainingMs: number }
  | { state: 'finished'; at: number };

export type HubTimer = { id: number; owner: string; label: string; durationMs: number } & HubTimerState;

export interface TimerFinished {
  id: number;
  owner: string;
  label: string;
  /** How long after its due time VEX noticed (large when the PC slept or VEX was closed). */
  lateMs: number;
}

/** A short line a widget may ask the island to show. Held in memory only. */
export interface HubStatus {
  label: string;
  detail?: string | null;
  /** 0 ambient .. 3 urgent. */
  priority: number;
}
export type HubStatusEntry = HubStatus & { kind: string };

/** VEX Connect, as the Connect window sees it. Holds no key material. */
export interface ConnectDevice {
  id: string;
  name: string;
  /** Short fingerprint (`a1b2-c3d4-e5f6-0718`) to compare with the phone. */
  fingerprint: string;
  addedMs: number;
  lastSeenMs: number | null;
  connected: boolean;
}

export type ConnectPairingState = 'waiting' | 'confirm' | 'waitingPeer' | 'paired' | 'declined' | 'expired' | 'failed';

export interface ConnectPairing {
  state: ConnectPairingState;
  /** The QR code as an SVG document (only while `waiting`). */
  qrSvg: string;
  /** The same text as the QR code, for a phone that cannot scan (only while `waiting`). */
  codeText: string;
  expiresMs: number;
  /** The 6-digit code both screens must show, like `123 456`. */
  sas: string | null;
  peerName: string | null;
  message: string | null;
}

export type ConnectFileState = 'waiting' | 'active' | 'done' | 'failed' | 'skipped';
export interface ConnectFile {
  name: string;
  size: number;
  done: number;
  state: ConnectFileState;
}

/** `offered`: the phone wants to send and waits for you. `waiting`: you offered and the phone has not answered. */
export type ConnectTransferState = 'offered' | 'waiting' | 'active' | 'done' | 'failed' | 'cancelled' | 'declined';

/** One batch of files in one direction with one phone. Finished ones are the history. */
export interface ConnectTransfer {
  /** `<deviceId>:<id>`; every transfer command takes this. */
  key: string;
  deviceId: string;
  deviceName: string;
  /** `send` is PC to phone. */
  direction: 'send' | 'receive';
  state: ConnectTransferState;
  files: ConnectFile[];
  totalBytes: number;
  doneBytes: number;
  speedBps: number;
  etaSecs: number | null;
  reason: string | null;
  startedMs: number;
  finishedMs: number | null;
  /** Only a send whose files are still on this PC can be retried. */
  canRetry: boolean;
  folder: string | null;
}

export interface ConnectStatus {
  enabled: boolean;
  /** Where received files go (the effective folder, never empty). */
  downloadDir: string;
  transfers: ConnectTransfer[];
  listening: boolean;
  port: number;
  name: string;
  error: string | null;
  addresses: string[];
  pairing: ConnectPairing | null;
  devices: ConnectDevice[];
}

// ---- VEX Lens

export interface LensView {
  id: number;
  image: string;
  width: number;
  height: number;
  /** A part of what was selected on the screen; `lensWhole` goes back to all of it. */
  part: boolean;
}

/** A place on a picture, as parts of its width and height (0 to 1). */
export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A word on the picture. Words come in reading order. */
export interface LensWord extends Area {
  text: string;
  line: number;
  /** Written without a space before it. */
  glued: boolean;
}

export type LensCodeAt = LensCode & { area: Area };

export type LensCode =
  | { type: 'link'; url: string }
  | { type: 'wifi'; name: string; password: string | null; security: string }
  | { type: 'email'; address: string }
  | { type: 'phone'; number: string }
  | { type: 'text'; text: string };

export interface LensFound {
  text: string;
  /** Why no text could be read, when it is not simply because there is none. */
  textProblem: string | null;
  words: LensWord[];
  codes: LensCodeAt[];
  links: string[];
}

export interface LensInfo {
  provider: string;
  model: string;
  problem: string | null;
  local: boolean;
  allowed: boolean;
  sees: boolean;
  web: boolean;
}

export type LensTask = { type: 'identify' | 'explain' | 'summarize' } | { type: 'translate'; language: string; /** Only this part of the text. */ text?: string } | { type: 'ask'; question: string };

export interface LensAsked {
  requestId: number;
  message: string;
  picture: boolean;
  cut: boolean;
}

export interface LensWebMatches {
  guess: string | null;
  about: string[];
  pages: Array<{ url: string; title: string; site: string }>;
}
