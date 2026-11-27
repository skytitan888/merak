// SPDX-License-Identifier: MIT

/**
 * 隐私承诺徽章（M1S30 / F16）。
 *
 * 纯展示组件：只接收三个真实 AppConfig 信号，不直接读 IPC，便于单测与在标题栏/设置页复用。
 * 每个状态同时由文字与语义色调表达（不靠颜色单独承载信息，对齐 WCAG 1.4.1）。
 * 安全默认（全关）统一 success 态；任一开关打开降级为 warning 态并如实说明，绝不伪装成更私密。
 * M1S6 起可见文案全部走 i18n，技术状态字段名不翻译。
 */
import { Badge, type BadgeTone } from '../../components/ui';
import { useI18n, type MessageKey } from '../../lib/i18n';

export interface PrivacyBadgeProps {
  /** 遥测开关（默认 false，零强制遥测）。 */
  telemetryEnabled: boolean;
  /** 数据出境开关（默认 false，本地优先）。 */
  dataEgressEnabled: boolean;
  /** 用于模型训练/改进开关（默认 false）。 */
  modelTrainingEnabled: boolean;
}

interface BadgeSpec {
  tone: BadgeTone;
  labelKey: MessageKey;
}

export function PrivacyBadge({
  telemetryEnabled,
  dataEgressEnabled,
  modelTrainingEnabled,
}: PrivacyBadgeProps): React.JSX.Element {
  const { t } = useI18n();

  const badges: BadgeSpec[] = [
    {
      tone: telemetryEnabled ? 'warning' : 'success',
      labelKey: telemetryEnabled ? 'privacy.badge.telemetryOn' : 'privacy.badge.telemetryOff',
    },
    {
      tone: dataEgressEnabled ? 'warning' : 'success',
      labelKey: dataEgressEnabled ? 'privacy.badge.egressOn' : 'privacy.badge.egressOff',
    },
    {
      tone: modelTrainingEnabled ? 'warning' : 'success',
      labelKey: modelTrainingEnabled ? 'privacy.badge.trainingOn' : 'privacy.badge.trainingOff',
    },
  ];

  return (
    <div className="mk-privacy-badges" role="group" aria-label={t('privacy.badge.group')}>
      <h3 className="mk-privacy-badges__title">{t('privacy.badge.sectionTitle')}</h3>
      <ul className="mk-privacy-badges__list">
        {badges.map((badge) => (
          <li key={badge.labelKey} className="mk-privacy-badges__item">
            <Badge tone={badge.tone} dot>
              {t(badge.labelKey)}
            </Badge>
          </li>
        ))}
      </ul>
    </div>
  );
}
