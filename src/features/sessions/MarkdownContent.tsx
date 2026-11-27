// SPDX-License-Identifier: MIT

/**
 * Markdown 渲染的懒加载边界（M1S4 体积优化）。
 *
 * react-markdown + remark-gfm 是主包里最重的运行时依赖（ADR-0010：gzip +55KB）。
 * 仅 assistant 消息气泡用到它，因此经 React.lazy + 动态 import 拆成独立 chunk，
 * 首屏与设置路由不加载该分包。动态 import 必须留在 lazy 工厂内，Vite 才会真正分包。
 * 库默认转义原始 HTML（不引 rehype-raw），不可信模型输出无 XSS 面（ADR-0010 决策 4）。
 */
import { lazy, Suspense } from 'react';

/** 独立命名的 markdown chunk，便于在构建产物与体积基线里定位。 */
const LazyMarkdown = lazy(async () => {
  const [{ default: ReactMarkdown }, { default: remarkGfm }] = await Promise.all([
    import('react-markdown'),
    import('remark-gfm'),
  ]);
  return {
    default: function MarkdownRuntime(props: { content: string }): React.JSX.Element {
      return <ReactMarkdown remarkPlugins={[remarkGfm]}>{props.content}</ReactMarkdown>;
    },
  };
});

interface MarkdownContentProps {
  /** 模型输出的 Markdown 原文（不可信内容，库默认转义 HTML）。 */
  content: string;
}

export function MarkdownContent({ content }: MarkdownContentProps): React.JSX.Element {
  return (
    <Suspense fallback={<div className="mk-message__markdown-loading" aria-busy="true" />}>
      <LazyMarkdown content={content} />
    </Suspense>
  );
}
