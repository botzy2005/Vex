/**
 * Design-system gallery: every token role and component primitive under all six appearance presets.
 * Development only (served by `npm run dev` at /design.html); it is not part of the production build or the installer.
 */
import { StrictMode, type CSSProperties } from 'react';
import { createRoot } from 'react-dom/client';
import '../styles/tokens.css';
import '../styles/components.css';
import './design.css';
import { PRESETS } from '../settings/presets';
import { onAccent, readableAccent } from '../island/accent';
import { Button, Card, Count, EmptyState, IconButton, Kbd, ProgressBar, ProgressRing, SearchField, Spinner, Toast } from '../shared/ui/primitives';

const Icon = ({ d }: { d: string }) => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    <path d={d} />
  </svg>
);
const MUSIC = 'M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zm12-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0z';
const BELL = 'M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10 21h4';
const SEARCH = 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-3.5-3.5';
const MORE = 'M5 12h.01M12 12h.01M19 12h.01';

const ROLES = ['--vex-bg', '--vex-surface', '--vex-elevated', '--vex-text', '--vex-text-dim', '--vex-text-faint', '--accent', '--vex-danger', '--vex-ok', '--vex-warn', '--vex-info', '--vex-record'];
const SIZES = [['hero', 'fs-hero'], ['3xl', 'fs-3xl'], ['2xl', 'fs-2xl'], ['xl', 'fs-xl'], ['lg', 'fs-lg'], ['md', 'fs-md'], ['sm', 'fs-sm'], ['xs', 'fs-xs'], ['2xs', 'fs-2xs']];

function Panel({ id, name, theme, accent: chosen }: { id: string; name: string; theme: 'dark' | 'light'; accent: string }) {
  const accent = readableAccent(chosen, theme);
  return (
    <section className="ds-panel vx" data-theme={theme} data-testid={`ds-${id}`} style={{ '--accent': accent, '--on-accent': onAccent(accent) } as CSSProperties}>
      <header className="ds-head">
        <h2>{name}</h2>
        <span className="ds-meta vx-num">{theme} · {accent}</span>
      </header>
      <div className="ds-swatches">
        {ROLES.map((r) => (
          <span key={r} className="ds-swatch" title={r} style={{ background: `var(${r})` }} />
        ))}
      </div>
      <div className="ds-type">
        {SIZES.slice(2).map(([label, token]) => (
          <span key={token} style={{ fontSize: `var(--${token})` }}>
            {label} <em className="vx-num">12:45 · 64%</em>
          </span>
        ))}
      </div>
      <div className="ds-row">
        <Button variant="primary">Accept</Button>
        <Button>Open</Button>
        <Button variant="quiet">Later</Button>
        <Button variant="danger" size="sm">Remove</Button>
        <Button disabled size="sm">Disabled</Button>
      </div>
      <div className="ds-row">
        <IconButton label="Music" active><Icon d={MUSIC} /></IconButton>
        <IconButton label="Notifications"><Icon d={BELL} /></IconButton>
        <IconButton label="More" size="sm"><Icon d={MORE} /></IconButton>
        <Kbd>Ctrl</Kbd><Kbd>Alt</Kbd><Kbd>I</Kbd>
        <Count n={3} label="3 unread" />
        <Spinner size="sm" />
        <ProgressRing value={0.68} label="Timer" />
      </div>
      <ProgressBar value={0.42} label="Transfer" />
      <ProgressBar value={1} tone="ok" hairline label="Done" />
      <ProgressBar value={null} label="Waiting" />
      <SearchField icon={<Icon d={SEARCH} />} placeholder="Search copied text" />
      <Card title="holiday-2026.jpg" sub="Received from Pixel · 4.2 MB" />
      <EmptyState icon={<Icon d={BELL} />} title="No notifications" body="New notifications from Windows appear here." action={<Button size="sm">Open settings</Button>} />
      <Toast tone="danger" action={<Button variant="quiet" size="sm">Retry</Button>}>Could not reach the phone.</Toast>
    </section>
  );
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <main className="ds">
      {PRESETS.map((p) => (
        <Panel key={p.id} id={p.id} name={p.name} theme={p.look.theme === 'light' ? 'light' : 'dark'} accent={p.look.customAccent} />
      ))}
    </main>
  </StrictMode>,
);
