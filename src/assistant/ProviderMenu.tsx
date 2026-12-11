import { useEffect, useRef, useState } from 'react';
import type { AiProvider, Settings } from '../shared/types';
import { CheckIcon, GearIcon } from '../island/icons';

export const PROVIDER_NAMES: Record<AiProvider, string> = {
  ollama: 'Ollama',
  openai: 'OpenAI',
  gemini: 'Gemini',
  claude: 'Claude',
  openrouter: 'OpenRouter',
  'openai-compatible': 'Custom server',
};

const ORDER: AiProvider[] = ['ollama', 'openai', 'gemini', 'claude', 'openrouter', 'openai-compatible'];

/**
 * The assistant header's provider picker. The chip shows the provider and model in use; the menu switches between
 * providers (each keeps its own model, chosen in Settings) and links to Settings for keys and models. Switching is
 * blocked while an answer is streaming. Closes on Escape (before the island sees it), an outside click or a choice.
 */
export function ProviderMenu({ ai, busy, onPick, onOpenSettings }: { ai: Settings['ai']; busy: boolean; onPick(p: AiProvider): void; onOpenSettings(): void }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const current = useRef<HTMLButtonElement>(null);
  const model = ai.models[ai.provider] ?? '';

  useEffect(() => {
    if (!open) return;
    current.current?.focus();
    const onDown = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopImmediatePropagation();
        setOpen(false);
      }
    };
    window.addEventListener('pointerdown', onDown, true);
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('pointerdown', onDown, true);
      window.removeEventListener('keydown', onKey, true);
    };
  }, [open]);

  useEffect(() => {
    if (busy) setOpen(false);
  }, [busy]);

  return (
    <div className="provider" ref={root}>
      <button
        type="button"
        className="chip-btn"
        aria-haspopup="menu"
        aria-expanded={open}
        title={busy ? 'Wait for the answer to finish to switch provider' : 'Switch provider'}
        disabled={busy}
        data-testid="model-chip"
        onClick={() => setOpen((o) => !o)}
      >
        <span className="dot" data-ready={!!model} />
        <span className="chip-label">{PROVIDER_NAMES[ai.provider]} · {model || 'choose a model'}</span>
        <svg className="chev" viewBox="0 0 10 10" width="9" height="9" aria-hidden="true"><path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>
      </button>
      {open && (
        <div className="overflow-menu provider-menu" role="menu" aria-label="Assistant provider" data-testid="provider-menu">
          {ORDER.map((p) => {
            const m = ai.models[p] ?? '';
            const on = p === ai.provider;
            return (
              <button
                key={p}
                ref={on ? current : undefined}
                type="button"
                role="menuitemradio"
                aria-checked={on}
                className="overflow-item provider-item"
                data-provider={p}
                data-testid="provider-option"
                onClick={() => {
                  setOpen(false);
                  if (!on) onPick(p);
                }}
              >
                <span className="provider-check">{on && <CheckIcon width={13} height={13} />}</span>
                <span className="provider-name">{PROVIDER_NAMES[p]}</span>
                <span className="provider-model" data-none={!m}>{m || 'no model'}</span>
              </button>
            );
          })}
          <div className="menu-sep" role="separator" />
          <button
            type="button"
            role="menuitem"
            className="overflow-item"
            data-testid="provider-settings"
            onClick={() => {
              setOpen(false);
              onOpenSettings();
            }}
          >
            <GearIcon width={14} height={14} />
            Keys and models…
          </button>
        </div>
      )}
    </div>
  );
}
