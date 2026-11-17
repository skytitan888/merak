// E2S1 dev-only Style guide（拆解文档 §5 验收：Style guide 路由，仅 dev 可见）。
// 零路由依赖：通过 location.hash 切换（#/style-guide），E2S3 引入正式路由后替换。
import { useState } from 'react';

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
    </main>
  );
}
