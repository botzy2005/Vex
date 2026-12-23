import { useEffect, useState, type ReactNode } from 'react';
import { useBackend } from '../backend/hooks';
import { formatBytes } from '../connect/transferFormat';
import type { LauncherPreview, LauncherRow } from '../shared/types';
import { FileGlyph } from './icons';

/** Moving quickly through the list must not open every file on the way. */
const SETTLE_MS = 90;

function when(ms: number): string {
  const d = new Date(ms);
  const today = new Date();
  const time = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (d.toDateString() === today.toDateString()) return `Today, ${time}`;
  return `${d.toLocaleDateString([], { day: 'numeric', month: 'short', year: d.getFullYear() === today.getFullYear() ? undefined : 'numeric' })}, ${time}`;
}

const WHAT: Partial<Record<LauncherRow['category'], string>> = { app: 'Application', setting: 'Windows Settings', web: 'Opens your browser', ai: 'Sent to your AI provider when you press Enter' };

/** There is something inside that can be shown large. */
export const canLook = (row: LauncherRow | undefined) => !!row?.available && (row.category === 'file' || row.category === 'folder' || row.category === 'clip');

/** What is inside a row, once the selection rests on it. */
function usePreview(row: LauncherRow, large: boolean): LauncherPreview | null {
  const backend = useBackend();
  const [got, setGot] = useState<{ key: string; preview: LauncherPreview | null } | null>(null);
  const looksInside = canLook(row) || (row.available && row.category === 'app');
  useEffect(() => {
    if (!looksInside) return;
    let live = true;
    const t = window.setTimeout(() => {
      backend
        .launcherPreview(row.target, large)
        .catch(() => null)
        .then((preview) => live && setGot({ key: row.key, preview }));
    }, SETTLE_MS);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
    // The key stands for the target, which is a new object after every search.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [backend, row.key, looksInside, large]);
  return looksInside && got?.key === row.key ? got.preview : null;
}

function factsOf(row: LauncherRow, p: LauncherPreview | null): Array<[string, string]> {
  const facts: Array<[string, string]> = [];
  if (p?.path) facts.push(['Where', p.path.slice(0, Math.max(p.path.lastIndexOf('\\'), p.path.lastIndexOf('/'))) || p.path]);
  if (p?.count != null) facts.push(['Inside', p.count === 1 ? '1 item' : `${p.count >= 5000 ? 'More than 5000' : p.count} items`]);
  if (p?.bytes != null) facts.push(['Size', formatBytes(p.bytes)]);
  if (p?.modified != null) facts.push([row.category === 'clip' ? 'Copied' : 'Changed', when(p.modified)]);
  return facts;
}

const Items = ({ p, most }: { p: LauncherPreview; most: number }) => (
  <ul className="lx-items">
    {p.items.slice(0, most).map((i) => <li key={i.name}><FileGlyph name={i.name} folder={!i.file} /><span>{i.name}</span></li>)}
    {(p.count ?? 0) > Math.min(most, p.items.length) && <li className="lx-rest">and {(p.count ?? 0) - Math.min(most, p.items.length)} more</li>}
  </ul>
);

/** What the selected row is, and what is inside it. Everything here is also in the row or its actions, so it is hidden from screen readers. */
export function Detail({ row, icon }: { row: LauncherRow; icon: ReactNode }) {
  const p = usePreview(row, false);
  const facts = factsOf(row, p);
  const inside = row.category !== 'app' && (p?.image || p?.text || !!p?.items.length);
  const a = row.target.type === 'command' ? row.target.action : null;
  const big = a?.type === 'calc' && row.available ? row.title : a?.type === 'time' ? row.title : null;
  return (
    <aside className="lx-detail" aria-hidden="true" data-testid="lx-detail">
      <div className="lx-face" key={`${row.key}${inside ? '+' : ''}`}>
        {inside ? (
          <div className="lx-inside" data-testid="lx-inside">{p?.image ? <img src={p.image} alt="" draggable={false} /> : p?.text ? <pre>{p.text}</pre> : p && <Items p={p} most={9} />}</div>
        ) : big ? (
          <div className="lx-bigicon lx-bignumber" data-long={big.length > 9 || undefined}>{big}</div>
        ) : (
          <div className="lx-bigicon" data-category={row.category}>{row.category === 'app' && p?.image ? <img src={p.image} alt="" draggable={false} /> : icon}</div>
        )}
        {row.category !== 'clip' && !big && <div className="lx-dtitle">{row.title}</div>}
        {facts.length > 0 ? (
          <dl>
            {facts.map(([k, v]) => (
              <div key={k}>
                <dt>{k}</dt>
                <dd title={v}>{v}</dd>
              </div>
            ))}
          </dl>
        ) : (
          !inside && <div className="lx-dsub">{row.available ? (big && a?.type === 'calc' ? a.expression : (WHAT[row.category] ?? row.subtitle)) : (row.reason ?? row.subtitle)}</div>
        )}
      </div>
    </aside>
  );
}

/** The same, as large as the launcher allows. The arrow keys still go through the results. */
export function Look({ row, icon, onClose }: { row: LauncherRow; icon: ReactNode; onClose(): void }) {
  const p = usePreview(row, true);
  const facts = factsOf(row, p);
  return (
    <section className="lx-look" aria-label={`Preview of ${row.title}`} data-testid="lx-look">
      <div className="lx-face" key={row.key}>
        <div className="lx-inside" data-testid="lx-look-inside">
          {p?.image ? <img src={p.image} alt="" draggable={false} /> : p?.text ? <pre id="lx-look-text">{p.text}</pre> : p?.items.length ? <Items p={p} most={40} /> : <div className="lx-bigicon">{icon}<span className="lx-dsub">{p ? 'There is nothing to show inside.' : ''}</span></div>}
        </div>
        <div className="lx-look-foot">
          <strong>{row.category === 'clip' ? 'Copied' : row.title}</strong>
          {facts.map(([k, v]) => <span key={k} title={v}>{v}</span>)}
          <button type="button" className="lx-btn" tabIndex={-1} onMouseDown={(e) => e.preventDefault()} onClick={onClose}>Back to the results</button>
        </div>
      </div>
    </section>
  );
}
