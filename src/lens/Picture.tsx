import { type CSSProperties, type PointerEvent, useMemo, useRef, useState } from 'react';
import type { Area, LensCodeAt, LensFound, LensView } from '../shared/types';
import { QrIcon } from './icons';
import { bars, codeText, lineOf, type Pick, wordAt, wordNear } from './model';

const at = (a: Area) => ({ left: `${a.x * 100}%`, top: `${a.y * 100}%`, width: `${a.w * 100}%`, height: `${a.h * 100}%` }) as CSSProperties;
const clamp = (v: number) => Math.min(1, Math.max(0, v));
/** A drag shorter than this many pixels is a click. */
const CLICK = 6;

export interface PictureProps {
  view: LensView;
  found: LensFound | null;
  small: boolean;
  pick: Pick | null;
  area: Area | null;
  onPick(p: Pick | null): void;
  onArea(a: Area | null): void;
  onCode(c: LensCodeAt): void;
}

/** The picture, with its text to select, its codes to press, and room to draw around something else. */
export function Picture({ view, found, small, pick, area, onPick, onArea, onCode }: PictureProps) {
  const canvas = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number; word: number; reached: number } | null>(null);
  const [overText, setOverText] = useState(false);
  const words = found?.words ?? [];
  const lines = useMemo(() => (words.length ? bars(words, { a: 0, b: words.length - 1 }) : []), [words]);

  const point = (e: PointerEvent) => {
    const r = canvas.current!.getBoundingClientRect();
    return { x: clamp((e.clientX - r.left) / r.width), y: clamp((e.clientY - r.top) / r.height), w: r.width, h: r.height };
  };
  const hit = (p: ReturnType<typeof point>) => wordAt(words, p.x, p.y, 4 / p.w, 3 / p.h);

  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || (e.target as Element).closest('button')) return;
    const p = point(e);
    const word = hit(p);
    drag.current = { x: p.x, y: p.y, word, reached: word };
    e.currentTarget.setPointerCapture(e.pointerId);
    onArea(null);
    if (word < 0) return onPick(null);
    // a second click on a word takes its line
    onPick(pick && pick.a === word && pick.b === word ? lineOf(words, word) : { a: word, b: word });
  };
  const move = (e: PointerEvent) => {
    const p = point(e);
    const d = drag.current;
    if (!d) return setOverText(hit(p) >= 0);
    if (d.word >= 0) {
      const b = wordNear(words, p.x, p.y);
      // only when it gets to another word: a hand is never still, and a click on a whole line must stay one
      if (b !== d.reached) onPick({ a: d.word, b: (d.reached = b) });
      return;
    }
    const box = { x: Math.min(d.x, p.x), y: Math.min(d.y, p.y), w: Math.abs(d.x - p.x), h: Math.abs(d.y - p.y) };
    onArea(box.w * p.w >= CLICK && box.h * p.h >= CLICK ? box : null);
  };
  const up = () => void (drag.current = null);

  return (
    <figure className="ln-picture" data-small={small || undefined} data-reading={!found || undefined}>
      <div ref={canvas} className="ln-canvas" data-testid="lens-canvas" data-text={overText || undefined} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
        <img src={view.image} draggable={false} alt={`Selected area, ${view.width} by ${view.height} pixels`} data-testid="lens-picture" />
        {/* the same text is in the text section, which is what a keyboard or a screen reader uses */}
        <div className="ln-marks" aria-hidden key={view.id} data-picked={!!pick || !!area || undefined}>
          {lines.map((l, i) => <i key={i} className="ln-line" style={{ ...at(l), animationDelay: `${Math.min(i * 28, 420)}ms` }} />)}
          {pick && bars(words, pick).map((l, i) => <i key={i} className="ln-picked" data-testid="lens-picked" style={at(l)} />)}
        </div>
        {area && <div className="ln-area" data-testid="lens-area" style={at(area)}><b /></div>}
        {found?.codes.map((c, i) => (
          <button key={i} type="button" className="ln-mark" data-testid="lens-code-mark" style={at(c.area)} aria-label={`${c.type === 'link' ? 'Open' : 'Copy'} the QR code: ${codeText(c).title}`} onClick={() => onCode(c)}><span><QrIcon /></span></button>
        ))}
      </div>
    </figure>
  );
}
