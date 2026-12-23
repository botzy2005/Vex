import { Component, type ComponentType, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { createBackend } from '../backend';
import type { Backend } from '../backend/backend';
import { BackendContext } from '../backend/hooks';
import './oops.css';

const describe = (e: unknown) => (e instanceof Error ? (e.stack ?? `${e.name}: ${e.message}`) : String(e)).slice(0, 1400);

/** Something that throws takes only its own place down, says so, and can be tried again. */
export class Boundary extends Component<{ children: ReactNode; onError?(): void; onClose?(): void }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch() {
    this.props.onError?.();
  }
  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <div className="vx-oops" role="alert" data-testid="oops">
        <span>This part of VEX stopped working.</span>
        <button type="button" onClick={() => this.setState({ failed: false })} data-testid="oops-again">Try again</button>
        {this.props.onClose && <button type="button" onClick={this.props.onClose} data-testid="oops-close">Close</button>}
      </div>
    );
  }
}

interface Options {
  /** Done at once when the whole page has failed. */
  whenBroken?(backend: Backend): void;
  /** For windows without a title bar: how to close them when the page cannot. */
  close?(backend: Backend): Promise<void>;
}

/** Start a page: its connection to VEX, its app, and what happens when something in it fails. */
export function mount(App: ComponentType, { whenBroken, close }: Options = {}) {
  const place = document.getElementById('root')!;
  createBackend().then(
    (backend) => {
      document.documentElement.dataset.backend = backend.kind;
      const tell = (text: string) => void backend.pageProblem(text).catch(() => undefined);
      // the browser reports a layout that took two rounds as an error; it is none
      window.addEventListener('error', (e) => !String(e.message).startsWith('ResizeObserver') && tell(describe(e.error ?? e.message)));
      window.addEventListener('unhandledrejection', (e) => tell(`not handled: ${describe(e.reason)}`));
      const onCaughtError = (e: unknown) => (console.error(e), tell(describe(e)));
      createRoot(place, { onCaughtError }).render(
        <BackendContext.Provider value={backend}>
          <Boundary onError={() => whenBroken?.(backend)} onClose={close && (() => void close(backend).catch(() => undefined))}>
            <App />
          </Boundary>
        </BackendContext.Provider>,
      );
    },
    (e) => createRoot(place).render(<div className="vx-oops" role="alert">{describe(e)}</div>),
  );
}
