// SPDX-License-Identifier: MIT

/**
 * 未交付一级入口的占位视图（E2S3）。
 *
 * NavRail 里 disabled 的入口不可点击，但保留可直达的 hash（如 #/board）以便未来接线与手动核对；
 * 直接访问这些 hash 时渲染本组件，明确告知「规划中」，而不是空白或死链。复用 EmptyState 保持
 * 五态视觉一致，纯展示、无 IPC 依赖。
 */
import { EmptyState } from '../../components/ui';
import './ComingSoon.css';

export interface ComingSoonProps {
  /** 入口中文名（与 NavRail label 同源），用于标题。 */
  label: string;
}

export function ComingSoon({ label }: ComingSoonProps): React.JSX.Element {
  return (
    <section className="mk-coming" aria-label={`${label}（规划中）`}>
      <EmptyState
        className="mk-coming__state"
        title={`${label} · Coming soon`}
        description="该模块已在产品信息架构中规划，将在后续里程碑交付。当前版本可使用会话与设置。"
      />
    </section>
  );
}
