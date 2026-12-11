/**
 * VEX component primitives: thin React wrappers over src/styles/components.css. They carry no state of their own, so
 * the existing surfaces can adopt them one stage at a time without behaviour changes.
 */
import type { ButtonHTMLAttributes, CSSProperties, InputHTMLAttributes, ReactNode } from 'react';

type Size = 'sm' | 'md';

export function Button({
  variant = 'secondary',
  size = 'md',
  icon,
  children,
  type = 'button',
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: 'primary' | 'secondary' | 'quiet' | 'danger'; size?: Size; icon?: ReactNode }) {
  return (
    <button type={type} className="vx-btn" data-variant={variant} data-size={size} {...rest}>
      {icon}
      {children}
    </button>
  );
}

/** An icon-only button. `label` is required: it is the accessible name and the tooltip. */
export function IconButton({
  label,
  size = 'md',
  active,
  tipSide,
  children,
  type = 'button',
  ...rest
}: Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'aria-label'> & { label: string; size?: Size; active?: boolean; tipSide?: 'top' | 'bottom'; children: ReactNode }) {
  return (
    <button type={type} className="vx-icon-btn" aria-label={label} data-tip={label} data-tip-side={tipSide} data-size={size} data-active={active || undefined} aria-pressed={active} {...rest}>
      {children}
    </button>
  );
}

export function Card({ title, sub, tone, interactive, children }: { title?: ReactNode; sub?: ReactNode; tone?: 'fill'; interactive?: boolean; children?: ReactNode }) {
  return (
    <div className="vx-card" data-tone={tone} data-interactive={interactive || undefined}>
      {title && <p className="vx-card-title">{title}</p>}
      {sub && <p className="vx-card-sub">{sub}</p>}
      {children}
    </div>
  );
}

/** Icon, one line, at most one action. */
export function EmptyState({ icon, title, body, action, testId }: { icon?: ReactNode; title: ReactNode; body?: ReactNode; action?: ReactNode; testId?: string }) {
  return (
    <div className="vx-empty" role="status" data-testid={testId}>
      {icon && <span className="vx-empty-icon" aria-hidden>{icon}</span>}
      <p className="vx-empty-title">{title}</p>
      {body && <p className="vx-empty-body">{body}</p>}
      {action}
    </div>
  );
}

export function Spinner({ size = 'md', label = 'Loading' }: { size?: Size; label?: string }) {
  return <span className="vx-spinner" data-size={size} role="progressbar" aria-label={label} />;
}

const clamp01 = (v: number) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);

/** `value` 0..1, or null for indeterminate. Animated with a transform only. */
export function ProgressBar({ value, tone, hairline, label }: { value: number | null; tone?: 'ok' | 'danger'; hairline?: boolean; label?: string }) {
  const v = value === null ? null : clamp01(value);
  return (
    <div
      className="vx-progress"
      data-tone={tone}
      data-size={hairline ? 'hairline' : undefined}
      data-indeterminate={v === null || undefined}
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={v === null ? undefined : Math.round(v * 100)}
      style={{ '--value': v ?? 0 } as CSSProperties}
    >
      <i />
    </div>
  );
}

export function ProgressRing({ value, size = 22, stroke = 2.5, label }: { value: number; size?: number; stroke?: number; label?: string }) {
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const v = clamp01(value);
  return (
    <svg className="vx-ring" width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(v * 100)} style={{ '--ring-stroke': stroke } as CSSProperties}>
      <circle className="vx-ring-track" cx={size / 2} cy={size / 2} r={r} />
      <circle className="vx-ring-value" cx={size / 2} cy={size / 2} r={r} strokeDasharray={c} strokeDashoffset={c * (1 - v)} transform={`rotate(-90 ${size / 2} ${size / 2})`} />
    </svg>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="vx-kbd">{children}</kbd>;
}

export function Count({ n, label }: { n: number; label?: string }) {
  return <span className="vx-count" aria-label={label}>{n > 99 ? '99+' : n}</span>;
}

export function SearchField({ icon, ...rest }: InputHTMLAttributes<HTMLInputElement> & { icon?: ReactNode }) {
  return (
    <label className="vx-field">
      {icon}
      <input type="search" {...rest} />
    </label>
  );
}

export function Toast({ tone, children, action }: { tone?: 'danger'; children: ReactNode; action?: ReactNode }) {
  return (
    <div className="vx-toast" data-tone={tone} role={tone === 'danger' ? 'alert' : 'status'}>
      <span style={{ flex: 1, minWidth: 0 }}>{children}</span>
      {action}
    </div>
  );
}
