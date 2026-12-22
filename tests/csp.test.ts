import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const conf = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')) as { app: { security: { csp: Record<string, string> } } };

describe('content security policy of the app windows', () => {
  const csp = conf.app.security.csp;
  it('allows only the app itself: no outside scripts, connections or frames', () => {
    expect(csp['default-src']).toBe("'self'");
    expect(csp['script-src']).toBe("'self'");
    for (const k of ['object-src', 'frame-src', 'base-uri', 'form-action']) expect(csp[k]).toBe("'none'");
    // The two addresses are how a page calls the native side; everything on the network is done natively.
    expect(csp['connect-src']).toBe("'self' ipc: http://ipc.localhost");
    expect(Object.values(csp).join(' ')).not.toMatch(/\*|https:|unsafe-eval/);
  });
});
