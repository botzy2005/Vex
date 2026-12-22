import { createRoot } from 'react-dom/client';
import { createBackend } from '../backend';
import { BackendContext } from '../backend/hooks';
import { WelcomeApp } from './WelcomeApp';
import '../styles/tokens.css';
import '../settings/settings.css';
import './welcome.css';

createBackend()
  .then((backend) => {
    document.documentElement.dataset.backend = backend.kind;
    createRoot(document.getElementById('root')!).render(
      <BackendContext.Provider value={backend}>
        <WelcomeApp />
      </BackendContext.Provider>,
    );
  })
  .catch((e) => {
    document.body.textContent = String(e);
  });
