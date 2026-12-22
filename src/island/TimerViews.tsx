import { useEffect, useRef, useState } from 'react';
import { formatRemaining, remainingMs } from '../hub/timeFormat';
import { TimerIcon } from '../hub/icons';
import { ProgressRing } from '../shared/ui/primitives';
import type { HubTimer } from '../shared/types';
import { doneKey, DONE_MS, elapsedShare, justFinished, soonestRunning, type FinishedTimer, type RunningTimer } from './timers';

/**
 * A clock that ticks when the shown seconds change, not on a free-running interval, so the last second never lingers.
 * Only the small component that shows the time uses it: the island itself does not re-render every second.
 */
function useCountdownNow(endsAt: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    let id = 0;
    const tick = () => {
      const t = Date.now();
      setNow(t);
      if (t < endsAt) id = window.setTimeout(tick, ((endsAt - t) % 1000) + 8);
    };
    tick();
    return () => window.clearTimeout(id);
  }, [endsAt]);
  return now;
}

/** The time left, for the end of the music pill. */
export function TimerChip({ timer }: { timer: RunningTimer }) {
  const now = useCountdownNow(timer.endsAt);
  return (
    <span className="timer-chip" data-testid="timer-chip" title={timer.label || 'Timer'}>
      {formatRemaining(remainingMs(timer, now))}
    </span>
  );
}

export function CompactTimer({ timer }: { timer: RunningTimer }) {
  const now = useCountdownNow(timer.endsAt);
  const label = timer.label || 'Timer';
  return (
    <div className="v compact timer-compact" data-testid="view-timer">
      <ProgressRing value={1 - elapsedShare(timer, now)} size={20} label={`${label}, time left`} />
      <div className="grow compact-title slot-split" title={label}>
        <span className="slot-main" data-testid="timer-label">{label}</span>
        <span className="timer-left" data-testid="timer-left" role="timer">{formatRemaining(remainingMs(timer, now))}</span>
      </div>
    </div>
  );
}

export function CompactTimerDone({ timer }: { timer: FinishedTimer }) {
  return (
    <div className="v compact timer-compact" data-done data-testid="view-timerDone" role="status">
      <span className="timer-bell" aria-hidden="true"><TimerIcon width={13} height={13} /></span>
      <div className="grow compact-title slot-split" title={timer.label || 'Timer'}>
        <span className="slot-main">{timer.label || 'Timer'}</span>
        <span className="timer-left">Time’s up</span>
      </div>
    </div>
  );
}

/** What the collapsed island should show about timers. `ack` marks the finished one as seen. */
export function useIslandTimers(timers: HubTimer[], enabled: boolean): { running: RunningTimer | null; done: FinishedTimer | null; ack(): void } {
  const seen = useRef(new Set<string>());
  const [, bump] = useState(0);
  const done = enabled ? justFinished(timers, Date.now(), seen.current) : null;
  const key = done ? doneKey(done) : '';
  useEffect(() => {
    if (!done) return;
    const id = window.setTimeout(() => bump((n) => n + 1), Math.max(0, done.at + DONE_MS - Date.now()) + 20);
    return () => window.clearTimeout(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return {
    running: enabled ? soonestRunning(timers) : null,
    done,
    ack: () => {
      if (!key) return;
      seen.current.add(key);
      bump((n) => n + 1);
    },
  };
}
