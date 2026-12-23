import type {
  AiEvent,
  AiTestResult,
  AssistantState,
  BenchRow,
  MetricsView,
  ContextPayload,
  Conversation,
  ConversationSummary,
  SendResult,
  LyricsFetchResult,
  LyricsQuery,
  TimingStatus,
  MediaState,
  MonitorInfo,
  NotificationsView,
  ClipboardItem,
  ClipboardStatus,
  ClipOffer,
  ClipTransform,
  CaptureMode,
  RecognizedText,
  RunningApp,
  Routine,
  RoutineBook,
  RoutineChoices,
  RoutineRun,
  ShotSource,
  ShotView,
  Settings,
  SettingsPatch,
  LauncherAiInfo,
  LauncherAiKind,
  LauncherFilter,
  LauncherPreview,
  LauncherRunOutcome,
  LauncherSearchResult,
  LauncherTarget,
  LauncherView,
  HubLayout,
  HubStatus,
  HubStatusEntry,
  HubTimer,
  TimerFinished,
  ConnectStatus,
  ConnectTransfer,
  WidgetDef,
  TransportCommand,
  UpdateResult,
  Notice,
  BackupPart,
  BackupContents,
  AppInfo,
  StartupState,
  SysSnapshot,
  VolumeState,
  Area,
  LensAsked,
  LensFound,
  LensInfo,
  LensTask,
  LensView,
  LensWebMatches,
} from '../shared/types';

export type Unsub = () => void;

/**
 * Everything the UI needs from the native side. The Tauri implementation maps
 * these onto Rust commands/events; `test.ts` provides an in-browser stand-in
 * used only by the dev server and the automated UI tests.
 */
export interface Backend {
  kind: 'tauri' | 'test';

  getSettings(): Promise<Settings>;
  updateSettings(patch: SettingsPatch): Promise<UpdateResult>;
  onSettingsChanged(cb: (s: Settings) => void): Promise<Unsub>;

  listMonitors(): Promise<MonitorInfo[]>;
  /** Ask the OS window to be this many logical pixels (it stays top-centred). */
  setIslandSize(width: number, height: number): Promise<void>;
  /**
   * Move the island along the top edge (logical px from the screen centre). `commit: false` only moves it
   * (used while dragging); `commit: true` moves it and saves the position. Resolves with the offset that
   * was applied after keeping the island inside its monitor.
   */
  setIslandOffset(offsetX: number, commit: boolean): Promise<number>;
  /**
   * Auto-Hide: ask the shell to shrink the island window to the thin top-edge strip (`true`) or restore it.
   * Only honoured in Auto-Hide mode. Resolves with the state that is now in effect.
   */
  setIslandHidden(hidden: boolean): Promise<boolean>;
  /** Fired when the shell reveals the island (shortcut or tray "Show VEX"). Never fired by background events. */
  onIslandReveal(cb: () => void): Promise<Unsub>;
  openSettings(): Promise<void>;
  /** Settings, on one of its pages. */
  openSettingsPage(page: string): Promise<void>;
  /** "Start with Windows", read from Windows every time (the user can also change it in Task Manager). */
  startupGet(): Promise<StartupState>;
  /** Resolves with what is really in effect afterwards. */
  startupSet(enabled: boolean): Promise<StartupState>;
  appInfo(): Promise<AppInfo>;
  /** Show VEX's own data folder in Explorer. */
  appOpenDataDir(): Promise<void>;
  /** Problems worth telling, until they are dismissed or solved. */
  notices(): Promise<Notice[]>;
  noticeDismiss(id: string): Promise<void>;
  onNotices(cb: (n: Notice[]) => void): Promise<Unsub>;
  /** Ask where and write a backup. Null when the user closed the dialog, else where it was saved. */
  backupSave(parts: BackupPart[]): Promise<string | null>;
  /** Ask for a file and check it. Nothing changes until `backupRestore`. */
  backupOpen(): Promise<BackupContents | null>;
  /** Restore parts of the opened backup; resolves with what did not work. What was here is kept for `backupUndo`. */
  backupRestore(parts: BackupPart[]): Promise<string[]>;
  /** When the last restore was, if it can still be undone. */
  backupUndoInfo(): Promise<number | null>;
  backupUndo(): Promise<string[]>;
  /** The introduction from the first start. */
  welcomeOpen(): Promise<void>;
  /** Close it, optionally going on to a page of Settings. */
  welcomeDone(page: string | null): Promise<void>;
  quit(): Promise<void>;
  onIslandToggle(cb: () => void): Promise<Unsub>;

  /** Milestone 2 provides a real Windows media session; until then `session` is null. */
  getMedia(): Promise<MediaState>;
  onMedia(cb: (s: MediaState) => void): Promise<Unsub>;
  /** Rejects when the command is unsupported or no backend exists. */
  mediaTransport(cmd: TransportCommand): Promise<void>;
  /** Developer playback-timing log: start or stop it (a new CSV file each time it starts). */
  mediaTimingSet(enabled: boolean): Promise<TimingStatus>;
  /** Mica behind this window (Settings, Hub, Connect on Windows 11); resolves to what is really in place. */
  windowMaterial(mica: boolean, dark: boolean): Promise<'mica' | 'solid'>;
  mediaTimingStatus(): Promise<TimingStatus>;
  /** Add a row: "line" when the island shows a new lyric line, "heard" when the listener hears one start. */
  mediaTimingEvent(kind: 'line' | 'heard' | 'lyrics' | 'glow', note: string): Promise<void>;
  /** Show the log file in Explorer. */
  mediaTimingReveal(): Promise<void>;
  onMediaTiming(cb: (s: TimingStatus) => void): Promise<Unsub>;

  /** One System Monitor reading. Nothing runs natively between calls; the widget polls only while visible. */
  sysmonSample(): Promise<SysSnapshot>;
  /** Forget the previous reading so the next one does not average over a long pause. */
  sysmonReset(): Promise<void>;
  routinesGet(): Promise<RoutineBook>;
  onRoutines(cb: (b: RoutineBook) => void): Promise<Unsub>;
  /** Add (empty id) or replace a routine. Rejects with what is wrong with it. */
  routineSave(r: Routine): Promise<string>;
  routineDelete(id: string): Promise<void>;
  routineRun(id: string): Promise<RoutineRun>;
  routinePickPath(folder: boolean): Promise<string | null>;
  routineChoices(): Promise<RoutineChoices>;
  /** The biggest and busiest running apps, read once per call. */
  procsList(): Promise<RunningApp[]>;
  procsReset(): Promise<void>;
  /** End every process of one program. The page asks the user first. */
  procsEnd(exe: string): Promise<{ ended: number; failed: number }>;

  /** Windows master volume (default playback device). Every call resolves with the state now in effect. */
  volumeGet(): Promise<VolumeState>;
  volumeSet(percent: number): Promise<VolumeState>;
  /** One step up (`1`) or down (`-1`); the size of a step is `island.volumeStep` in Settings. */
  volumeStep(direction: 1 | -1): Promise<VolumeState>;
  volumeToggleMute(): Promise<VolumeState>;
  /** Pushed when the volume changes for any reason (keys, other apps, device change). */
  onVolume(cb: (s: VolumeState) => void): Promise<Unsub>;

  /**
   * Automatic synced-lyrics lookup (LRCLIB, done natively). Resolves null when
   * the track has none or lookup is switched off; rejects on network failure.
   */
  lyricsFetch(track: LyricsQuery): Promise<LyricsFetchResult | null>;

  /**
   * Send a chat message. Resolves once the request has started (the answer then streams
   * through `onAiEvent`); rejects with a readable reason if nothing could be started
   * (no model chosen, no API key, still answering…). In that case nothing is stored.
   */
  aiSend(args: { conversationId: string | null; text: string; context: ContextPayload | null }): Promise<SendResult>;
  /** Stop the answer that is currently streaming. */
  /** A new answer to the last message of a chat. The old answer stays saved until the new one arrives. */
  aiAgain(conversationId: string): Promise<{ conversationId: string; requestId: number }>;
  aiCancel(): Promise<void>;
  onAiEvent(cb: (e: AiEvent) => void): Promise<Unsub>;

  /** Whether an API key is saved for this provider. The key itself is never returned. */
  aiKeyStatus(provider: string): Promise<boolean>;
  /** Save a key to the OS credential store (Windows Credential Manager). */
  aiSetKey(provider: string, key: string): Promise<void>;
  aiClearKey(provider: string): Promise<void>;
  /** Models the provider (or the local Ollama install) offers. Rejects with a readable reason. */
  aiListModels(provider: string): Promise<string[]>;
  /** Check the connection / key. Never rejects for an expected failure: `ok` is false with a message. */
  aiTest(provider: string): Promise<AiTestResult>;

  /** Timing of the most recent chat requests (numbers only). */
  aiMetrics(): Promise<MetricsView>;
  aiMetricsClear(): Promise<void>;
  /** An error inside this page, for VEX's log on this PC. */
  pageProblem(text: string): Promise<void>;
  /** How long after its start VEX reached each step. */
  startTimes(): Promise<Array<{ name: string; ms: number }>>;
  /** Load an installed Ollama model into memory now (never downloads). */
  aiPreload(model: string): Promise<BenchRow>;
  /** Run the same short prompt direct-to-Ollama and through VEX for each model. Rows also arrive via onBenchRow. */
  aiBenchmark(models: string[], includeThinking: boolean): Promise<BenchRow[]>;
  onBenchRow(cb: (row: BenchRow) => void): Promise<Unsub>;

  chatList(): Promise<ConversationSummary[]>;
  chatGet(id: string): Promise<Conversation | null>;
  chatDelete(id: string): Promise<void>;
  chatClearAll(): Promise<void>;

  /** Windows notifications (local only; never sent anywhere). Null until the first report. */
  getNotifications(): Promise<NotificationsView | null>;
  onNotifications(cb: (v: NotificationsView) => void): Promise<Unsub>;
  /** Hide from the island (mark read); stays in the history. */
  notificationDismiss(id: number): Promise<void>;
  notificationDismissAll(): Promise<void>;
  /** Remove one notification from the history. */
  notificationClear(id: number): Promise<void>;
  notificationClearAll(): Promise<void>;
  /** Open the app that posted it. Rejects with a readable reason when Windows cannot. */
  notificationOpen(id: number): Promise<void>;

  /**
   * Local clipboard history (the assistant cannot read it; only `clipboardAiSend` sends one entry, when the user asks). The change event
   * carries only the status; ask for the list when it is shown.
   */
  clipboardStatus(): Promise<ClipboardStatus>;
  onClipboard(cb: (s: ClipboardStatus) => void): Promise<Unsub>;
  /** Pinned first, then newest first. A query filters text entries. */
  clipboardList(query: string): Promise<ClipboardItem[]>;
  /** Put an entry back on the clipboard. Rejects with a readable reason. */
  clipboardCopy(id: number): Promise<void>;
  /** The other forms a text entry can be copied in, made locally, with a short preview of each. */
  clipboardTransforms(id: number): Promise<ClipOffer[]>;
  clipboardCopyAs(id: number, transform: ClipTransform): Promise<void>;
  /** Copy an AI answer about an entry. */
  clipboardWrite(text: string): Promise<void>;
  /** Send this one entry to the assistant's provider (needs `clipboard.ai`). The answer streams through `onClipboardAi`. */
  clipboardAiSend(id: number, kind: LauncherAiKind, language: string | null): Promise<number>;
  onClipboardAi(cb: (e: AiEvent) => void): Promise<Unsub>;
  /** Keep a copied text as a note, or look at a copied picture with Lens. */
  clipboardNote(id: number): Promise<void>;
  clipboardLens(id: number): Promise<void>;
  noteAdd(text: string): Promise<void>;
  clipboardPin(id: number, pinned: boolean): Promise<void>;
  clipboardDelete(id: number): Promise<void>;
  /** Remove entries; `keepPinned` leaves the pinned ones. */
  clipboardClear(keepPinned: boolean): Promise<void>;

  /**
   * Screenshots. Pixels are captured natively and stay on this PC. `region` opens the selection
   * overlay and resolves; the capture then arrives through `onScreenshotCaptured`.
   */
  screenshotCapture(mode: CaptureMode): Promise<void>;
  /** From the selection overlay: a drag in page pixels, measured from that overlay's top-left corner. */
  screenshotRegionSelect(monitor: number, x0: number, y0: number, x1: number, y1: number): Promise<void>;
  /** The windows on that display that can be picked with a click, front to back, in the same page pixels. */
  screenshotWindows(monitor: number): Promise<Area[]>;
  screenshotRegionWindow(monitor: number, index: number): Promise<void>;
  screenshotRegionCancel(): Promise<void>;
  /** Newest first. */
  screenshotList(): Promise<ShotView[]>;
  /** The full-size PNG as a data URL. */
  screenshotImage(id: number): Promise<string>;
  screenshotDelete(id: number): Promise<void>;
  screenshotClear(): Promise<void>;
  screenshotCopy(source: ShotSource): Promise<void>;
  /** Read the text in a picture on this PC (Windows' own recogniser) and copy it. */
  screenshotCopyText(source: ShotSource): Promise<RecognizedText>;
  /** Save with the default format and folder, or ask where. Resolves the saved path, or null if cancelled. */
  screenshotSave(source: ShotSource, ask: boolean): Promise<string | null>;
  screenshotPickFolder(): Promise<string | null>;
  screenshotReveal(path: string): Promise<void>;
  screenshotOpenEditor(id: number): Promise<void>;
  onScreenshotCaptured(cb: (s: ShotView) => void): Promise<Unsub>;
  onScreenshotError(cb: (message: string) => void): Promise<Unsub>;
  /** The editor window was asked to open a different capture. */
  onEditorLoad(cb: (id: number) => void): Promise<Unsub>;

  /** Show an assistant state on the island (used by Settings to preview the face). */
  assistantPreview(state: AssistantState): Promise<void>;
  onAssistantState(cb: (s: AssistantState) => void): Promise<Unsub>;

  /**
   * Quick Launcher. Searching only reads caches in the native side (never the disk), so it is safe to
   * call on every debounced keystroke. Nothing typed here leaves the PC except through an explicit
   * web search or AI command.
   */
  launcherSearch(query: string, filter?: LauncherFilter): Promise<LauncherSearchResult>;
  /** What is inside a listed row (never leaves this PC). */
  launcherPreview(target: LauncherTarget, large?: boolean): Promise<LauncherPreview>;
  /** Look at a picture file with Lens. */
  launcherLens(target: LauncherTarget): Promise<void>;
  /** Windows asks the user before it starts. */
  launcherRunAsAdmin(id: string): Promise<void>;
  /** Go on in the assistant with a question that was answered in the launcher. */
  launcherAiKeep(question: string, answer: string): Promise<void>;
  /** Settings was asked to show one of its pages. */
  onSettingsPage(cb: (page: string) => void): Promise<Unsub>;
  /** Run a row. `input` is the text that produced it; the native side re-checks the pair. Rejects with a readable reason. */
  launcherRun(input: string, target: LauncherTarget, reveal?: boolean): Promise<LauncherRunOutcome>;
  launcherHide(): Promise<void>;
  /** The shortcut came before this page had loaded: the window is already on the screen. */
  launcherWaiting(): Promise<boolean>;
  launcherState(): Promise<LauncherView>;
  launcherSetPin(id: string, pinned: boolean): Promise<void>;
  launcherRecordSearch(text: string): Promise<void>;
  /** Forget recent launches and search history (pins stay). */
  launcherClearHistory(): Promise<void>;
  /** Re-scan apps and files in the background. */
  launcherRefresh(): Promise<void>;
  /** Small PNG data URL, or null (the page shows a lettered tile). */
  launcherAppIcon(id: string): Promise<string | null>;
  launcherAiInfo(): Promise<LauncherAiInfo>;
  /** Ask the configured provider once. The answer streams through `onLauncherAi`. */
  launcherAiSend(kind: LauncherAiKind, text: string, language: string | null): Promise<number>;
  onLauncherAi(cb: (e: AiEvent) => void): Promise<Unsub>;
  /** Native window events: shown, asked to close (shortcut pressed again), index refreshed. */
  onLauncherOpen(cb: () => void): Promise<Unsub>;
  onLauncherClose(cb: () => void): Promise<Unsub>;
  onLauncherIndex(cb: () => void): Promise<Unsub>;

  /**
   * Widgets Hub. Everything stays on this PC. The layout and each widget's data are saved natively
   * (validated there); timers live in the native side so they keep running when the Hub is closed.
   */
  /** Open the Hub window (or focus it), optionally scrolled to one widget. */
  hubOpen(widget?: string): Promise<void>;
  /** The widgets this build offers. */
  hubCatalog(): Promise<WidgetDef[]>;
  hubLayout(): Promise<HubLayout>;
  /** Validates and saves; resolves with the layout that was actually kept. */
  hubSaveLayout(layout: HubLayout): Promise<HubLayout>;
  onHubChanged(cb: (l: HubLayout) => void): Promise<Unsub>;
  /** Which widget to scroll to when an already-open Hub is asked to show one. */
  onHubFocus(cb: (kind: string) => void): Promise<Unsub>;
  /** One JSON document per widget kind. `null` when nothing was saved yet. Rejects with a readable reason. */
  hubDataGet(kind: string): Promise<unknown>;
  hubDataSet(kind: string, value: unknown): Promise<void>;
  /** Something other than the widget itself changed its document (a note added from the launcher). */
  onHubDataChanged(cb: (kind: string) => void): Promise<Unsub>;
  /** A widget's line on the island (null clears it). */
  hubSetStatus(kind: string, status: HubStatus | null): Promise<void>;
  hubStatuses(): Promise<HubStatusEntry[]>;
  onHubStatus(cb: (s: HubStatusEntry[]) => void): Promise<Unsub>;

  /** Shared timers (absolute end times). All operations reject with a readable reason. */
  timersList(): Promise<HubTimer[]>;
  timerCreate(owner: string, label: string, durationMs: number): Promise<number>;
  /** Create a countdown and start it, as one step (at most eight; the oldest finished one makes room). */
  countdownStart(label: string, durationMs: number): Promise<number>;
  timerStart(id: number): Promise<void>;
  timerPause(id: number): Promise<void>;
  timerReset(id: number): Promise<void>;
  timerDelete(id: number): Promise<void>;
  timerSetDuration(id: number, durationMs: number): Promise<void>;
  timerSetLabel(id: number, label: string): Promise<void>;
  onTimers(cb: (t: HubTimer[]) => void): Promise<Unsub>;
  onTimerFinished(cb: (f: TimerFinished) => void): Promise<Unsub>;

  /**
   * VEX Connect (phone pairing). Turning it on and off is a setting (`connect.enabled`); everything else is here.
   * All calls reject with a readable reason.
   */
  connectOpen(): Promise<void>;
  connectStatus(): Promise<ConnectStatus>;
  /** Show a new QR code (replaces any pairing in progress). */
  connectBeginPairing(): Promise<void>;
  connectCancelPairing(): Promise<void>;
  /** Answer the 6-digit code comparison. */
  connectConfirmPairing(accept: boolean): Promise<void>;
  connectRenameDevice(id: string, name: string): Promise<void>;
  connectDisconnectDevice(id: string): Promise<void>;
  /** Remove a phone's trust. It is told, now or the next time it connects. */
  connectRevokeDevice(id: string): Promise<void>;
  /** Choose files in a native dialog and offer them to this phone. Choosing nothing is not an error. */
  connectPickAndSend(deviceId: string): Promise<void>;
  /** Choose the folder for received files. Resolves to the folder, or null when the dialog was closed. */
  connectChooseDownloadDir(): Promise<string | null>;
  /** Answer or stop one transfer. */
  connectTransferAction(key: string, action: 'accept' | 'decline' | 'cancel'): Promise<void>;
  /** Offer the same files again (a failed or cancelled send whose files are still here). */
  connectRetryTransfer(key: string): Promise<void>;
  /** Forget finished transfers. Received files are not deleted. */
  connectClearTransfers(): Promise<void>;
  /** For the Dynamic Island: every unfinished transfer plus the three most recently finished (empty while Connect is off). */
  connectIslandTransfers(): Promise<ConnectTransfer[]>;
  /** Show the folder of a received transfer in Explorer. */
  connectOpenFolder(key: string): Promise<void>;
  onConnectChanged(cb: () => void): Promise<Unsub>;

  /**
   * VEX Lens. `lensStart` lets the user select a part of the screen; the Lens window then shows it. The picture stays in
   * the native app's memory until the window closes. All calls reject with a readable reason.
   */
  lensStart(): Promise<void>;
  lensOpenShot(id: number): Promise<void>;
  lensView(): Promise<LensView>;
  /** Text and QR codes, read on this PC. */
  lensRead(): Promise<LensFound>;
  /** Look at a part of the picture only, and go back to the whole. Both start afresh and are announced by `onLensNew`. */
  lensFocus(area: Area): Promise<void>;
  lensWhole(): Promise<void>;
  lensInfo(): Promise<LensInfo>;
  /** `once`: the user allowed this picture to be sent, without allowing it for all. The answer streams through `onLensAi`. */
  lensAsk(task: LensTask, once: boolean): Promise<LensAsked>;
  /** Answer the last question once more. Returns the number of the request. */
  lensAgain(once: boolean): Promise<number>;
  lensStop(): Promise<void>;
  /** Save the conversation as a chat (without the picture) and open it in the assistant. */
  lensKeep(): Promise<void>;
  /** Google Cloud Vision, with the user's own key. */
  lensWeb(): Promise<LensWebMatches>;
  /** Open a link that Lens found. Others are refused. */
  lensOpen(url: string): Promise<void>;
  /** Search the web for words, with the launcher's search engine. */
  lensSearch(text: string): Promise<void>;
  /** Copy the picture and open Google Images, where it can be pasted. */
  lensPictureSearch(): Promise<void>;
  lensCopyPicture(): Promise<void>;
  lensSavePicture(): Promise<void>;
  lensClose(): Promise<void>;
  lensKeyStatus(): Promise<boolean>;
  lensSetKey(key: string): Promise<void>;
  lensClearKey(): Promise<void>;
  /** Ask Google whether the saved key works, without sending a picture. */
  lensCheckKey(): Promise<void>;
  /** There is a new picture in the Lens window. */
  onLensNew(cb: () => void): Promise<Unsub>;
  onLensAi(cb: (e: AiEvent) => void): Promise<Unsub>;
  /** A chat should be opened on the island. */
  onAssistantOpen(cb: (conversationId: string) => void): Promise<Unsub>;
}
