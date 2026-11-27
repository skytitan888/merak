// SPDX-License-Identifier: MIT

/**
 * 前端硬编码中文门禁（M1S6，零第三方依赖）。
 *
 * i18n 迁移后，所有用户可见文案都应来自 src/lib/i18n 字典；本脚本扫描
 * 生产源码（不含测试/字典/dev-only 样式指南），对注释之外的中文字面量
 * （字符串、模板、JSX 文本）逐行报错，防止中文回流。
 *
 * 设计取舍：
 * - 注释（行注释与块注释，含跨行块注释）整体剔除，注释里的中文不计数；
 * - 字符串/模板内容保留，因此其中的中文仍会被检出（这正是要迁移的对象）；
 * - 极少数确需保留中文的行，可在行内加 `i18n-ignore` 标记豁免；
 * - 字典目录、测试、StyleGuide（仅 import.meta.env.DEV 渲染）一律排除。
 * 任一命中即 exit 1；CI 在 lint 阶段调用。
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { extname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = fileURLToPath(new URL('../', import.meta.url));
const SCAN_ROOTS = ['src/features', 'src/components', 'src/app'].map((p) => join(REPO_ROOT, p));
const SCAN_EXT = new Set(['.ts', '.tsx']);
const CJK = /[一-鿿]/;
const IGNORE_MARKER = 'i18n-ignore';

/** 路径级豁免：字典目录、测试、dev-only 样式指南、类型声明。 */
function isExcluded(absPath) {
  const norm = absPath.replaceAll('\\', '/');
  const file = norm.split('/').pop() ?? '';
  return (
    norm.includes('/i18n/') ||
    norm.includes('/test/') ||
    file.includes('.test.') ||
    file.includes('.spec.') ||
    file.endsWith('.d.ts') ||
    file === 'StyleGuide.tsx'
  );
}

function listSourceFiles(dir) {
  const out = [];
  for (const name of readdirSync(dir)) {
    const abs = join(dir, name);
    if (statSync(abs).isDirectory()) {
      out.push(...listSourceFiles(abs));
    } else if (SCAN_EXT.has(extname(name)) && !isExcluded(abs)) {
      out.push(abs);
    }
  }
  return out;
}

/**
 * 逐行剔除注释，返回「仍可能含字符串/模板/JSX 文本」的代码行。
 * 跨行块注释用 inBlock 状态跨行维持；字符串与模板内的 //、/* 不被当注释。
 */
function stripComments(line, state) {
  let code = '';
  let i = 0;
  let quote = null; // '\'' | '"' | '`'
  while (i < line.length) {
    const ch = line[i];
    const next = line[i + 1];
    if (state.inBlock) {
      if (ch === '*' && next === '/') {
        state.inBlock = false;
        i += 2;
      } else {
        i += 1;
      }
      continue;
    }
    if (quote) {
      code += ch;
      if (ch === '\\') {
        // 转义符连同下一字符原样保留，避免转义引号误判。
        code += next ?? '';
        i += 2;
        continue;
      }
      if (ch === quote) quote = null;
      i += 1;
      continue;
    }
    if (ch === '/' && next === '*') {
      state.inBlock = true;
      i += 2;
      continue;
    }
    if (ch === '/' && next === '/') break; // 行注释：剩余全部忽略
    if (ch === "'" || ch === '"' || ch === '`') {
      quote = ch;
      code += ch;
      i += 1;
      continue;
    }
    code += ch;
    i += 1;
  }
  return code;
}

function scanFile(absPath) {
  const text = readFileSync(absPath, 'utf8');
  const lines = text.split(/\r?\n/);
  const state = { inBlock: false };
  const hits = [];
  lines.forEach((rawLine, idx) => {
    if (rawLine.includes(IGNORE_MARKER)) {
      // 仍需推进块注释状态，避免豁免行破坏后续解析。
      stripComments(rawLine, state);
      return;
    }
    const code = stripComments(rawLine, state);
    if (CJK.test(code)) {
      hits.push({ line: idx + 1, text: rawLine.trim() });
    }
  });
  return hits;
}

function main() {
  const files = SCAN_ROOTS.flatMap((root) => {
    try {
      return listSourceFiles(root);
    } catch {
      return []; // 根目录不存在时跳过（稳健性）。
    }
  });

  const violations = [];
  for (const file of files) {
    for (const hit of scanFile(file)) {
      violations.push(
        `${relative(REPO_ROOT, file).replaceAll('\\', '/')}:${hit.line}: ${hit.text}`
      );
    }
  }

  console.log(`i18n hardcode scan: ${files.length} source files checked.`);
  if (violations.length > 0) {
    console.error(`\nI18N HARDCODE VIOLATIONS (${violations.length}):`);
    for (const v of violations) console.error(`  - ${v}`);
    console.error(
      '\nMove user-visible Chinese strings into src/lib/i18n (en.ts + zh-CN.ts), or add an inline `i18n-ignore` marker for an intentional exception.'
    );
    process.exit(1);
  }
  console.log('No hardcoded Chinese in shipped source outside i18n dictionaries.');
}

main();
