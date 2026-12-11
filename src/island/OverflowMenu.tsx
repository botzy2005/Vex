import { useEffect, useRef, useState } from 'react';
import { MoreIcon, PowerIcon } from './icons';

/**
 * The expanded island's "More" menu. It holds Quit, so a stray click on the header can no longer close VEX
 * (Quit is also in the tray menu). Opens on click, closes on Escape, an outside click, choosing an item, or when the
 * island collapses (the component unmounts with the header).
 */
export function OverflowMenu({ onQuit }: { onQuit(): void }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const first = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    first.current?.focus();
    const onDown = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    // Capture phase: Escape closes the menu before it reaches the island (which would collapse).
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopImmediatePropagation();
        setOpen(false);
      }
    };
    window.addEventListener('pointerdown', onDown, true);
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('pointerdown', onDown, true);
      window.removeEventListener('keydown', onKey, true);
    };
  }, [open]);

  return (
    <div className="overflow" ref={root}>
      <button
        type="button"
        className="vx-icon-btn"
        data-size="sm"
        aria-label="More"
        data-tip={open ? undefined : 'More'}
        data-tip-align="end"
        aria-haspopup="menu"
        aria-expanded={open}
        data-active={open || undefined}
        data-testid="btn-more"
        onClick={() => setOpen((o) => !o)}
      >
        <MoreIcon width={15} height={15} />
      </button>
      {open && (
        <div className="overflow-menu" role="menu" aria-label="More" data-testid="overflow-menu">
          <button
            ref={first}
            type="button"
            role="menuitem"
            className="overflow-item"
            data-testid="btn-quit"
            onClick={() => {
              setOpen(false);
              onQuit();
            }}
          >
            <PowerIcon width={14} height={14} />
            Quit VEX
          </button>
        </div>
      )}
    </div>
  );
}
