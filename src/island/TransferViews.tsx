import { useState } from 'react';
import { useBackend } from '../backend/hooks';
import type { ConnectTransfer } from '../shared/types';
import { formatBytes, formatEta, formatSpeed, headline, isOpen, percent, titleOf } from '../connect/transferFormat';
import { ArrowDownIcon, ArrowUpIcon, CheckIcon, CrossIcon, FolderIcon, NoEntryIcon, TransferIcon } from './icons';
import { compactText, directionText, fileKind, type CompactKind, type IslandModel } from './transfers';
import { PanelHeader } from './PanelHeader';
import { Button, EmptyState } from '../shared/ui/primitives';

function Glyph({ kind, direction }: { kind: CompactKind; direction: ConnectTransfer['direction'] }) {
  const p = { width: 15, height: 15 };
  if (kind === 'done') return <CheckIcon {...p} />;
  if (kind === 'failed') return <CrossIcon {...p} />;
  if (kind === 'cancelled' || kind === 'declined') return <NoEntryIcon {...p} />;
  // `send` is PC to phone (leaving this PC); `receive` arrives here.
  return direction === 'send' ? <ArrowUpIcon {...p} /> : <ArrowDownIcon {...p} />;
}

/** The collapsed island while a transfer is going on or has just ended. */
export function CompactTransfer({ model, current }: { model: IslandModel; current: ConnectTransfer }) {
  const text = compactText(current);
  const more = model.open.length;
  return (
    <div className="v compact transfer-compact" data-testid="view-transfer" data-kind={text.kind} data-direction={current.direction} title={headline(current)}>
      <span className="tx-glyph" data-kind={text.kind} aria-hidden="true">
        <Glyph kind={text.kind} direction={current.direction} />
      </span>
      <div className="grow compact-title" data-testid="transfer-title">{text.title}</div>
      {more > 1 && <span className="tx-count" data-testid="transfer-count" title={`${more} transfers in progress`}>{more}</span>}
      {text.percent !== null && <span className="tx-pct" data-testid="transfer-percent">{text.percent}%</span>}
      {text.kind === 'active' && (
        <div className="tx-line" data-testid="transfer-bar" role="progressbar" aria-label="Transfer progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={text.percent ?? 0}>
          <i style={{ transform: `scaleX(${(text.percent ?? 0) / 100})` }} />
        </div>
      )}
    </div>
  );
}

function Chip({ t, selected, onPick }: { t: ConnectTransfer; selected: boolean; onPick: () => void }) {
  const c = compactText(t);
  return (
    <button className="chip-btn tx-chip" role="tab" aria-selected={selected} data-active={selected} data-testid="tx-chip" data-key={t.key} onClick={onPick} title={headline(t)}>
      <span className="tx-chip-ico"><Glyph kind={c.kind} direction={t.direction} /></span>
      <span className="tx-chip-name">{titleOf(t)}</span>
      {c.percent !== null && <span className="tx-chip-pct">{c.percent}%</span>}
    </button>
  );
}

function Detail({ t, onDone }: { t: ConnectTransfer; onDone: (message: string | null) => void }) {
  const backend = useBackend();
  const [busy, setBusy] = useState(false);
  const pct = percent(t);
  const eta = formatEta(t.etaSecs);
  const kind = t.files.length === 1 ? fileKind(t.files[0].name) : { kind: 'other' as const, label: `${t.files.length} files` };
  const run = (f: () => Promise<void>) => {
    if (busy) return; // a double click must not send the same action twice
    setBusy(true);
    onDone(null);
    f()
      .catch((e) => onDone(e instanceof Error ? e.message : String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <div className="itx-detail" data-testid="itx-detail" data-key={t.key} data-state={t.state} data-direction={t.direction}>
      <div className="itx-head">
        <span className="itx-kind" data-kind={kind.kind} aria-hidden="true"><TransferIcon width={16} height={16} /></span>
        <div className="itx-titles">
          <div className="itx-name" data-testid="itx-name" title={t.files.map((f) => f.name).join('\n')}>{titleOf(t)}</div>
          <div className="itx-sub" data-testid="itx-sub">{kind.label} · {directionText(t)}</div>
        </div>
        <span className="itx-state" data-testid="itx-state" data-state={t.state}>{stateWord(t)}</span>
      </div>
      {(t.state === 'active' || t.state === 'done') && (
        <>
          <div className="itx-bar" role="progressbar" aria-label="Transfer progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} data-testid="itx-bar">
            <i style={{ transform: `scaleX(${pct / 100})` }} />
          </div>
          <div className="itx-stats" data-testid="itx-stats">
            <span data-testid="itx-percent">{pct}%</span>
            <span data-testid="itx-size">{formatBytes(t.doneBytes)} of {formatBytes(t.totalBytes)}</span>
            {t.state === 'active' && t.speedBps > 0 && <span data-testid="itx-speed">{formatSpeed(t.speedBps)}</span>}
            {t.state === 'active' && eta && <span data-testid="itx-eta">{eta} left</span>}
          </div>
        </>
      )}
      {t.state !== 'active' && t.state !== 'done' && (
        <div className="itx-stats" data-testid="itx-stats"><span data-testid="itx-size">{formatBytes(t.totalBytes)}</span></div>
      )}
      {t.reason && !isOpen(t) && <div className="itx-reason" data-testid="itx-reason">{t.reason}</div>}
      <div className="itx-actions">
        {t.state === 'offered' && (
          <>
            <button className="pill-btn" data-testid="itx-decline" disabled={busy} onClick={() => run(() => backend.connectTransferAction(t.key, 'decline'))}>Decline</button>
            <button className="pill-btn primary" data-testid="itx-accept" disabled={busy} onClick={() => run(() => backend.connectTransferAction(t.key, 'accept'))}>Accept</button>
          </>
        )}
        {(t.state === 'waiting' || t.state === 'active') && (
          <button className="pill-btn danger" data-testid="itx-cancel" disabled={busy} onClick={() => run(() => backend.connectTransferAction(t.key, 'cancel'))}>Cancel</button>
        )}
        {t.canRetry && (
          <button className="pill-btn" data-testid="itx-retry" disabled={busy} onClick={() => run(() => backend.connectRetryTransfer(t.key))}>Retry</button>
        )}
        {t.state === 'done' && t.direction === 'receive' && t.folder && (
          <button className="pill-btn" data-testid="itx-folder" disabled={busy} onClick={() => run(() => backend.connectOpenFolder(t.key))}>
            <FolderIcon width={13} height={13} /> Show in folder
          </button>
        )}
      </div>
    </div>
  );
}

function stateWord(t: ConnectTransfer): string {
  switch (t.state) {
    case 'offered': return 'Waiting for you';
    case 'waiting': return 'Waiting for the phone';
    case 'active': return t.direction === 'send' ? 'Sending' : 'Receiving';
    case 'done': return 'Done';
    case 'failed': return 'Failed';
    case 'cancelled': return 'Cancelled';
    case 'declined': return 'Declined';
  }
}

/** The Transfers tab of the expanded island. */
export function TransfersPanel({ model, selectedKey, onSelect, onOpenConnect }: {
  model: IslandModel;
  selectedKey: string | null;
  onSelect: (key: string | null) => void;
  onOpenConnect: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  // The panel shows the same transfer the collapsed island would, unless something else was picked and still exists.
  const all = [...model.open, ...model.finished];
  const shown = (selectedKey ? all.find((t) => t.key === selectedKey) : undefined) ?? model.current ?? model.open[0] ?? model.finished[0] ?? null;
  const others = model.finished.filter((t) => t.key !== shown?.key);

  const header = (
    <PanelHeader
      title="Transfers"
      meta={model.open.length > 0 ? `${model.open.length} active` : null}
      actions={<Button variant="quiet" size="sm" data-testid="itx-open-connect" onClick={onOpenConnect}>Open VEX Connect</Button>}
    />
  );
  if (!shown) {
    return (
      <div className="itx" data-testid="itx-empty-panel">
        {header}
        <EmptyState
          testId="itx-empty"
          icon={<TransferIcon />}
          title="No transfers right now"
          body="Send files from the VEX Connect app on your phone, or choose files in VEX Connect on this PC."
        />
      </div>
    );
  }
  return (
    <div className="itx" data-testid="itx-panel">
      {header}
      {model.open.length > 1 && (
        <div className="itx-chips" role="tablist" aria-label="Transfers in progress" data-testid="itx-chips">
          {model.open.map((t) => <Chip key={t.key} t={t} selected={t.key === shown.key} onPick={() => onSelect(t.key)} />)}
        </div>
      )}
      <Detail key={shown.key} t={shown} onDone={setError} />
      {error && <div className="itx-error" role="alert" data-testid="itx-error">{error}</div>}
      {others.length > 0 && (
        <ul className="itx-recent" data-testid="itx-recent">
          {others.slice(0, 2).map((t) => {
            const c = compactText(t);
            return (
              <li key={t.key}>
                <button className="itx-recent-row" data-testid="itx-recent-row" data-state={t.state} onClick={() => onSelect(t.key)} title={headline(t)}>
                  <span className="tx-glyph" data-kind={c.kind}><Glyph kind={c.kind} direction={t.direction} /></span>
                  <span className="itx-recent-name">{c.title}</span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
