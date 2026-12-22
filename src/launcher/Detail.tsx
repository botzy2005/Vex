import { useEffect, useState, type ReactNode } from 'react';
import { useBackend } from '../backend/hooks';
import { formatBytes } from '../connect/transferFormat';
import type { LauncherPreview, LauncherRow } from '../shared/types';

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

/** What the selected row is, and what is inside it. Everything here is also in the row or its actions, so it is hidden from screen readers. */
export function Detail({ row, icon }: { row: LauncherRow; icon: ReactNode }) {
  const backend = useBackend();
  const [got, setGot] = useState<{ key: string; preview: LauncherPreview | null } | null>(null);
  const looksInside = row.available && (row.category === 'app' || row.category === 'file' || row.category === 'folder' || row.category === 'clip');

  useEffect(() => {
    if (!looksInside) return;
    let live = true;
    const t = window.setTimeout(() => {
      backend
        .launcherPreview(row.target)
        .catch(() => null)
        .then((preview) => live && setGot({ key: row.key, preview }));
    }, SETTLE_MS);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
    // The key stands for the target, which is a new object after every search.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [backend, row.key, looksInside]);

  const p = looksInside && got?.key === row.key ? got.preview : null;
  const facts: Array<[string, string]> = [];
  if (p?.path) facts.push(['Where', p.path.slice(0, Math.max(p.path.lastIndexOf('\\'), p.path.lastIndexOf('/'))) || p.path]);
  if (p?.bytes != null) facts.push(['Size', formatBytes(p.bytes)]);
  if (p?.modified != null) facts.push([row.category === 'clip' ? 'Copied' : 'Changed', when(p.modified)]);

  const inside = row.category !== 'app' && (p?.image || p?.text);
  return (
    <aside className="lx-detail" aria-hidden="true" data-testid="lx-detail">
      {inside ? (
        <div className="lx-inside" data-testid="lx-inside">{p?.image ? <img src={p.image} alt="" draggable={false} /> : <pre>{p?.text}</pre>}</div>
      ) : (
        <div className="lx-bigicon" data-category={row.category}>{row.category === 'app' && p?.image ? <img src={p.image} alt="" draggable={false} /> : icon}</div>
      )}
      {row.category !== 'clip' && <div className="lx-dtitle">{row.title}</div>}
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
        !inside && <div className="lx-dsub">{row.available ? (WHAT[row.category] ?? row.subtitle) : (row.reason ?? row.subtitle)}</div>
      )}
    </aside>
  );
}
