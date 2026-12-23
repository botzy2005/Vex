import { type PointerEvent, useCallback, useEffect, useRef, useState } from 'react';
import { useBackend, useSettings } from '../backend/hooks';
import { LensIcon } from '../island/icons';
import { CropIcon } from './icons';
import { MIN_DRAG, normBox, type Box, type Pt } from './model';

/**
 * The selection layer shown over one display while choosing a region. The picture itself was frozen
 * natively when the shortcut was pressed, so this page only reports where the user dragged or which window was picked.
 */
export function Overlay() {
  const backend = useBackend();
  const { settings } = useSettings();
  const query = new URLSearchParams(location.search);
  const monitor = Number(query.get('i') ?? '0') || 0;
  /** The area is for VEX Lens, not a screenshot. */
  const lens = query.has('lens');
  const [box, setBox] = useState<Box | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Windows on this display, front to back, and the one that is marked. */
  const [windows, setWindows] = useState<Box[]>([]);
  const [marked, setMarked] = useState<{ index: number; byKey: boolean } | null>(null);
  /** The hint makes room when the pointer comes close. */
  const [low, setLow] = useState(false);
  const [done, setDone] = useState(false);
  const start = useRef<Pt | null>(null);
  const dpr = window.devicePixelRatio || 1;

  useEffect(() => {
    backend.screenshotWindows(monitor).then(setWindows, () => setWindows([])); // picking a window is an extra: dragging works without it
  }, [backend, monitor]);

  const choose = useCallback(async (f: () => Promise<void>) => {
    setDone(true);
    try {
      await f();
    } catch (e) {
      setDone(false);
      setBox(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);
  const area = (a: Pt, z: Pt) => choose(() => backend.screenshotRegionSelect(monitor, a.x, a.y, z.x, z.y));
  const pick = (index: number) => choose(() => backend.screenshotRegionWindow(monitor, index));

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') return void backend.screenshotRegionCancel();
      if (done || start.current) return;
      if (e.key === 'Tab') {
        e.preventDefault();
        const n = windows.length;
        if (n) setMarked((m) => ({ index: m?.byKey ? (m.index + (e.shiftKey ? n - 1 : 1)) % n : 0, byKey: true }));
      }
      if (e.key === 'Enter') void (marked?.byKey ? pick(marked.index) : area({ x: 0, y: 0 }, { x: innerWidth, y: innerHeight }));
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const move = (e: PointerEvent) => {
    const p = { x: e.clientX, y: e.clientY };
    const a = start.current;
    if (a) {
      const b = normBox(a, p);
      if (box || b.w >= MIN_DRAG || b.h >= MIN_DRAG) setBox(b);
      return;
    }
    setLow(p.y < 110 && Math.abs(p.x - innerWidth / 2) < 340);
    const index = windows.findIndex((w) => p.x >= w.x && p.y >= w.y && p.x < w.x + w.w && p.y < w.y + w.h);
    setMarked((m) => (index < 0 ? null : m?.index === index && !m.byKey ? m : { index, byKey: false }));
  };
  const up = (e: PointerEvent) => {
    const a = start.current;
    start.current = null;
    if (!a || done) return;
    const z = { x: e.clientX, y: e.clientY };
    const b = normBox(a, z);
    if (b.w >= MIN_DRAG && b.h >= MIN_DRAG) return void area(a, z);
    setBox(null);
    if (!box && marked) return void pick(marked.index);
    setError('Drag to draw a rectangle');
  };

  const shown = box ?? (marked && windows[marked.index]) ?? null;
  /** A window that fills the display is only framed: with nothing dark around it, it would look as if the layer had gone. */
  const fills = !box && !!shown && shown.w >= innerWidth * 0.98 && shown.h >= innerHeight * 0.94;
  const above = shown ? shown.y - 32 : 0;
  return (
    <div
      className="ov"
      data-testid="overlay"
      data-monitor={monitor}
      data-lens={lens || undefined}
      data-motion={settings?.appearance.motion ?? 'normal'}
      data-selecting={!!shown && !fills}
      data-done={done || undefined}
      onPointerDown={(e) => {
        if (e.button === 2) return void backend.screenshotRegionCancel();
        if (e.button !== 0 || done) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        start.current = { x: e.clientX, y: e.clientY };
        setError(null);
      }}
      onPointerMove={move}
      onPointerUp={up}
      onContextMenu={(e) => e.preventDefault()}
    >
      {shown && (
        <>
          <div className="ov-sel" data-testid={box ? 'overlay-selection' : 'overlay-window'} data-kind={box ? 'area' : 'window'} data-fills={fills || undefined} style={{ left: shown.x, top: shown.y, width: shown.w, height: shown.h }}><b /></div>
          <div className="ov-size" data-testid="overlay-size" style={{ left: Math.max(fills ? 22 : 6, Math.min(shown.x, innerWidth - 110)), top: above >= 6 ? above : shown.y + (fills ? 22 : 10) }}>
            {Math.round(shown.w * dpr)} × {Math.round(shown.h * dpr)}
          </div>
        </>
      )}
      {!box && (
        <div className="ov-hint" data-testid="overlay-hint" data-low={low || undefined} role={error ? 'alert' : 'status'}>
          {lens ? <LensIcon width={16} height={16} /> : <CropIcon width={16} height={16} />}
          <span className="ov-main">{error ?? (lens ? 'Select what you want to look at' : 'Drag to select an area')}</span>
          {windows.length > 0 && <span><kbd>Click</kbd> a window</span>}
          <span><kbd>Enter</kbd> {marked?.byKey ? 'this window' : 'whole screen'}</span>
          <span><kbd>Esc</kbd> cancel</span>
        </div>
      )}
    </div>
  );
}
