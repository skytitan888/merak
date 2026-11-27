// SPDX-License-Identifier: MIT

/**
 * 自定义标题栏（M1S7，替换原生 decorations）。
 *
 * 纯展示+回调组件：不直接 import Tauri 运行时，窗口动作经可注入的 WindowControls
 * 发起，因此 jsdom/RTL 可完整测逻辑而无需 window 插件 mock。拖拽区用 Tauri 约定的
 * `data-tauri-drag-region`，原生层据此实现窗口移动（权限 core:window:allow-start-dragging）。
 * 原生三平台视觉/拖拽走查在非沙箱 CI 验证（见 ADR-0050）。
 */
import { useState } from 'react';

import { useI18n } from '../../lib/i18n';
import { tauriWindowControls, type WindowControls } from './windowControls';
import './TitleBar.css';

export interface TitleBarProps {
  /** 应用名/窗口标题，默认 Merak。 */
  title?: string;
  /** 窗口控制适配器；生产默认走 Tauri，测试注入假实现。 */
  controls?: WindowControls;
}

/** 三按钮的稳定标识，测试与 aria 共用。 */
type WindowAction = 'minimize' | 'toggleMaximize' | 'close';

export function TitleBar({
  title = 'Merak',
  controls = tauriWindowControls(),
}: TitleBarProps): React.JSX.Element {
  const { t } = useI18n();
  const [busyAction, setBusyAction] = useState<WindowAction | null>(null);

  const run = async (action: WindowAction): Promise<void> => {
    if (busyAction !== null) return;
    setBusyAction(action);
    try {
      await controls[action]();
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <header className="mk-titlebar" data-tauri-drag-region>
      <span className="mk-titlebar__title" data-tauri-drag-region>
        {title}
      </span>

      <div className="mk-titlebar__controls" role="group" aria-label={t('titlebar.controls')}>
        <button
          type="button"
          className="mk-titlebar__btn mk-titlebar__btn--minimize"
          aria-label={t('titlebar.minimize')}
          disabled={busyAction !== null}
          onClick={() => void run('minimize')}
        >
          <span aria-hidden="true" className="mk-titlebar__glyph mk-titlebar__glyph--minimize" />
        </button>
        <button
          type="button"
          className="mk-titlebar__btn mk-titlebar__btn--maximize"
          aria-label={t('titlebar.toggleMaximize')}
          disabled={busyAction !== null}
          onClick={() => void run('toggleMaximize')}
        >
          <span aria-hidden="true" className="mk-titlebar__glyph mk-titlebar__glyph--maximize" />
        </button>
        <button
          type="button"
          className="mk-titlebar__btn mk-titlebar__btn--close"
          aria-label={t('titlebar.closeToTray')}
          disabled={busyAction !== null}
          onClick={() => void run('close')}
        >
          <span aria-hidden="true" className="mk-titlebar__glyph mk-titlebar__glyph--close" />
        </button>
      </div>
    </header>
  );
}
