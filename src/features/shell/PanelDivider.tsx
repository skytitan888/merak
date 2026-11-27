// SPDX-License-Identifier: MIT

/**
 * 中栏宽度拖拽分隔条（E2S2 自研 ResizablePanels，无第三方库）。
 *
 * - 指针：pointerdown 捕获后监听 move/up，命中区 8px、视觉条 1px，命中区 ≥ 触控要求。
 * - 键盘：role=separator + aria-orientation=vertical，左右方向键步进、Home/End 到默认/最大，
 *   供 E2S6 无障碍基线直接复用。
 * - 钳制全部在父组件的 onResize 内按 token 完成，本组件只汇报原始 delta/步进值。
 */
import { useI18n } from '../../lib/i18n';

export interface PanelDividerProps {
  /** 当前中栏宽度（px），仅用于 aria-valuenow。 */
  width: number;
  min: number;
  max: number;
  /** 拖拽中通知父组件加拖拽修饰类（关闭过渡、改全局光标）。 */
  onDragStateChange: (dragging: boolean) => void;
  /** 期望宽度（已含拖拽 delta 或键盘步进），父组件钳制后落 state + 持久化。 */
  onResize: (next: number) => void;
  /** 键盘步进的基准宽度（来自 --sidebar-width-default）。 */
  keyboardStep: number;
}

export function PanelDivider({
  width,
  min,
  max,
  onDragStateChange,
  onResize,
  keyboardStep,
}: PanelDividerProps): React.JSX.Element {
  const { t } = useI18n();
  const handlePointerDown = (event: React.PointerEvent<HTMLDivElement>): void => {
    event.preventDefault();
    const handle = event.currentTarget;
    const startX = event.clientX;
    const startWidth = width;
    onDragStateChange(true);
    handle.setPointerCapture(event.pointerId);

    const onMove = (moveEvent: PointerEvent): void => {
      onResize(startWidth + (moveEvent.clientX - startX));
    };
    const onUp = (): void => {
      handle.removeEventListener('pointermove', onMove);
      handle.removeEventListener('pointerup', onUp);
      handle.releasePointerCapture?.(event.pointerId);
      onDragStateChange(false);
    };
    handle.addEventListener('pointermove', onMove);
    handle.addEventListener('pointerup', onUp);
  };

  const handleKeyDown = (event: React.KeyboardEvent<HTMLDivElement>): void => {
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      onResize(width - keyboardStep);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      onResize(width + keyboardStep);
    } else if (event.key === 'Home') {
      event.preventDefault();
      onResize(min);
    } else if (event.key === 'End') {
      event.preventDefault();
      onResize(max);
    }
  };

  return (
    <div
      className="mk-shell__divider"
      role="separator"
      aria-orientation="vertical"
      aria-label={t('shell.dividerAria')}
      aria-valuenow={Math.round(width)}
      aria-valuemin={Math.round(min)}
      aria-valuemax={Math.round(max)}
      tabIndex={0}
      onPointerDown={handlePointerDown}
      onKeyDown={handleKeyDown}
    >
      <span className="mk-shell__divider-line" aria-hidden="true" />
    </div>
  );
}
