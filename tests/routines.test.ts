import { describe, expect, it } from 'vitest';
import { blank, describeStep, describeTrigger, fromClock, newStep, newTrigger, runResult, STEPS, toClock, TRIGGERS } from '../src/settings/routines';
import { pickStatus } from '../src/island/status';

const days = (s: string) => [...s].map((c) => c === '1');

describe('routines', () => {
  it('says in words when a routine starts', () => {
    const r = blank();
    expect(describeTrigger(r)).toBe('Runs when you start it');
    expect(describeTrigger({ ...r, trigger: { type: 'time', minute: 545 } })).toBe('At 09:05 every day');
    expect(describeTrigger({ ...r, trigger: { type: 'time', minute: 0 }, days: days('1111100') })).toBe('At 00:00 on weekdays');
    expect(describeTrigger({ ...r, trigger: { type: 'time', minute: 60 }, days: days('0000011') })).toBe('At 01:00 at weekends');
    expect(describeTrigger({ ...r, trigger: { type: 'appOpened', exe: 'spotify.exe' }, days: days('1010000'), hours: { from: 1080, to: 1380 } })).toBe('When spotify opens, 18:00 to 23:00, on Mon, Wed');
    expect(describeTrigger({ ...r, trigger: { type: 'batteryBelow', percent: 20 } })).toBe('When the battery falls below 20%');
  });

  it('every trigger and step on the menus can be made and described', () => {
    for (const t of TRIGGERS) expect(describeTrigger({ ...blank(), trigger: newTrigger(t.value) })).not.toContain('undefined');
    for (const s of STEPS) expect(newStep(s.value).type).toBe(s.value);
    expect(describeStep({ type: 'openPath', path: 'D:\\Study\\Plan.docx' })).toBe('Plan.docx');
    expect(describeStep({ type: 'openLink', url: 'https://www.example.com/a?b' })).toBe('example.com');
  });

  it('reads and writes times', () => {
    for (const m of [0, 59, 60, 1439]) expect(fromClock(toClock(m))).toBe(m);
    for (const s of ['', '24:00', '10:60', 'x']) expect(fromClock(s)).toBeNull();
  });

  it('says how a run went', () => {
    expect(runResult({ done: 2, problems: [] })).toBe('Done');
    expect(runResult({ done: 1, problems: ['Notion: gone.'] })).toBe('1 of 2 steps done. Notion: gone.');
  });

  it("shows a routine's line on the island even with widget statuses off", () => {
    const widget = { kind: 'countdown', label: 'Tea', detail: null, priority: 9 };
    const routine = { kind: 'routine', label: 'Break', detail: null, priority: 3 };
    expect(pickStatus([widget, routine], false)).toBe(routine);
    expect(pickStatus([widget, routine], true)).toBe(widget);
    expect(pickStatus([widget], false)).toBeNull();
  });
});
