// SPDX-License-Identifier: MIT

import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app/App';
import './tokens/tokens.css';

const container = document.getElementById('root');
if (!container) {
  throw new Error('root container #root missing in index.html');
}

createRoot(container).render(
  <StrictMode>
    <App />
  </StrictMode>
);
