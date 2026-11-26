// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import { parseUnifiedDiff, summarizeDiff } from './diffParser';

const SAMPLE_DIFF = [
  'diff --git a/src/a.ts b/src/a.ts',
  'index 111..222 100644',
  '--- a/src/a.ts',
  '+++ b/src/a.ts',
  '@@ -1,3 +1,4 @@',
  ' context line',
  '-removed line',
  '+added line',
  '+second add',
  'diff --git a/empty.txt b/empty.txt',
  'new file mode 100644',
  '--- /dev/null',
  '+++ b/empty.txt',
  '@@ -0,0 +1 @@',
  '+brand new',
].join('\n');

describe('parseUnifiedDiff（零信任 unified diff 解析）', () => {
  it('空串/非字符串返回空数组', () => {
    expect(parseUnifiedDiff('')).toEqual([]);
    expect(parseUnifiedDiff('   ')).toEqual([]);
  });

  it('按 diff --git 分文件并统计增删行（不含文件头）', () => {
    const files = parseUnifiedDiff(SAMPLE_DIFF);
    expect(files).toHaveLength(2);
    const first = files[0];
    expect(first?.path).toBe('src/a.ts');
    expect(first?.additions).toBe(2);
    expect(first?.deletions).toBe(1);
    const kinds = first?.lines.map((line) => line.kind);
    expect(kinds).toContain('add');
    expect(kinds).toContain('remove');
    expect(kinds).toContain('hunk');
    expect(kinds).toContain('context');
    // +++ / --- 文件头归 hunk，不计入增删。
    expect(first?.lines.filter((l) => l.kind === 'hunk').length).toBe(3);
  });

  it('新文件的 /dev/null 与 b/ 前缀正确解析', () => {
    const files = parseUnifiedDiff(SAMPLE_DIFF);
    const second = files[1];
    expect(second?.path).toBe('empty.txt');
    expect(second?.additions).toBe(1);
    expect(second?.deletions).toBe(0);
  });

  it('行文本保留原始前缀，供 React 文本节点原样渲染（不产 HTML）', () => {
    const files = parseUnifiedDiff(SAMPLE_DIFF);
    const addLine = files[0]?.lines.find((l) => l.kind === 'add');
    expect(addLine?.text).toBe('+added line');
  });

  it('summarizeDiff 汇总全部文件增删', () => {
    const totals = summarizeDiff(parseUnifiedDiff(SAMPLE_DIFF));
    expect(totals).toEqual({ additions: 3, deletions: 1 });
  });

  it('含注入企图的 diff 内容只作为文本，不产生标记节点', () => {
    const malicious = [
      'diff --git a/x b/x',
      '--- a/x',
      '+++ b/x',
      '@@ -1 +1 @@',
      '+<img src=x onerror="alert(1)">',
    ].join('\n');
    const files = parseUnifiedDiff(malicious);
    const add = files[0]?.lines.find((l) => l.kind === 'add');
    expect(add?.text).toBe('+<img src=x onerror="alert(1)">');
    // 结构化结果里没有任何 html 字段，渲染只能走文本转义。
    expect(JSON.stringify(files)).not.toContain('"html"');
  });
});
