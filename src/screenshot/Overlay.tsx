import { useEffect, useRef, useState } from 'react';
import { useBackend } from '../backend/hooks';
import { MIN_DRAG, normBox, type Box } from './model';

/**
 * The selection layer shown over one display while choosing a region. The picture itself was frozen
 * natively when the shortcut was pressed, so this page only reports where the user dragged.
 */
export function Overlay() {
  const backend = useBackend();
  const query = new URLSearchParams(location.search);
  const monitor = Number(query.get('i') ?? '0') || 0;
  /** The area is for VEX Lens, not a screenshot. */
  const lens = query.has('lens');
  const [box, setBox] = useState<Box | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const busy = useRef(false);
  const finishRef = useRef<(b: Box, a: { x: number; y: number }, z: { x: number; y: number }) => Promise<void>>(async () => {});

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') void backend.screenshotRegionCancel();
      if (e.key === 'Enter' && !busy.current && !start.current) {
        const all = { x: innerWidth, y: innerHeight };
        void finishRef.current({ x: 0, y: 0, w: all.x, h: all.y }, { x: 0, y: 0 }, all);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [backend]);

  const dpr = window.devicePixelRatio || 1;

  const finish = async (b: Box, a: { x: number; y: number }, z: { x: number; y: number }) => {
    if (b.w < MIN_DRAG || b.h < MIN_DRAG) {
      setBox(null);
      setHint('Drag to draw a rectangle');
      return;
    }
    busy.current = true;
    try {
      await backend.screenshotRegionSelect(monitor, a.x, a.y, z.x, z.y);
    } catch (e) {
      busy.current = false;
      setBox(null);
      setHint(String(e instanceof Error ? e.message : e));
    }
  };

  finishRef.current = finish;

  return (
    <div
      className="ov"
      data-testid="overlay"
      data-monitor={monitor}
      data-lens={lens || undefined}
      data-selecting={!!box}
      onPointerDown={(e) => {
        if (e.button === 2) return void backend.screenshotRegionCancel();
        if (e.button !== 0 || busy.current) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        start.current = { x: e.clientX, y: e.clientY };
        setHint(null);
        setBox({ x: e.clientX, y: e.clientY, w: 0, h: 0 });
      }}
      onPointerMove={(e) => {
        if (start.current) setBox(normBox(start.current, { x: e.clientX, y: e.clientY }));
      }}
      onPointerUp={(e) => {
        const a = start.current;
        start.current = null;
        if (!a || busy.current) return;
        const z = { x: e.clientX, y: e.clientY };
        void finish(normBox(a, z), a, z);
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {!box && (
        <div className="ov-hint" data-testid="overlay-hint">
          {hint ?? `${lens ? 'Select what you want to look at' : 'Drag to select an area'}  ·  Enter for the whole screen  ·  Esc to cancel`}
        </div>
      )}
      {box && (
        <>
          <div className="ov-sel" data-testid="overlay-selection" style={{ left: box.x, top: box.y, width: box.w, height: box.h }} />
          <div className="ov-size" data-testid="overlay-size" style={{ left: box.x, top: Math.max(0, box.y - 26) }}>
            {Math.round(box.w * dpr)} × {Math.round(box.h * dpr)}
          </div>
        </>
      )}
    </div>
  );
}
