import { mount } from '../shared/mount';
import { LauncherApp } from './LauncherApp';
import '../styles/tokens.css';
import '../styles/markdown.css';
import './launcher.css';

mount(LauncherApp, { close: (backend) => backend.launcherHide() });
