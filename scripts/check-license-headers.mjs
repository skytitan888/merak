#!/usr/bin/env node
// SPDX-License-Identifier: MIT

/**
 * M1S29 许可治理：校验仓库自有源文件的 SPDX 许可头与根许可文件存在性。
 *
 * - 零第三方依赖，仅用 Node 内置 fs/path（GHA runner 与本机均可直接跑）。
 * - 检查模式（默认）：发现缺失即非零退出，供 CI 拦截缺头的新文件。
 * - 修复模式（--fix）：对缺头文件就地插入 SPDX 行；shebang（#!）文件插在 shebang 之后。
 *
 * 生成产物（src/lib/ipc/bindings.ts）与依赖/构建目录不在自有源码范围内，显式排除。
 */

import { readFileSync, writeFileSync, existsSync, readdirSync } from 'node:fs';
import { join, relative, extname } from 'node:path';

const ROOT = process.cwd();
const FIX = process.argv.includes('--fix');
const SPDX_LINE = 'SPDX-License-Identifier: MIT';

// 自有源码根：Rust crate 与前端 src，外加根级配置脚本与 scripts/。
const SCAN_ROOTS = ['src-tauri/src', 'src', 'scripts'];
const INCLUDE_EXT = new Set(['.rs', '.ts', '.tsx', '.js', '.mjs', '.cjs']);
// 目录名或文件名命中即跳过（依赖、构建产物、生成代码）。
const EXCLUDE_PARTS = new Set(['node_modules', 'target', 'dist', '.toolchain', 'gen']);
const EXCLUDE_FILES = new Set(['bindings.ts']);

const REQUIRED_LICENSE_FILES = ['LICENSE', 'LICENSE-FSL.md'];

/** @type {{missingLicenseFiles: string[], files: string[]}} */
function collectFiles() {
  const files = [];
  const walk = (dir) => {
    let entries;
    try {
      entries = readdirSync(join(ROOT, dir), { withFileTypes: true });
    } catch {
      return; // 根不存在时静默（脚本对部分 checkout 稳健）。
    }
    for (const entry of entries) {
      const rel = join(dir, entry.name);
      if (entry.isDirectory()) {
        if (!EXCLUDE_PARTS.has(entry.name)) walk(rel);
        continue;
      }
      if (!INCLUDE_EXT.has(extname(entry.name))) continue;
      if (EXCLUDE_FILES.has(entry.name)) continue;
      files.push(rel);
    }
  };
  for (const root of SCAN_ROOTS) walk(root);
  return {
    files: files.sort(),
    missingLicenseFiles: REQUIRED_LICENSE_FILES.filter((name) => !existsSync(join(ROOT, name))),
  };
}

/** 按语言注释风格拼许可头（Rust 与 JS 家族均支持 // 行注释）。 */
function licenseHeader() {
  return `// ${SPDX_LINE}`;
}

/** shebang 检测：仅文件首行以 #! 开头时成立。 */
function startsWithShebang(content) {
  const firstLineEnd = content.indexOf('\n');
  const firstLine = firstLineEnd === -1 ? content : content.slice(0, firstLineEnd);
  return firstLine.startsWith('#!');
}

function withHeader(content, header) {
  if (startsWithShebang(content)) {
    const nl = content.indexOf('\n');
    return `${content.slice(0, nl + 1)}${header}\n${content.slice(nl + 1)}`;
  }
  return `${header}\n\n${content}`;
}

function main() {
  const { files, missingLicenseFiles } = collectFiles();
  const failures = [];
  let fixed = 0;

  for (const file of files) {
    const abs = join(ROOT, file);
    const content = readFileSync(abs, 'utf8');
    const header = licenseHeader();
    // 头必须出现在前两行（shebang 场景允许首行让位），避免字符串里偶然出现 SPDX 误判。
    const probeLines = startsWithShebang(content) ? 2 : 1;
    const head = content
      .split('\n')
      .slice(0, probeLines + 1)
      .join('\n');
    if (head.includes(header)) continue;

    if (FIX) {
      writeFileSync(abs, withHeader(content, header), 'utf8');
      fixed += 1;
    } else {
      failures.push(relative(ROOT, abs));
    }
  }

  for (const name of missingLicenseFiles) {
    failures.push(`required license file missing: ${name}`);
  }

  if (FIX) {
    console.log(`[license] fixed ${fixed} file(s); scanned ${files.length} source file(s).`);
    if (missingLicenseFiles.length > 0) {
      console.error(`[license] missing license files: ${missingLicenseFiles.join(', ')}`);
      process.exit(1);
    }
    return;
  }

  if (failures.length > 0) {
    console.error('[license] SPDX header / license file check FAILED:');
    for (const item of failures) console.error(`  - ${item}`);
    console.error('\nRun `pnpm license:fix` to insert missing headers, then commit the result.');
    process.exit(1);
  }
  console.log(
    `[license] OK: ${files.length} source file(s) carry SPDX headers; license files present.`
  );
}

main();
