// SPDX-License-Identifier: MIT

// E2S5 组件库统一 barrel。导入路径：import { Button, Input } from '../../components/ui';
// 样式经 styles.ts 的 glob eager 侧效应统一加载，组件文件自身不 import CSS。
import './styles';

export { Button } from './Button/Button';
export type { ButtonProps, ButtonVariant, ButtonSize } from './Button/Button';

export { Input } from './Input/Input';
export type { InputProps } from './Input/Input';

export { Select } from './Select/Select';
export type { SelectProps, SelectOption } from './Select/Select';

export { Badge } from './Badge/Badge';
export type { BadgeProps, BadgeTone } from './Badge/Badge';

export { Modal } from './Modal/Modal';
export type { ModalProps } from './Modal/Modal';
export { useFocusTrap, getFocusableElements, FOCUSABLE_SELECTOR } from './Modal/useFocusTrap';

export { Tooltip } from './Tooltip/Tooltip';
export type { TooltipProps } from './Tooltip/Tooltip';
export { computeTooltipPlacement } from './Tooltip/computeTooltipPlacement';
export type { PlacementInput, TooltipPlacement } from './Tooltip/computeTooltipPlacement';

export { Toggle } from './Toggle/Toggle';
export type { ToggleProps } from './Toggle/Toggle';

export { Toast, ToastViewport } from './Toast/Toast';
export type { ToastProps, ToastTone } from './Toast/Toast';

export { Skeleton, SkeletonText } from './Skeleton/Skeleton';
export type { SkeletonProps } from './Skeleton/Skeleton';

export { EmptyState } from './EmptyState/EmptyState';
export type { EmptyStateProps } from './EmptyState/EmptyState';

export { ErrorState } from './ErrorState/ErrorState';
export type { ErrorStateProps } from './ErrorState/ErrorState';

export { VirtualList } from './VirtualList/VirtualList';
export type { VirtualListProps } from './VirtualList/VirtualList';
export { computeVirtualWindow } from './VirtualList/computeVirtualWindow';
export type { VirtualWindow, VirtualWindowInput } from './VirtualList/computeVirtualWindow';
