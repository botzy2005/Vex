import { mount } from '../shared/mount';
import { Overlay } from './Overlay';
import '../styles/tokens.css';
import './overlay.css';

// It covers the whole screen, so it must never stay there broken.
mount(Overlay, { whenBroken: (backend) => void backend.screenshotRegionCancel().catch(() => undefined) });
