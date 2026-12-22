/** Words and small rules for the Routines page. What is valid is decided natively (`vex_core::routines`). */
import type { Routine, RoutineRun, RoutineStep, RoutineTrigger } from '../shared/types';

export const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const;
const DAY_NAMES = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
export const dayName = (i: number) => DAY_NAMES[i] ?? '';

export type TriggerType = RoutineTrigger['type'];
export const TRIGGERS: Array<{ value: TriggerType | 'none'; label: string }> = [
  { value: 'none', label: 'Only when I start it' },
  { value: 'time', label: 'At a set time' },
  { value: 'appOpened', label: 'When an app opens' },
  { value: 'appClosed', label: 'When an app closes' },
  { value: 'pluggedIn', label: 'When the PC is plugged in' },
  { value: 'unplugged', label: 'When the PC is unplugged' },
  { value: 'batteryBelow', label: 'When the battery gets low' },
  { value: 'vexStarted', label: 'When VEX starts' },
];
export function newTrigger(type: TriggerType | 'none'): RoutineTrigger | null {
  switch (type) {
    case 'none': return null;
    case 'time': return { type, minute: 9 * 60 };
    case 'appOpened':
    case 'appClosed': return { type, exe: '' };
    case 'batteryBelow': return { type, percent: 20 };
    default: return { type };
  }
}

export type StepType = RoutineStep['type'];
export const STEPS: Array<{ value: StepType; label: string }> = [
  { value: 'openApp', label: 'Open an app' },
  { value: 'openPath', label: 'Open a file or folder' },
  { value: 'openLink', label: 'Open a web page' },
  { value: 'timer', label: 'Start a timer' },
  { value: 'volume', label: 'Set the volume' },
  { value: 'pauseMedia', label: 'Pause what is playing' },
  { value: 'playMedia', label: 'Resume playing' },
  { value: 'message', label: 'Show a message on the island' },
];
export const stepName = (t: StepType) => STEPS.find((s) => s.value === t)?.label ?? t;
export function newStep(type: StepType): RoutineStep {
  switch (type) {
    case 'openApp': return { type, id: '', name: '' };
    case 'openPath': return { type, path: '' };
    case 'openLink': return { type, url: 'https://' };
    case 'timer': return { type, minutes: 25, label: '' };
    case 'volume': return { type, percent: 30 };
    case 'message': return { type, text: '' };
    default: return { type };
  }
}

export const blank = (): Routine => ({ id: '', name: '', enabled: true, trigger: null, days: Array(7).fill(true), hours: null, steps: [] });

/** Minutes after midnight to and from what a time field holds ("09:05"). */
export const toClock = (m: number) => `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
export function fromClock(s: string): number | null {
  const m = /^(\d{1,2}):(\d{2})/.exec(s);
  if (!m) return null;
  const v = Number(m[1]) * 60 + Number(m[2]);
  return Number(m[1]) < 24 && Number(m[2]) < 60 ? v : null;
}

function days(on: readonly boolean[]): string {
  const key = on.map((d) => (d ? '1' : '0')).join('');
  if (key === '1111111') return 'every day';
  if (key === '1111100') return 'on weekdays';
  if (key === '0000011') return 'at weekends';
  return `on ${DAYS.filter((_, i) => on[i]).join(', ')}`;
}

const appWord = (exe: string) => exe.replace(/\.exe$/i, '');

/** "At 09:00 on weekdays", "When spotify opens, 18:00 to 23:00". */
export function describeTrigger(r: Pick<Routine, 'trigger' | 'days' | 'hours'>): string {
  const t = r.trigger;
  if (!t) return 'Runs when you start it';
  const everyDay = r.days.every(Boolean);
  if (t.type === 'time') return `At ${toClock(t.minute)} ${days(r.days)}`;
  const what = {
    appOpened: () => `When ${appWord((t as { exe: string }).exe)} opens`,
    appClosed: () => `When ${appWord((t as { exe: string }).exe)} closes`,
    pluggedIn: () => 'When plugged in',
    unplugged: () => 'When unplugged',
    batteryBelow: () => `When the battery falls below ${(t as { percent: number }).percent}%`,
    vexStarted: () => 'When VEX starts',
  }[t.type]();
  return [what, r.hours ? `${toClock(r.hours.from)} to ${toClock(r.hours.to)}` : '', everyDay ? '' : days(r.days)].filter(Boolean).join(', ');
}

export function describeStep(s: RoutineStep): string {
  switch (s.type) {
    case 'openApp': return s.name;
    case 'openPath': return s.path.split(/[\\/]/).filter(Boolean).pop() ?? s.path;
    case 'openLink': return s.url.replace(/^https?:\/\//i, '').replace(/^www\./i, '').split(/[/?#]/)[0] ?? s.url;
    case 'timer': return `${s.minutes} min timer`;
    case 'volume': return `volume ${s.percent}%`;
    case 'pauseMedia': return 'pause media';
    case 'playMedia': return 'resume media';
    case 'message': return `“${s.text}”`;
  }
}

export function runResult(r: Pick<RoutineRun, 'done' | 'problems'>): string {
  if (r.problems.length === 0) return 'Done';
  return `${r.done} of ${r.done + r.problems.length} steps done. ${r.problems.join(' ')}`;
}
