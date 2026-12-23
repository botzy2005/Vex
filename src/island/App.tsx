import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { AssistantFace } from '../assistant/AssistantFace';
import { AssistantPanel } from '../assistant/AssistantPanel';
import { buildContext } from '../assistant/context';
import { useChat } from '../assistant/useChat';
import { useAssistant, useBackend, useMedia, useResolvedTheme, useSettings, useSubscription } from '../backend/hooks';
import { SungLine } from '../lyrics/SungLine';
import { hasReliableWords, lineEndMs, lyricsSweep, previousWordsEndMs, wordTimingSummary } from '../lyrics/sync';
import { GlowLogContext, type GlowLog } from '../lyrics/glowDiag';
import { LyricPeek } from '../lyrics/LyricPeek';
import { LyricsView } from '../lyrics/LyricsView';
import { useLyrics } from '../lyrics/useLyrics';
import { NotificationPreview, NotificationsPanel } from '../notifications/NotificationsPanel';
import { useNotifications } from '../notifications/useNotifications';
import { ClipboardPanel } from '../clipboard/ClipboardPanel';
import { useClipboard } from '../clipboard/useClipboard';
import { GridIcon } from '../hub/icons';
import { WidgetsPanel } from '../hub/WidgetsPanel';
import { ScreenshotErrorToast, ScreenshotPanel, ScreenshotToast } from '../screenshot/ScreenshotPanel';
import { useScreenshotToast } from '../screenshot/useScreenshots';
import { BellIcon, CameraIcon, ClipboardIcon, GearIcon, LyricsIcon, MusicIcon, PinIcon, SparkIcon, TransferIcon, VolumeIcon } from './icons';
import { OverflowMenu } from './OverflowMenu';
import { onAccent, readableAccent } from './accent';
import { useIslandDrag } from './useIslandDrag';
import { playChime } from '../shared/chime';
import { normalizeSettings } from '../hub/widgets/pomodoro/logic';
import type { TimerFinished } from '../shared/types';
import { useAutoHide } from './useAutoHide';
import { useVolume } from './useVolume';
import { VolumePopover } from './VolumePopover';
import { volumeLevel } from './volume';
import { setFramesPaused, useAccent, useActiveLine, useExpansion, useIslandSpring, usePlaybackPosition, useWindowSize } from './hooks';
import { useHubStatuses, useTimers } from '../hub/useHub';
import { pickStatus, statusText } from './status';
import { computeLayout, resolveCompactView, type Tab } from './layout';
import { MediaBackdrop } from './MediaBackdrop';
import { Artwork, MusicPanel } from './MusicPanel';
import { Boundary } from '../shared/mount';
import { Transport } from './Transport';
import { Visualizer } from './Visualizer';
import { CompactTransfer, TransfersPanel } from './TransferViews';
import { CompactTimer, CompactTimerDone, TimerChip, useIslandTimers } from './TimerViews';
import { activitySignature } from './transfers';
import { useIslandTransfers } from './useIslandTransfers';

const TABS: Array<{ id: Tab; label: string; icon: typeof MusicIcon }> = [
  { id: 'music', label: 'Music', icon: MusicIcon },
  { id: 'lyrics', label: 'Lyrics', icon: LyricsIcon },
  { id: 'assistant', label: 'Assistant', icon: SparkIcon },
  { id: 'notifications', label: 'Notifications', icon: BellIcon },
  { id: 'clipboard', label: 'Clipboard', icon: ClipboardIcon },
  { id: 'screenshot', label: 'Screenshot', icon: CameraIcon },
  { id: 'widgets', label: 'Widgets', icon: GridIcon },
  { id: 'transfers', label: 'Transfers', icon: TransferIcon },
];

const ASSISTANT_LABEL = { idle: '', listening: 'Listening', thinking: 'Thinking', speaking: 'Speaking', error: 'Error' } as const;

export function IslandApp() {
  const backend = useBackend();
  const { settings, update: updateSettings } = useSettings();
  const media = useMedia();
  const assistant = useAssistant();
  const chat = useChat(backend, assistant);
  const session = media.session;
  const notif = useNotifications(true);
  const clip = useClipboard(false);
  const shot = useScreenshotToast(settings?.screenshot);
  const [previewId, setPreviewId] = useState<number | null>(null);

  const [tab, setTab] = useState<Tab>('music');
  const [inputFocused, setInputFocused] = useState(false);
  const drag = useIslandDrag(backend, settings?.island.offsetX ?? 0);
  const [volumeOpen, setVolumeOpen] = useState(false);
  const exp = useExpansion(settings?.island, inputFocused || drag.dragging, !!shot.toast);
  const volumeOn = !!settings?.island.volumeButton;
  // File transfers (VEX Connect) on the island: only while Connect and the option are on; otherwise nothing runs.
  const connectTab = !!settings?.connect.enabled && !!settings?.connect.islandTransfers;
  const tx = useIslandTransfers(backend, connectTab, settings?.connect.resultDelaySecs ?? 5);
  const revealOnTransfer = !!settings?.connect.revealOnTransfer;
  const volume = useVolume(backend, volumeOn && exp.expanded);
  // The panel belongs to the expanded island: it closes with it, and when the button is switched off.
  useEffect(() => {
    if (!exp.expanded || !volumeOn) setVolumeOpen(false);
  }, [exp.expanded, volumeOn]);

  const hide = useAutoHide(backend, settings?.island.autoHideDelayMs ?? 800, {
    mode: settings?.island.visibility ?? 'always',
    expanded: exp.expanded,
    pinned: exp.pinned,
    inputFocused: inputFocused || volumeOpen,
    // A transfer keeps a revealed island up only when the user chose to let transfers reveal it.
    toast: !!shot.toast || (revealOnTransfer && !!tx.model.current),
    dragging: drag.dragging,
    assistantBusy: assistant.state === 'listening' || assistant.state === 'thinking' || assistant.state === 'speaking',
  });
  // Only these reveal a hidden island: the edge strip, the shortcut / tray "Show VEX" (island-reveal) and a
  // screenshot confirmation. Notifications, timers and widget updates deliberately do not.
  useSubscription<null>((cb) => backend.onIslandReveal(() => cb(null)), () => hide.reveal());
  // A Pomodoro phase or a Countdown ended: a chime, nothing else. It never reveals a hidden island (the user's
  // manual state is respected) and a stale end (VEX was closed, the PC slept) stays silent.
  useSubscription<TimerFinished>(
    (cb) => backend.onTimerFinished(cb),
    (f) => {
      if ((f.owner !== 'pomodoro' && f.owner !== 'countdown') || f.lateMs > 60_000) return;
      backend
        .hubDataGet(f.owner)
        .then((raw) => {
          const stored = raw && typeof raw === 'object' ? raw : {};
          const sound = f.owner === 'pomodoro' ? normalizeSettings((stored as { settings?: unknown }).settings).sound : (stored as { sound?: unknown }).sound !== false;
          if (sound) playChime();
        })
        .catch(() => {});
    },
  );
  // A transfer that starts, asks for an answer or ends reveals a hidden island ONLY when the user turned that on
  // (Settings > Phone). By default only the edge, the shortcut, the tray and a screenshot confirmation reveal it.
  const txSignature = activitySignature(tx.model);
  const txSeen = useRef<Set<string>>(new Set());
  useEffect(() => {
    const now = new Set(txSignature === '' ? [] : txSignature.split('|'));
    const fresh = [...now].some((token) => !txSeen.current.has(token));
    txSeen.current = now;
    if (fresh && revealOnTransfer) hide.reveal();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [txSignature]);
  // The Transfers tab disappears when Connect or the island option is switched off.
  useEffect(() => {
    if (!connectTab && tab === 'transfers') setTab('music');
  }, [connectTab, tab]);
  // Results the user has looked at do not come back on the collapsed island.
  useEffect(() => {
    if (exp.expanded && tab === 'transfers') tx.markSeen();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [exp.expanded, tab, tx.model.settled]);
  // Nothing that follows playback needs a frame while the island is slid away.
  const framesOff = hide.phase === 'hidden';
  useEffect(() => setFramesPaused(framesOff), [framesOff]);
  const visibleTabs = TABS.filter((t) => t.id !== 'transfers' || connectTab);
  const shotShowing = !!shot.toast;
  useEffect(() => {
    if (shotShowing) hide.reveal();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shotShowing]);

  const getPos = usePlaybackPosition(session);
  const music = settings?.music;
  const lyrics = useLyrics(session, backend, music?.lyricsOnline ?? true);
  const lyricsOffset = music?.lyricsOffsetMs ?? 0;
  const activeIndex = useActiveLine(music?.lyricsEnabled ? lyrics.doc : null, getPos, lyricsOffset, session);
  // Developer timing log: note the moment each lyric line is shown (index and stamp only, never the text).
  const [timingOn, setTimingOn] = useState(false);
  useEffect(() => void backend.mediaTimingStatus().then((t) => setTimingOn(t.enabled)).catch(() => {}), [backend]);
  useSubscription<{ enabled: boolean }>((cb) => backend.onMediaTiming(cb), (t) => setTimingOn(t.enabled));
  useEffect(() => {
    if (!timingOn || !lyrics.doc || activeIndex < 0) return;
    const line = lyrics.doc.lines[activeIndex];
    const words = hasReliableWords(line, lineEndMs(lyrics.doc.lines, activeIndex)) ? 1 : 0;
    // Word-timed lines also record their first word stamp and, when the source has it, when singing ends.
    const extra = words && line.words ? ` first_word_ms=${line.words[0].timeMs}${line.wordsEndMs !== undefined ? ` words_end_ms=${line.wordsEndMs}` : ''}` : '';
    void backend.mediaTimingEvent('line', `index=${activeIndex} line_ms=${line.timeMs} offset_ms=${lyricsOffset} words=${words}${extra}`).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeIndex, lyrics.doc, timingOn]);
  // ...and which lyrics were loaded (source, LRCLIB record, how much word timing), once per document.
  useEffect(() => {
    if (!timingOn || !lyrics.doc) return;
    const sum = wordTimingSummary(lyrics.doc);
    const id = lyrics.doc.recordId !== undefined ? ` record=${lyrics.doc.recordId}` : '';
    // lines without usable word timing, by cause (no_words, before_line, after_slot, text_mismatch, out_of_order)
    const why = Object.entries(sum.issues).map(([k, n]) => `${k}:${n}`).join(',');
    void backend.mediaTimingEvent('lyrics', `source=${lyrics.doc.source}${id} lines=${sum.lines} word_lines=${sum.wordLines} words=${sum.words}${why ? ` no_word_timing=${why}` : ''}`).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lyrics.doc, timingOn]);
  // ...and, per surface, whether the karaoke glow is really on screen and why not when it is absent (glowDiag.ts).
  const docWordTimed = useMemo(() => !!lyrics.doc && wordTimingSummary(lyrics.doc).wordLines > 0, [lyrics.doc]);
  const islandHidden = hide.phase === 'hidden';
  const glowLog = useMemo<GlowLog | null>(
    () => (timingOn ? { write: (note) => void backend.mediaTimingEvent('glow', note).catch(() => {}), hidden: islandHidden, docWordTimed } : null),
    [timingOn, backend, islandHidden, docWordTimed],
  );
  const theme = useResolvedTheme(settings?.appearance.theme);
  const accent = readableAccent(useAccent(settings, session?.artworkUrl), theme);

  useSubscription<null>((cb) => backend.onIslandToggle(() => cb(null)), () => exp.toggleFromHotkey());

  // "Continue in the assistant" from the Lens window.
  useSubscription<string>((cb) => backend.onAssistantOpen(cb), (id) => {
    setTab('assistant');
    void chat.open(id);
    if (!exp.expanded) exp.toggleFromHotkey();
  });

  // Timers come straight from the native side, so they show whether or not the Hub is open. The list only changes when a
  // timer does; the small views below do their own ticking.
  const showTimers = settings?.island.showWidgetStatus ?? true;
  const timer = useIslandTimers(useTimers(false).timers, showTimers);

  // Expanding while something is announced (by hover or hotkey) lands on the panel it belongs to.
  const previewShowing = !!notif.preview;
  useEffect(() => {
    if (!exp.expanded) return;
    if (previewShowing) setTab('notifications');
    else if (timer.done) setTab('widgets');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [exp.expanded]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && exp.expanded && exp.collapse();
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  // Looking at the Widgets tab is what marks an ended timer as seen.
  const doneShowing = !!timer.done;
  useEffect(() => {
    if (exp.expanded && tab === 'widgets' && doneShowing) timer.ack();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [exp.expanded, tab, doneShowing]);

  const hubStatus = pickStatus(useHubStatuses(), showTimers);
  const a = settings?.appearance;
  const compact = resolveCompactView({
    status: !!hubStatus,
    timer: !!timer.running,
    timerDone: !!timer.done,
    assistant: assistant.state,
    hasSession: !!session,
    lyricsLineVisible: !!music?.lyricsEnabled && !!music?.lyricsInCollapsed && lyrics.doc !== null && activeIndex >= 0,
    notification: !!notif.preview && !!settings?.notifications.enabled,
    screenshot: !!shot.toast,
    transfer: connectTab && !!tx.model.current,
  });
  const layout = computeLayout({
    expanded: exp.expanded,
    tab,
    compact,
    sizeScale: a?.sizeScale ?? 1,
    shape: a?.shape ?? 'pill',
    cornerRadius: a?.cornerRadius ?? 26,
  });

  const mediaBackdrop = exp.expanded && (tab === 'music' || tab === 'lyrics') && !!session?.artworkUrl && !!music?.artwork;
  const islandRef = useRef<HTMLDivElement>(null);
  useIslandSpring(islandRef, layout, a?.motion ?? 'normal');
  useWindowSize(backend, layout);

  if (!settings || !a || !music) return null;

  const seek = (positionMs: number) => void backend.mediaTransport({ type: 'seek', positionMs }).catch(() => {});
  const playing = session?.status === 'playing';

  return (
    <GlowLogContext.Provider value={glowLog}>
    <div
      className="stage"
      data-theme={theme}
      data-motion={a.motion}
      data-hidden={hide.phase !== 'visible'}
      data-hide-phase={hide.phase}
      style={{ '--accent': accent, '--on-accent': onAccent(accent), '--glass': a.glassOpacity, '--speed': music.lyricsAnimationSpeed } as CSSProperties}
    >
      {hide.phase === 'hidden' && (
        <div className="edge-strip" data-testid="edge-strip" aria-hidden="true" onPointerEnter={() => hide.reveal(true)} />
      )}
      <div
        ref={islandRef}
        className="island"
        data-testid="island"
        data-view={layout.view}
        data-expanded={exp.expanded}
        data-pinned={exp.pinned}
        data-shape={a.shape}
        data-assistant={assistant.state}
        data-media={mediaBackdrop}
        data-dragging={drag.dragging}
        onPointerDown={drag.onIslandPointerDown}
        onPointerEnter={() => {
          hide.onPointerEnter();
          exp.onPointerEnter();
        }}
        onPointerLeave={() => {
          hide.onPointerLeave();
          exp.onPointerLeave();
        }}
        onClick={() => {
          if (exp.expanded) return;
          if (layout.view === 'notification') setTab('notifications'); // a click on the preview opens the full panel
          if (layout.view === 'transfer') setTab('transfers');
          if (layout.view === 'screenshot') {
            if (shot.toast?.kind === 'shot') setPreviewId(shot.toast.shot.id);
            setTab('screenshot');
            shot.dismiss();
          }
          exp.expand();
        }}
      >
        {session?.artworkUrl && music.artwork && <MediaBackdrop url={session.artworkUrl} on={mediaBackdrop} />}
        <div
          className="content"
          style={{
            width: layout.baseWidth,
            height: layout.baseHeight,
            transform: `translateX(-50%) scale(${a.sizeScale})`,
          }}
        >
          {layout.view === 'idle' && <div className="v idle" key="idle" data-testid="view-idle" />}

          {layout.view === 'status' && hubStatus && (
            <div className="v compact status-compact" key="status" data-testid="view-status">
              <span className="status-dot" aria-hidden="true" />
              <div className="grow compact-title slot-split" data-testid="status-text" title={statusText(hubStatus)}>
                <span className="slot-main">{hubStatus.label}</span>
                {hubStatus.detail && <span className="slot-end">{hubStatus.detail}</span>}
              </div>
            </div>
          )}

          {layout.view === 'timer' && timer.running && <CompactTimer key={`t${timer.running.id}`} timer={timer.running} />}
          {layout.view === 'timerDone' && timer.done && <CompactTimerDone key={`d${timer.done.id}`} timer={timer.done} />}

          {layout.view === 'media' && session && (
            <div className="v compact" key="media" data-testid="view-media">
              {music.artwork && session.artworkUrl && <Artwork session={session} className="mini" />}
              <div className="grow compact-title">{session.title}</div>
              {timer.running && <TimerChip timer={timer.running} />}
              {hubStatus && !timer.running && <span className="status-dot" data-testid="status-dot" title={statusText(hubStatus)} />}
              {music.visualizer && <Visualizer playing={playing} />}
            </div>
          )}

          {layout.view === 'lyrics' && session && (
            <div className="v compact" key="lyrics" data-testid="view-lyrics">
              {music.artwork && session.artworkUrl && <Artwork session={session} className="mini" />}
              <div className="grow compact-lyric" style={{ fontFamily: music.lyricsFont }} data-testid="compact-lyric">
                {lyrics.doc && activeIndex >= 0 && (
                  <SungLine
                    key={`c${activeIndex}`}
                    line={lyrics.doc.lines[activeIndex]}
                    endMs={lineEndMs(lyrics.doc.lines, activeIndex)}
                    getPos={getPos}
                    offsetMs={lyricsOffset}
                    playing={playing}
                    sweep={lyricsSweep(music)}
                    follow
                    family={music.lyricsFont}
                    speed={music.lyricsAnimationSpeed}
                    surface="pill"
                    carryFromMs={previousWordsEndMs(lyrics.doc.lines, activeIndex)}
                  />
                )}
              </div>
              {music.visualizer && <Visualizer playing={playing} />}
            </div>
          )}

          {layout.view === 'assistant' && (
            <div className="v compact assistant-compact" key="assistant" data-testid="view-assistant">
              <AssistantFace state={assistant.state} size={30} />
              <div className="grow compact-title">{ASSISTANT_LABEL[assistant.state]}</div>
            </div>
          )}

          {layout.view === 'transfer' && tx.model.current && <CompactTransfer model={tx.model} current={tx.model.current} />}

          {layout.view === 'notification' && notif.preview && (
            <NotificationPreview
              key={`n${notif.preview.id}`}
              entry={notif.preview}
              icon={notif.view.apps.find((a) => a.id === notif.preview!.appId)?.icon ?? null}
              onDismiss={() => {
                void backend.notificationDismiss(notif.preview!.id);
                notif.hidePreview();
              }}
            />
          )}

          {layout.view === 'screenshot' && shot.toast?.kind === 'shot' && (
            <ScreenshotToast key={`s${shot.toast.shot.id}`} shot={shot.toast.shot} onKeep={shot.extend} onDismiss={shot.dismiss} />
          )}
          {layout.view === 'screenshot' && shot.toast?.kind === 'error' && <ScreenshotErrorToast message={shot.toast.message} onDismiss={shot.dismiss} />}

          {layout.view === 'expanded' && (
            <div className="v expanded" key="expanded" data-testid="view-expanded">
              <header className="bar-top">
                <nav className="tabs" role="tablist" aria-label="Island sections">
                  {visibleTabs.map(({ id, label, icon: Icon }, i) => (
                    <button
                      key={id}
                      role="tab"
                      aria-selected={tab === id}
                      aria-label={label}
                      data-tip={label}
                      data-tip-align={i === 0 ? 'start' : undefined}
                      className="tab"
                      data-active={tab === id}
                      data-testid={`tab-${id}`}
                      onClick={() => setTab(id)}
                    >
                      <Icon width={16} height={16} />
                      {id === 'clipboard' && clip.status.recording && <span className="tab-rec" data-testid="clip-rec-dot" aria-label="Clipboard history is recording" />}
                      {id === 'transfers' && tx.model.offeredCount > 0 && <span className="tab-badge" data-testid="tx-badge" aria-label="Waiting for your answer">{tx.model.offeredCount}</span>}
                      {id === 'notifications' && settings.notifications.enabled && notif.view.unread > 0 && (
                        <span className="tab-badge" data-testid="notif-badge">{notif.view.unread > 9 ? '9+' : notif.view.unread}</span>
                      )}
                    </button>
                  ))}
                </nav>
                <div className="tools">
                  {volumeOn && (
                    <button
                      className="vx-icon-btn"
                      data-size="sm"
                      aria-label="Volume"
                      aria-expanded={volumeOpen}
                      data-tip="Volume"
                      data-active={volumeOpen || undefined}
                      data-testid="btn-volume"
                      onClick={() => setVolumeOpen((o) => !o)}
                    >
                      <VolumeIcon level={volumeLevel(volume.state?.percent ?? 50, !!volume.state?.muted)} width={15} height={15} />
                    </button>
                  )}
                  <button
                    className="vx-icon-btn"
                    data-size="sm"
                    aria-label={exp.pinned ? 'Unpin' : 'Pin open'}
                    aria-pressed={exp.pinned}
                    data-tip={exp.pinned ? 'Unpin' : 'Pin open'}
                    data-active={exp.pinned || undefined}
                    data-testid="btn-pin"
                    onClick={exp.togglePinned}
                  >
                    <PinIcon width={15} height={15} />
                  </button>
                  <button className="vx-icon-btn" data-size="sm" aria-label="Settings" data-tip="Settings" data-testid="btn-settings" onClick={() => void backend.openSettings()}>
                    <GearIcon width={15} height={15} />
                  </button>
                  <OverflowMenu onQuit={() => void backend.quit()} />
                </div>
              </header>
              {volumeOpen && volumeOn && (
                <VolumePopover
                  state={volume.state}
                  failure={volume.failure}
                  step={settings.island.volumeStep}
                  onSlide={volume.slide}
                  onSlideEnd={volume.slideEnd}
                  onStep={volume.step}
                  onToggleMute={volume.toggleMute}
                  onClose={() => setVolumeOpen(false)}
                />
              )}
              <main className="body" key={tab}>
                <Boundary>
                {tab === 'music' && <MusicPanel session={session} music={music} getPos={getPos} peek={<LyricPeek lyrics={lyrics} activeIndex={activeIndex} getPos={getPos} music={music} playing={playing} />} />}
                {tab === 'lyrics' && (
                  <div className="lyrics-tab" data-testid="lyrics-tab">
                    {session && (
                      <header className="lyrics-head">
                        {music.artwork && <Artwork session={session} className="side" />}
                        <div className="lyrics-titles">
                          <div className="title small" title={session.title}>{session.title}</div>
                          <div className="artist small" title={session.artist}>{session.artist}</div>
                        </div>
                        <Transport session={session} onError={() => {}} compact />
                      </header>
                    )}
                    <LyricsView lyrics={lyrics} session={session} activeIndex={activeIndex} getPos={getPos} music={music} onSeek={seek} />
                  </div>
                )}
                {tab === 'clipboard' && <ClipboardPanel enabled={settings.clipboard.enabled} ai={settings.clipboard.ai} onOpenSettings={() => void backend.openSettings()} />}
                {tab === 'screenshot' && (
                  <ScreenshotPanel hotkey={settings.screenshot.hotkey} hotkeyMode={settings.screenshot.hotkeyMode} previewId={previewId} onPreview={setPreviewId} onBeforeCapture={exp.collapse} onCaptureError={shot.fail} />
                )}
                {tab === 'widgets' && <WidgetsPanel />}
                {tab === 'transfers' && connectTab && (
                  <TransfersPanel model={tx.model} selectedKey={tx.selectedKey} onSelect={tx.select} onOpenConnect={() => void backend.connectOpen()} />
                )}
                {tab === 'notifications' && <NotificationsPanel view={notif.view} settings={settings.notifications} onOpenSettings={() => void backend.openSettings()} />}
                {tab === 'assistant' && (
                  <AssistantPanel
                    assistant={assistant}
                    chat={chat}
                    ai={settings.ai}
                    hasSession={!!session}
                    onOpenSettings={() => void backend.openSettingsPage('assistant')}
                    onLens={settings.lens.enabled ? () => { exp.collapse(); void backend.lensStart().catch(() => {}); } : undefined}
                    onProviderChange={(provider) => void updateSettings({ ai: { provider } })}
                    onFocusChange={setInputFocused}
                    buildContext={(wants) => buildContext(wants, { session, lyrics: lyrics.doc, plainLyrics: lyrics.plain, activeIndex, positionMs: getPos() })}
                  />
                )}
                </Boundary>
              </main>
            </div>
          )}
          <button
            type="button"
            className="drag-grip"
            data-testid="drag-grip"
            aria-label="Move the island along the top edge (or hold Alt and drag it)"
            title="Drag to move the island (or hold Alt and drag)"
            tabIndex={-1}
            onPointerDown={drag.onGripPointerDown(islandRef.current)}
          />
        </div>
      </div>
    </div>
    </GlowLogContext.Provider>
  );
}
