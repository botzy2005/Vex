import { useState } from 'react';
import { useBackend } from '../backend/hooks';
import { PauseIcon, PlayIcon } from '../island/icons';
import { PanelHeader } from '../island/PanelHeader';
import { Button, EmptyState, IconButton } from '../shared/ui/primitives';
import { CloseIcon, GridIcon, TimerIcon } from './icons';
import { entryOf } from './registry';
import { formatRemaining, remainingMs } from './timeFormat';
import { useHubLayout, useHubStatuses, useTimers } from './useHub';

const MAX_TIMERS_SHOWN = 4;
/** One press starts these from the island, without opening the Hub. */
const QUICK_MINUTES = [5, 10, 25];

/**
 * The island's side of the Hub: one-click access to pinned widgets, the Hub itself, any line a widget
 * asked the island to show, and the shared timers with their controls. It never loads widget code.
 */
export function WidgetsPanel() {
  const backend = useBackend();
  const { catalog, layout } = useHubLayout();
  const statuses = useHubStatuses();
  const { timers, now } = useTimers(true);

  const [problem, setProblem] = useState<string | null>(null);
  const run = (f: () => Promise<unknown>) => {
    setProblem(null);
    f().catch((e) => setProblem(String(e instanceof Error ? e.message : e)));
  };

  const open = (kind?: string) => void backend.hubOpen(kind).catch(() => {});
  const pinned = layout?.widgets.filter((w) => w.pinned) ?? [];
  const title = (kind: string) => catalog.find((d) => d.id === kind)?.title ?? kind;
  const live = [...timers].filter((t) => t.state !== 'idle').sort((a, b) => remainingMs(a, now) - remainingMs(b, now));
  const ordered = statuses.filter((s) => s.kind !== 'routine').sort((a, b) => b.priority - a.priority);

  return (
    <div className="wt" data-testid="widgets-tab">
      <PanelHeader
        title="Widgets"
        actions={
          <Button size="sm" data-testid="open-hub" icon={<GridIcon width={13} height={13} />} onClick={() => open()}>
            Open Hub
          </Button>
        }
      />

      {ordered.length > 0 && (
        <div className="wt-statuses" data-testid="widget-statuses">
          {ordered.map((s) => (
            <button key={s.kind} className="wt-status" data-testid="widget-status" data-priority={s.priority} onClick={() => open(s.kind)}>
              <span className="wt-status-label">{s.label}</span>
              {s.detail && <span className="wt-status-detail">{s.detail}</span>}
            </button>
          ))}
        </div>
      )}

      {live.length > 0 && (
        <div className="wt-timers" data-testid="island-timers">
          {live.slice(0, MAX_TIMERS_SHOWN).map((t) => {
            const name = t.label || 'Timer';
            const left = formatRemaining(remainingMs(t, now));
            return (
              <div key={t.id} className="wt-timer" data-testid="island-timer" data-state={t.state}>
                <button type="button" className="wt-timer-main" onClick={() => open(t.owner)} title="Open in the Hub">
                  <TimerIcon width={14} height={14} />
                  <span className="wt-timer-label">{name}</span>
                  <span className="wt-timer-time">{t.state === 'finished' ? 'Done' : t.state === 'paused' ? `Paused ${left}` : left}</span>
                </button>
                {t.state === 'running' && (
                  <IconButton size="sm" label={`Pause ${name}`} data-testid="timer-pause" onClick={() => run(() => backend.timerPause(t.id))}>
                    <PauseIcon width={13} height={13} />
                  </IconButton>
                )}
                {t.state === 'paused' && (
                  <IconButton size="sm" label={`Resume ${name}`} data-testid="timer-resume" onClick={() => run(() => backend.timerStart(t.id))}>
                    <PlayIcon width={13} height={13} />
                  </IconButton>
                )}
                {/* A Pomodoro decides its own next phase in the Hub; only plain countdowns are removed from here. */}
                {t.owner === 'countdown' && (
                  <IconButton size="sm" label={`${t.state === 'finished' ? 'Dismiss' : 'Cancel'} ${name}`} data-testid="timer-remove" onClick={() => run(() => backend.timerDelete(t.id))}>
                    <CloseIcon width={13} height={13} />
                  </IconButton>
                )}
              </div>
            );
          })}
        </div>
      )}

      <div className="wt-quick" data-testid="quick-timers">
        <span className="wt-quick-label">Start a timer</span>
        {QUICK_MINUTES.map((m) => (
          <Button key={m} size="sm" data-testid="quick-timer" data-minutes={m} onClick={() => run(() => backend.countdownStart(`${m} min`, m * 60_000))}>
            {m} min
          </Button>
        ))}
      </div>
      {problem && <div className="notif-note" role="alert" data-testid="timer-problem">{problem}</div>}

      {pinned.length === 0 && live.length > 0 ? (
        <p className="wt-hint" data-testid="widgets-empty">No pinned widgets. Pin one in the Hub to reach it from here.</p>
      ) : pinned.length === 0 ? (
        <EmptyState testId="widgets-empty" icon={<GridIcon />} title="No pinned widgets" body="Pin a widget in the Hub to reach it from here." />
      ) : (
        <div className="wt-grid" data-testid="pinned-list">
          {pinned.map((p) => {
            const Icon = entryOf(p.kind)?.icon ?? GridIcon;
            return (
              <button key={p.kind} className="wt-tile" data-testid="pinned-widget" data-kind={p.kind} onClick={() => open(p.kind)} title={`Open ${title(p.kind)} in the Hub`}>
                <Icon width={20} height={20} />
                <span>{title(p.kind)}</span>
              </button>
            );
          })}
        </div>
      )}

    </div>
  );
}
