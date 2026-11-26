// SPDX-License-Identifier: MIT

/**
 * M1S29 第三方依赖 SPDX 汇总生成器（零第三方依赖，纯 Node 内置模块）。
 *
 * 数据来源（全部离线可读）：
 * - Rust：根 Cargo.lock 的 [[package]] 块（name/version/source）。lock 文件通常不带
 *   license 字段，因此 Rust crate 的许可一律标 NOASSERTION，并注明复核入口，绝不臆造。
 * - 前端：pnpm 虚拟 store 内各包 package.json 的 name/version/license（.pnpm 目录树下）。
 *
 * 输出 docs/third-party-licenses.md：分 Rust 与 JS 两节，按名称排序；缺失或非 SPDX
 * 表达式的许可标 NOASSERTION（SPDX 规范的诚实约定）。脚本可重复运行、确定性输出。
 */

import { readFileSync, writeFileSync, readdirSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const ROOT = process.cwd();
const OUT = join(ROOT, 'docs', 'third-party-licenses.md');
const NO_ASSERTION = 'NOASSERTION';

/** 极简 Cargo.lock 块解析：按 [[package]] 切段，抽取标量键。 */
function parseCargoLock(text) {
  const packages = [];
  const blocks = text.split('[[package]]').slice(1);
  for (const block of blocks) {
    const get = (key) => {
      const m = block.match(new RegExp(`^${key}\\s*=\\s*"([^"]*)"`, 'm'));
      return m ? m[1] : undefined;
    };
    const name = get('name');
    const version = get('version');
    const source = get('source');
    if (name && version) packages.push({ name, version, source });
  }
  return packages;
}

/** 递归收集某目录下的 package.json（跳过 .bin 等非包目录）。 */
function collectPackageJson(dir, acc) {
  let entries;
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch {
    return acc;
  }
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    if (entry.name === '.bin' || entry.name.startsWith('.')) continue;
    const child = join(dir, entry.name);
    const manifest = join(child, 'package.json');
    if (existsSync(manifest)) {
      try {
        const pkg = JSON.parse(readFileSync(manifest, 'utf8'));
        if (pkg.name && pkg.version) acc.push(pkg);
      } catch {
        // 损坏/非 JSON 的清单跳过，不计入汇总。
      }
    }
    // pnpm 的作用域包多一层 node_modules/@scope/pkg，递归一层即可覆盖。
    if (entry.name.startsWith('@')) collectPackageJson(child, acc);
  }
  return acc;
}

/** 规范化 license 字段：字符串保留，对象/缺失/空串归一为 NOASSERTION。 */
function normalizeLicense(pkg) {
  const lic = pkg.license;
  if (typeof lic === 'string' && lic.trim()) return lic.trim();
  if (Array.isArray(lic) && lic.length) return lic.join(' OR ');
  return NO_ASSERTION;
}

function main() {
  // ---- Rust ----
  const lockText = readFileSync(join(ROOT, 'Cargo.lock'), 'utf8');
  const cargo = parseCargoLock(lockText)
    .filter((p) => typeof p.source === 'string' && p.source.includes('crates.io'))
    .map((p) => ({ name: p.name, version: p.version, license: NO_ASSERTION }))
    .sort((a, b) => a.name.localeCompare(b.name));

  // ---- JS（pnpm 虚拟 store）----
  const pnpmRoot = join(ROOT, 'node_modules', '.pnpm');
  const jsPkgs = [];
  if (existsSync(pnpmRoot)) {
    for (const storeDir of readdirSync(pnpmRoot, { withFileTypes: true })) {
      if (!storeDir.isDirectory()) continue;
      const nm = join(pnpmRoot, storeDir.name, 'node_modules');
      if (existsSync(nm)) collectPackageJson(nm, jsPkgs);
    }
  }
  // 同名同版本去重（pnpm 可能为不同 peer 组合存多份）。
  const jsSeen = new Set();
  const js = jsPkgs
    .map((p) => ({ name: p.name, version: p.version, license: normalizeLicense(p) }))
    .filter((p) => {
      const key = `${p.name}@${p.version}`;
      if (jsSeen.has(key)) return false;
      jsSeen.add(key);
      return true;
    })
    .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

  const jsNoAssertion = js.filter((p) => p.license === NO_ASSERTION).length;
  const generated = new Date().toISOString().slice(0, 10);

  const lines = [];
  lines.push('# 第三方依赖许可汇总（Third-Party License Report）');
  lines.push('');
  lines.push(`> 由 \`scripts/gen-license-report.mjs\` 生成于 ${generated}，可重复运行。`);
  lines.push(
    '> 项目自身代码以 MIT 许可发布，见根目录 [LICENSE](../LICENSE) 与 [ADR-0002](../docs/adr/0002-open-core-dual-licensing.md)。'
  );
  lines.push('');
  lines.push(`本文件汇总构建依赖图中的第三方包：Rust crates.io 依赖 **${cargo.length}** 个，`);
  lines.push(`前端 npm 依赖 **${js.length}** 个（已按 name@version 去重）。`);
  lines.push('');
  lines.push('## 许可计数（前端）');
  lines.push('');
  const counts = new Map();
  for (const p of js) counts.set(p.license, (counts.get(p.license) ?? 0) + 1);
  const sortedCounts = [...counts.entries()].sort(
    (a, b) => b[1] - a[1] || a[0].localeCompare(b[0])
  );
  lines.push('| SPDX 许可 | 包数 |');
  lines.push('| --- | ---: |');
  for (const [lic, n] of sortedCounts) lines.push(`| ${lic} | ${n} |`);
  lines.push('');
  lines.push('## Rust 依赖（crates.io）');
  lines.push('');
  lines.push('Cargo.lock 不内联许可字段，下表 SPDX 列统一标 `NOASSERTION`；发布前应通过');
  lines.push(
    '`cargo deny` 或 crates.io 元数据复核（见文末后续项），不在此凭记忆填写以免法律歧义。'
  );
  lines.push('');
  lines.push('| Crate | 版本 | SPDX |');
  lines.push('| --- | --- | --- |');
  for (const p of cargo) lines.push(`| ${p.name} | ${p.version} | ${p.license} |`);
  lines.push('');
  lines.push('## 前端依赖（npm / pnpm）');
  lines.push('');
  if (jsNoAssertion > 0) {
    lines.push(
      `其中 ${jsNoAssertion} 个包的 package.json 未声明或许可字段非标准，标 \`NOASSERTION\` 待人工复核。`
    );
    lines.push('');
  }
  lines.push('| 包 | 版本 | SPDX |');
  lines.push('| --- | --- | --- |');
  for (const p of js) lines.push(`| ${p.name} | ${p.version} | ${p.license} |`);
  lines.push('');
  lines.push('## 后续复核项');
  lines.push('');
  lines.push('- 引入 `cargo deny`（离线配置文件 + CI 步骤）补齐 Rust 侧 SPDX 与许可黑名单校验。');
  lines.push('- 对 `NOASSERTION` 包逐个核对仓库 LICENSE 文件，确认与 MIT 核心分发兼容。');
  lines.push('- FSL-1.1-MIT 仅适用未来 M2+ 企业模块，当前依赖图不涉及 FSL 许可的自有代码。');
  lines.push('');

  writeFileSync(OUT, lines.join('\n'), 'utf8');
  console.log(
    `[license-report] rust=${cargo.length} js=${js.length} js-noassertion=${jsNoAssertion} -> ${OUT}`
  );
}

main();
