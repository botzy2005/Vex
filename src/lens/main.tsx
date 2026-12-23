import { mount } from '../shared/mount';
import { LensApp } from './LensApp';
import '../styles/tokens.css';
import '../styles/components.css';
import '../styles/markdown.css';
import './lens.css';

mount(LensApp, { close: (backend) => backend.lensClose() });
