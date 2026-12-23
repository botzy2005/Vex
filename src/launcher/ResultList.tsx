import { type ReactNode, type RefObject, useLayoutEffect, useRef } from 'react';
import { FolderIcon } from '../island/icons';
import type { LauncherAiInfo, LauncherRow } from '../shared/types';
import { enterLabel } from './actions';
import { kindLabel, StarIcon } from './icons';
import { matches } from './match';

const MOVE_MS = 170;
/** Rows whose title is made up by VEX and not found by its letters. */
const plain = (row: LauncherRow) => row.category === 'ai' || row.category === 'web' || (row.target.type === 'command' && ['calc', 'time', 'date', 'fill', 'timer', 'note'].includes(row.target.action.type));

function Title({ row, query }: { row: LauncherRow; query: string }) {
  const found = plain(row) ? [] : matches(row.title, query);
  if (!found.length) return <>{row.title}</>;
  const out: ReactNode[] = [];
  let at = 0;
  for (const [a, b] of found) out.push(row.title.slice(at, a), <mark key={a}>{row.title.slice(a, (at = b))}</mark>);
  return <>{out}{row.title.slice(at)}</>;
}

export interface ResultListProps {
  rows: LauncherRow[];
  /** What the rows were found with. */
  query: string;
  selected: number;
  ai: LauncherAiInfo | null;
  /** No movement at all. */
  still: boolean;
  /** Show the number that runs each of the first rows with Ctrl. */
  numbers: boolean;
  scroller: RefObject<HTMLDivElement | null>;
  icon(row: LauncherRow): ReactNode;
  onSelect(i: number): void;
  onRun(row: LauncherRow, reveal?: boolean): void;
  onPin(row: LauncherRow): void;
}

/**
 * The found rows. Rows that stay glide to their new place, new ones fade in, and one highlight travels between them, so
 * the eye can follow what changed. Only transforms and opacity move.
 */
export function ResultList({ rows, query, selected, ai, still, numbers, scroller, icon, onSelect, onRun, onPin }: ResultListProps) {
  const glide = useRef<HTMLDivElement>(null);
  const tops = useRef(new Map<string, number>());
  const before = useRef<LauncherRow[]>(rows);

  useLayoutEffect(() => {
    const list = scroller.current;
    const mark = glide.current;
    if (!list || !mark) return;
    const changed = before.current !== rows;
    before.current = rows;
    const quiet = still || window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (changed) {
      const now = new Map<string, number>();
      for (const el of list.querySelectorAll<HTMLElement>('[data-key]')) {
        const key = el.dataset.key!;
        now.set(key, el.offsetTop);
        const was = tops.current.get(key);
        if (!quiet && was !== undefined && was !== el.offsetTop) el.animate([{ transform: `translateY(${was - el.offsetTop}px)` }, { transform: 'none' }], { duration: MOVE_MS, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' });
      }
      tops.current = now;
    }
    const row = list.querySelector<HTMLElement>(`[data-index="${selected}"]`);
    // with other results the highlight belongs to another row: it is there at once
    mark.toggleAttribute('data-jump', changed || quiet);
    mark.style.opacity = row ? '1' : '0';
    if (row) {
      const entry = row.parentElement!; // the row's own offset is inside it
      mark.style.transform = `translateY(${entry.offsetTop + row.offsetTop}px)`;
      mark.style.height = `${row.offsetHeight}px`;
    }
  }, [rows, selected, still, scroller]);

  return (
    <>
      <div className="lx-glide" ref={glide} aria-hidden data-testid="lx-glide" />
      {rows.map((row, i) => (
        <div key={row.key} data-key={row.key} className="lx-entry" style={{ animationDelay: `${Math.min(i, 8) * 14}ms` }}>
          {(i === 0 || rows[i - 1].section !== row.section) && (
            <div className="lx-section" data-testid="lx-section" role="presentation">
              {row.section}
            </div>
          )}
          <div
            id={`lx-row-${i}`}
            role="option"
            aria-selected={i === selected}
            aria-disabled={!row.available}
            className="lx-row"
            data-testid="lx-row"
            data-index={i}
            data-category={row.category}
            data-selected={i === selected}
            data-available={row.available}
            onMouseMove={() => i !== selected && onSelect(i)}
            onClick={() => onRun(row)}
          >
            <span className="lx-icon" data-category={row.category}>
              {icon(row)}
            </span>
            <span className="lx-text">
              <span className="lx-title" data-calc={row.target.type === 'command' && row.target.action.type === 'calc' ? '1' : undefined}>
                <Title row={row} query={query} />
              </span>
              <span className="lx-sub">{row.available ? row.subtitle : (row.reason ?? row.subtitle)}</span>
            </span>
            {row.category === 'ai' && ai && <span className="lx-chip" data-testid="lx-ai-chip">{ai.provider} · {ai.model || 'no model'}</span>}
            {kindLabel(row) && <span className="lx-chip lx-kind">{kindLabel(row)}</span>}
            {row.pinned && <span className="lx-pinmark" title="Pinned"><StarIcon filled /></span>}
            {/* Pointer shortcuts only: the option itself is what keyboards and screen readers use, and these actions
                have keys (Ctrl+P, Shift+Enter) listed in the actions menu, so these are plain clickable marks, outside the tab order and the accessibility tree. */}
            {row.category === 'app' && (
              <span
                className="lx-act"
                aria-hidden="true"
                data-testid="lx-pin"
                title={row.pinned ? 'Unpin' : 'Pin'}
                onClick={(e) => {
                  e.stopPropagation();
                  onPin(row);
                }}
              >
                <StarIcon filled={row.pinned} />
              </span>
            )}
            {(row.category === 'file' || row.category === 'folder') && (
              <span
                className="lx-act"
                aria-hidden="true"
                title="Show in folder"
                data-testid="lx-reveal"
                onClick={(e) => {
                  e.stopPropagation();
                  onRun(row, true);
                }}
              >
                <FolderIcon width={15} height={15} />
              </span>
            )}
            {numbers && i < 9 ? (
              <span className="lx-number" aria-hidden="true" data-testid="lx-number"><kbd>{i + 1}</kbd></span>
            ) : (
              <span className="lx-enter" aria-hidden="true" data-testid={i === selected ? 'lx-enter' : undefined}>
                {enterLabel(row)} <kbd>↵</kbd>
              </span>
            )}
          </div>
        </div>
      ))}
    </>
  );
}
