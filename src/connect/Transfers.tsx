import { useBackend, useSettings } from '../backend/hooks';
import type { ConnectStatus, ConnectTransfer } from '../shared/types';
import { formatBytes, formatEta, formatSpeed, headline, isOpen, ordered, percent } from './transferFormat';

type Run = (f: () => Promise<void>) => void;

function FileList({ t }: { t: ConnectTransfer }) {
  const shown = t.files.slice(0, 4);
  return (
    <ul className="cx-files" data-testid="tx-files">
      {shown.map((f, i) => (
        <li key={i} data-state={f.state}>
          <span className="cx-fname">{f.name}</span>
          <span className="cx-dim cx-small">{formatBytes(f.size)}</span>
        </li>
      ))}
      {t.files.length > shown.length && <li className="cx-dim cx-small">and {t.files.length - shown.length} more</li>}
    </ul>
  );
}

function TransferCard({ t, run }: { t: ConnectTransfer; run: Run }) {
  const backend = useBackend();
  const pct = percent(t);
  const eta = formatEta(t.etaSecs);
  return (
    <li className="cx-transfer" data-testid="tx-card" data-key={t.key} data-state={t.state} data-direction={t.direction}>
      <div className="cx-transfer-head">
        <div className="cx-transfer-title" data-testid="tx-headline">{headline(t)}</div>
        <div className="cx-dim cx-small" data-testid="tx-size">{t.files.length === 1 ? formatBytes(t.totalBytes) : `${t.files.length} files · ${formatBytes(t.totalBytes)}`}</div>
      </div>
      <FileList t={t} />
      {t.state === 'active' && (
        <>
          <div className="cx-bar" role="progressbar" aria-label="Transfer progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} data-testid="tx-bar">
            <i style={{ width: `${pct}%` }} />
          </div>
          <div className="cx-dim cx-small cx-row" data-testid="tx-stats">
            <span data-testid="tx-percent">{pct}%</span>
            <span>{formatBytes(t.doneBytes)} of {formatBytes(t.totalBytes)}</span>
            {t.speedBps > 0 && <span data-testid="tx-speed">{formatSpeed(t.speedBps)}</span>}
            {eta && <span data-testid="tx-eta">{eta} left</span>}
          </div>
        </>
      )}
      {t.reason && !isOpen(t) && <div className="cx-reason" data-testid="tx-reason">{t.reason}</div>}
      <div className="cx-actions">
        {t.state === 'offered' && (
          <>
            <button className="cx-btn" data-testid="tx-decline" onClick={() => run(() => backend.connectTransferAction(t.key, 'decline'))}>Decline</button>
            <button className="cx-btn primary" data-testid="tx-accept" onClick={() => run(() => backend.connectTransferAction(t.key, 'accept'))}>Accept</button>
          </>
        )}
        {(t.state === 'waiting' || t.state === 'active') && (
          <button className="cx-btn" data-testid="tx-cancel" onClick={() => run(() => backend.connectTransferAction(t.key, 'cancel'))}>Cancel</button>
        )}
        {t.canRetry && (
          <button className="cx-btn" data-testid="tx-retry" onClick={() => run(() => backend.connectRetryTransfer(t.key))}>Retry</button>
        )}
        {t.state === 'done' && t.direction === 'receive' && t.folder && (
          <button className="cx-btn" data-testid="tx-folder" onClick={() => run(() => backend.connectOpenFolder(t.key))}>Show in folder</button>
        )}
      </div>
    </li>
  );
}

export function SaveFolder({ status, run }: { status: ConnectStatus; run: Run }) {
  const backend = useBackend();
  const { update } = useSettings();
  return (
    <div className="cx-card" data-testid="cx-folder-card">
      <h2>Received files</h2>
      <p className="cx-dim">Files from your phone are saved here. Nothing is overwritten: a file with the same name gets a number.</p>
      <div className="cx-pathrow">
        <code className="cx-path" data-testid="cx-folder" title={status.downloadDir}>{status.downloadDir}</code>
        <button
          className="cx-btn"
          data-testid="cx-folder-change"
          onClick={() => run(async () => {
            const dir = await backend.connectChooseDownloadDir();
            if (dir) await update({ connect: { downloadDir: dir } });
          })}
        >
          Change…
        </button>
      </div>
    </div>
  );
}

export function TransfersPanel({ status, run }: { status: ConnectStatus; run: Run }) {
  const backend = useBackend();
  const list = ordered(status.transfers);
  const hasHistory = list.some((t) => !isOpen(t));
  return (
    <section className="cx-transfers" data-testid="tx-panel">
      <div className="cx-row-between">
        <h2 className="cx-h2">Transfers</h2>
        <button className="cx-btn quiet" data-testid="tx-clear" disabled={!hasHistory} onClick={() => run(() => backend.connectClearTransfers())}>Clear history</button>
      </div>
      {list.length === 0 ? (
        <p className="cx-dim" data-testid="tx-empty">No transfers yet. Use Send files on a connected phone, or send from the VEX Connect app on the phone.</p>
      ) : (
        <ul className="cx-list" data-testid="tx-list">
          {list.map((t) => <TransferCard key={t.key} t={t} run={run} />)}
        </ul>
      )}
    </section>
  );
}
