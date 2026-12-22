import { useCallback, useEffect, useState } from 'react';
import { useBackend } from '../backend/hooks';
import type { StartupState } from '../shared/types';
import { Row, Toggle } from './controls';

const NOTE: Partial<Record<StartupState, string>> = {
  blocked: 'Windows is keeping VEX from starting: it was switched off in Task Manager or Windows Settings. Turn this on to allow it again.',
  unsupported: 'Only available on Windows.',
};

export function GeneralPage() {
  const backend = useBackend();
  const [startup, setStartup] = useState<StartupState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fail = (e: unknown) => setError(String(e instanceof Error ? e.message : e));

  const read = useCallback(() => {
    backend.startupGet().then(setStartup).catch(fail);
  }, [backend]);
  useEffect(() => {
    read();
    // The user may have just changed it in Task Manager, so look again when this window comes back.
    window.addEventListener('focus', read);
    return () => window.removeEventListener('focus', read);
  }, [backend, read]);

  const change = async (on: boolean) => {
    setError(null);
    try {
      setStartup(await backend.startupSet(on));
    } catch (e) {
      fail(e);
    }
  };

  return (
    <section>
      <Row label="Start with Windows" hint="VEX opens quietly when you sign in, so the island, shortcuts and timers are always there.">
        <Toggle label="Start with Windows" testId="startup" checked={startup === 'on'} disabled={startup === null || startup === 'unsupported'} onChange={(v) => void change(v)} />
      </Row>
      {error ? (
        <div className="status-line bad" role="alert" data-testid="startup-error">{error}</div>
      ) : (
        startup && NOTE[startup] && <div className="status-line" role="status" data-testid="startup-note">{NOTE[startup]}</div>
      )}
      <Row label="Introduction" hint="The short tour from the first start: how it looks, what is on, and the shortcuts.">
        <button type="button" className="btn" data-testid="open-welcome" onClick={() => void backend.welcomeOpen().catch(fail)}>Show it again</button>
      </Row>
    </section>
  );
}
