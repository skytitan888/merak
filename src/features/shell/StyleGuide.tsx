// SPDX-License-Identifier: MIT

// E2S1 dev-only Style guide（拆解文档 §5 验收：Style guide 路由，仅 dev 可见）。
// E2S5 起追加基础组件库展示区（10 组件 × 五态）。
// 零路由依赖：通过 location.hash 切换（#/style-guide）；E2S3 起由 App 的 useRoute 保留该未识别 hash。
import { useState } from 'react';
import {
  Badge,
  Button,
  EmptyState,
  ErrorState,
  Input,
  Modal,
  Select,
  Skeleton,
  SkeletonText,
  Toast,
  ToastViewport,
  Tooltip,
} from '../../components/ui';

interface Swatch {
  name: string;
  token: string;
  note?: string;
}

const bgSwatches: Swatch[] = [
  { name: 'base', token: 'var(--color-bg-base)' },
  { name: 'surface', token: 'var(--color-bg-surface)' },
  { name: 'elevated', token: 'var(--color-bg-elevated)' },
  { name: 'subtle', token: 'var(--color-bg-subtle)' },
];

const textSwatches: Swatch[] = [
  { name: 'primary', token: 'var(--color-text-primary)', note: '≈12:1 / 15:1' },
  { name: 'secondary', token: 'var(--color-text-secondary)', note: '≥7:1' },
  { name: 'tertiary', token: 'var(--color-text-tertiary)', note: '≥4.5:1 AA' },
  { name: 'disabled', token: 'var(--color-text-disabled)', note: '非信息承载' },
];

const semanticSwatches: Swatch[] = [
  { name: 'success', token: 'var(--color-success-fg)' },
  { name: 'warning', token: 'var(--color-warning-fg)' },
  { name: 'danger', token: 'var(--color-danger-fg)' },
  { name: 'info', token: 'var(--color-info-fg)' },
];

const spaceScale = [
  '--space-1',
  '--space-2',
  '--space-3',
  '--space-4',
  '--space-6',
  '--space-8',
  '--space-12',
];
const fontScale = [
  '--font-size-xs',
  '--font-size-sm',
  '--font-size-base',
  '--font-size-lg',
  '--font-size-xl',
  '--font-size-2xl',
];
const radiusScale = ['--radius-sm', '--radius-md', '--radius-lg', '--radius-full'];

function SwatchRow({ swatches }: { swatches: Swatch[] }) {
  return (
    <div className="sg-row">
      {swatches.map((s) => (
        <div className="sg-swatch" key={s.name}>
          <div className="sg-swatch-chip" style={{ background: s.token }} aria-hidden="true" />
          <code>{s.name}</code>
          {s.note ? <small>{s.note}</small> : null}
        </div>
      ))}
    </div>
  );
}

export function StyleGuide() {
  const [theme, setTheme] = useState<'dark' | 'light'>(
    document.documentElement.dataset.theme === 'light' ? 'light' : 'dark'
  );
  const [modalOpen, setModalOpen] = useState(false);

  const toggleTheme = () => {
    const next = theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = next;
    setTheme(next);
  };

  return (
    <main className="style-guide" aria-label="Merak design token style guide (dev only)">
      <header className="sg-header">
        <h1>Merak Style Guide</h1>
        <button type="button" className="sg-theme-toggle" onClick={toggleTheme}>
          切换到{theme === 'dark' ? '浅色' : '深色'}主题（当前：{theme}）
        </button>
      </header>

      <section aria-labelledby="sg-bg">
        <h2 id="sg-bg">背景层级（明度差 ≤2 级）</h2>
        <SwatchRow swatches={bgSwatches} />
      </section>

      <section aria-labelledby="sg-text">
        <h2 id="sg-text">文本与对比度（WCAG 2.2 AA）</h2>
        <SwatchRow swatches={textSwatches} />
      </section>

      <section aria-labelledby="sg-accent">
        <h2 id="sg-accent">强调色（单一 indigo）</h2>
        <div className="sg-row">
          <button type="button" className="sg-btn-accent">
            Accent button
          </button>
          <span className="sg-badge-accent">accent badge</span>
          <code>--color-accent-*</code>
        </div>
      </section>

      <section aria-labelledby="sg-semantic">
        <h2 id="sg-semantic">语义色（必须配图标/文字，不单独承载信息）</h2>
        <SwatchRow swatches={semanticSwatches} />
      </section>

      <section aria-labelledby="sg-font">
        <h2 id="sg-font">字号阶（行高 1.5）</h2>
        <div className="sg-stack">
          {fontScale.map((t) => (
            <p key={t} style={{ fontSize: `var(${t})`, margin: 0 }}>
              <code>{t}</code> — The quick brown fox 跳过懒狗 0123
            </p>
          ))}
        </div>
      </section>

      <section aria-labelledby="sg-space">
        <h2 id="sg-space">间距阶（4px 网格）</h2>
        <div className="sg-space-list">
          {spaceScale.map((t) => (
            <div key={t} className="sg-space-item">
              <div className="sg-space-bar" style={{ width: `var(${t})` }} />
              <code>{t}</code>
            </div>
          ))}
        </div>
      </section>

      <section aria-labelledby="sg-radius">
        <h2 id="sg-radius">圆角</h2>
        <div className="sg-row">
          {radiusScale.map((t) => (
            <div key={t} className="sg-radius-chip" style={{ borderRadius: `var(${t})` }}>
              <code>{t}</code>
            </div>
          ))}
        </div>
      </section>

      <section aria-labelledby="sg-misc">
        <h2 id="sg-misc">阴影 / 层级 / 动效</h2>
        <ul className="sg-meta-list">
          <li>
            <code>--shadow-sm / --shadow-md</code>：弱投影，深色主题进一步降透明度
          </li>
          <li>
            <code>--z-dropdown/sticky/overlay/modal/toast/tooltip</code>：固定枚举，禁止组件即兴
            z-index
          </li>
          <li>
            <code>--motion-fast/base/slow</code>：150/200/250ms，prefers-reduced-motion 自动归零
          </li>
          <li>
            <code>--nav-width-collapsed/expanded</code>：56/220px；<code>--titlebar-height</code>
            ：40px
          </li>
        </ul>
      </section>

      <section aria-labelledby="sg-components">
        <h2 id="sg-components">
          基础组件库（E2S5，五态：default/loading/empty/error/success/disabled）
        </h2>

        <h3>Button</h3>
        <div className="sg-component-row">
          <Button variant="primary">Primary</Button>
          <Button variant="secondary">Secondary</Button>
          <Button variant="tertiary">Tertiary</Button>
          <Button variant="danger">Danger</Button>
          <Button variant="success">Success</Button>
          <Button variant="ghost">Ghost</Button>
          <Button size="sm">Small</Button>
          <Button loading loadingLabel="处理中">
            提交
          </Button>
          <Button disabled>Disabled</Button>
        </div>

        <h3>Input / Select</h3>
        <div className="sg-component-grid">
          <Input label="默认输入" placeholder="请输入…" />
          <Input
            label="错误态"
            error="API Key 无效（provider.auth_failed）"
            defaultValue="sk-bad"
          />
          <Input label="成功态" hint="连通性自测通过，142ms" defaultValue="sk-ok" />
          <Input label="禁用态" disabled placeholder="不可编辑" />
          <Select
            label="模型提供商"
            placeholder="请选择"
            options={[
              { value: 'openai', label: 'OpenAI' },
              { value: 'anthropic', label: 'Anthropic' },
              { value: 'ollama', label: 'Ollama（本地）' },
            ]}
          />
          <Select label="错误态" error="必选" options={[{ value: 'x', label: '选项' }]} />
        </div>

        <h3>Badge / Tooltip</h3>
        <div className="sg-component-row">
          <Badge>neutral</Badge>
          <Badge tone="accent" dot>
            accent
          </Badge>
          <Badge tone="success">success</Badge>
          <Badge tone="warning">warning</Badge>
          <Badge tone="danger">danger</Badge>
          <Badge tone="info">info</Badge>
          <Tooltip content="未完成的入口在 E2S3 会显示 Coming soon">
            <Button variant="ghost" size="sm">
              悬停看 Tooltip
            </Button>
          </Tooltip>
        </div>

        <h3>Modal / Toast / Skeleton</h3>
        <div className="sg-component-row">
          <Button variant="secondary" onClick={() => setModalOpen(true)}>
            打开 Modal
          </Button>
          <Skeleton width={120} height={36} shape="block" />
          <Skeleton width={36} height={36} shape="circle" />
        </div>
        <SkeletonText lines={3} />
        <Modal
          open={modalOpen}
          onClose={() => setModalOpen(false)}
          title="审批确认（示例）"
          footer={<Button onClick={() => setModalOpen(false)}>知道了</Button>}
        >
          破坏性动作将在 E3S7 权限引擎落地后强制走此弹窗，Esc 与遮罩点击可关闭。
        </Modal>
        <ToastViewport>
          <Toast tone="success">成功：设置已保存</Toast>
          <Toast tone="danger" onClose={() => undefined}>
            错误：请求被取消（provider.cancelled）
          </Toast>
        </ToastViewport>

        <h3>EmptyState / ErrorState</h3>
        <div className="sg-component-grid">
          <EmptyState
            title="还没有会话"
            description="新建第一个会话，或从模板开始。"
            action={<Button size="sm">新建会话</Button>}
          />
          <ErrorState
            message="无法连接到模型提供商"
            diagnostic="provider.network: connection refused (http://localhost:11434)"
            onRetry={() => undefined}
          />
        </div>
      </section>
    </main>
  );
}
