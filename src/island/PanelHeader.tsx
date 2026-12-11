import type { ReactNode } from 'react';

/**
 * The one header every expanded panel uses: title, an optional quiet detail (count, state), then the panel's actions
 * on the right. Actions that cannot do anything right now are left out rather than shown disabled.
 */
export function PanelHeader({ title, meta, actions, testId, titleTestId }: { title: string; meta?: ReactNode; actions?: ReactNode; testId?: string; titleTestId?: string }) {
  return (
    <header className="panel-head" data-testid={testId}>
      <h2 className="panel-title" title={title} data-testid={titleTestId}>{title}</h2>
      {meta !== undefined && meta !== null && meta !== false && <span className="panel-meta">{meta}</span>}
      <span className="grow" />
      {actions && <div className="panel-actions">{actions}</div>}
    </header>
  );
}
