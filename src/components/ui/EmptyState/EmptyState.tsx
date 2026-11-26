// SPDX-License-Identifier: MIT

// E2S5 基础组件：EmptyState（空数据态）。图标可选、标题+描述+可选动作。
import type { ReactNode } from 'react';

export interface EmptyStateProps {
  /** 装饰图标，纯视觉。 */
  icon?: ReactNode;
  title: string;
  description?: string;
  /** 行动区（如新建按钮）。 */
  action?: ReactNode;
  className?: string;
}

export function EmptyState({ icon, title, description, action, className }: EmptyStateProps) {
  const classes = ['mk-empty-state'];
  if (className) classes.push(className);
  return (
    <div className={classes.join(' ')}>
      {icon ? (
        <div className="mk-empty-state__icon" aria-hidden="true">
          {icon}
        </div>
      ) : null}
      <h3 className="mk-empty-state__title">{title}</h3>
      {description ? <p className="mk-empty-state__desc">{description}</p> : null}
      {action ? <div className="mk-empty-state__action">{action}</div> : null}
    </div>
  );
}
