// SPDX-License-Identifier: MIT

/**
 * 未交付一级入口的占位视图（E2S3）。
 *
 * NavRail 里 disabled 的入口不可点击，但保留可直达的 hash（如 #/board）以便未来接线与手动核对；
 * 直接访问这些 hash 时渲染本组件，明确告知「规划中」，而不是空白或死链。复用 EmptyState 保持
 * 五态视觉一致，纯展示、无 IPC 依赖。M1S6 起文案走 i18n，`label` 为已翻译的入口名。
 */
import { EmptyState } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import './ComingSoon.css';

export interface ComingSoonProps {
  /** 入口显示名（已由调用方经 i18n 翻译），用于标题与可访问名。 */
  label: string;
}

export function ComingSoon({ label }: ComingSoonProps): React.JSX.Element {
  const { t } = useI18n();
  return (
    <section className="mk-coming" aria-label={t('comingSoon.ariaLabel', { label })}>
      <EmptyState
        className="mk-coming__state"
        title={t('comingSoon.title', { label })}
        description={t('comingSoon.description')}
      />
    </section>
  );
}
