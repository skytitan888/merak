// SPDX-License-Identifier: MIT

import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app/App';
import { createBootTiming } from './features/shell/bootTiming';
import { I18nProvider } from './lib/i18n';
import './tokens/tokens.css';

// M1S4 冷启动打点：模块求值即采样 origin，React 首次提交后标记 firstCommit（幂等，
// StrictMode 双提交不污染）。仅挂 window 调试字段+开发期 console，不联网不上报。
const { markFirstCommit } = createBootTiming();

const container = document.getElementById('root');
if (!container) {
  throw new Error('root container #root missing in index.html');
}

const root = createRoot(container);
root.render(
  <StrictMode>
    <I18nProvider>
      <App />
    </I18nProvider>
  </StrictMode>
);

// 首次渲染提交是同步 flush 的；在下一微任务标记，确保 commit 已落 DOM。
queueMicrotask(() => markFirstCommit());
