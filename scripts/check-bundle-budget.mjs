// SPDX-License-Identifier: MIT

/**
 * 前端产物体积预算门禁（M1S4，零第三方依赖）。
 *
 * 扫描 dist/assets 下的 JS/CSS，按 gzip 体积汇总并对照预算：
 * - entry：首屏立即加载的主 chunk，决定冷启动下载量（markdown 之外的 JS）；
 * - markdown：react-markdown/remark-gfm lazy chunk，首屏不加载，单独给宽松预算；
 * - totalJs：全部 JS 的 gzip 总和，长期对照 ADR-0010 的体积账；
 * - css：样式总量。
 * 任一超预算即 exit 1；CI 在 vite build 后调用。
 */
import { createReadStream, readdirSync, statSync } from 'node:fs';
import { extname, join } from 'node:path';
import { createGzip } from 'node:zlib';
import { fileURLToPath } from 'node:url';

const DEFAULT_DIST = fileURLToPath(new URL('../dist/assets/', import.meta.url));
const distDir = process.argv[2] ?? DEFAULT_DIST;

/** gzip 字节预算（KB）。entry 对照 ADR-0010 单包 125KB gzip，markdown 独立分包后给 96KB。 */
const BUDGET_KB = {
  entry: 160,
  markdown: 96,
  totalJs: 360,
  css: 16,
};

function listFiles(dir, ext) {
  return readdirSync(dir)
    .filter((name) => extname(name) === ext)
    .map((name) => join(dir, name));
}

function gzipSize(file) {
  return new Promise((resolve, reject) => {
    let size = 0;
    const gzip = createGzip({ level: 9 });
    const stream = createReadStream(file);
    stream.on('error', reject);
    gzip.on('error', reject);
    gzip.on('data', (chunk) => {
      size += chunk.length;
    });
    gzip.on('end', () => resolve(size));
    stream.pipe(gzip);
  });
}

const toKb = (bytes) => Math.round((bytes / 1024) * 100) / 100;

async function main() {
  const jsFiles = listFiles(distDir, '.js');
  const cssFiles = listFiles(distDir, '.css');
  if (jsFiles.length === 0) {
    console.error(`No JS chunks found under ${distDir}; run vite build first.`);
    process.exit(1);
  }

  // markdown lazy 链由两个命名 chunk 组成（react-markdown 与其依赖 remark-gfm），
  // 两者首屏都不加载，统一归 markdown 类；其余 JS 视为首屏 entry。
  const MARKDOWN_CHUNK = /(markdown|remark-gfm)/i;

  const rows = [];
  for (const file of jsFiles) {
    const raw = statSync(file).size;
    const gz = await gzipSize(file);
    const name = file.split(/[\\/]/).pop() ?? file;
    const kind = MARKDOWN_CHUNK.test(name) ? 'markdown' : 'entry';
    rows.push({ name, kind, raw, gz });
  }

  const cssSizes = await Promise.all(cssFiles.map((f) => gzipSize(f)));
  const cssTotal = cssSizes.reduce((sum, n) => sum + n, 0);
  const totalJsGz = rows.reduce((sum, r) => sum + r.gz, 0);
  const entryMax = rows.filter((r) => r.kind === 'entry').reduce((m, r) => Math.max(m, r.gz), 0);
  const markdownMax = rows
    .filter((r) => r.kind === 'markdown')
    .reduce((m, r) => Math.max(m, r.gz), 0);

  const violations = [];
  if (toKb(entryMax) > BUDGET_KB.entry) {
    violations.push(`entry chunk ${toKb(entryMax)}KB > ${BUDGET_KB.entry}KB`);
  }
  if (markdownMax > 0 && toKb(markdownMax) > BUDGET_KB.markdown) {
    violations.push(`markdown chunk ${toKb(markdownMax)}KB > ${BUDGET_KB.markdown}KB`);
  }
  if (toKb(totalJsGz) > BUDGET_KB.totalJs) {
    violations.push(`total JS gzip ${toKb(totalJsGz)}KB > ${BUDGET_KB.totalJs}KB`);
  }
  if (toKb(cssTotal) > BUDGET_KB.css) {
    violations.push(`CSS gzip ${toKb(cssTotal)}KB > ${BUDGET_KB.css}KB`);
  }

  console.log('Bundle budget report (gzip):');
  for (const r of rows) {
    console.log(`  [${r.kind.padEnd(8)}] ${r.name}: raw=${toKb(r.raw)}KB gzip=${toKb(r.gz)}KB`);
  }
  console.log(`  CSS total gzip=${toKb(cssTotal)}KB (budget ${BUDGET_KB.css}KB)`);
  console.log(`  JS total gzip=${toKb(totalJsGz)}KB (budget ${BUDGET_KB.totalJs}KB)`);

  if (violations.length > 0) {
    console.error('\nBUNDLE BUDGET VIOLATIONS:');
    for (const v of violations) {
      console.error(`  - ${v}`);
    }
    process.exit(1);
  }
  console.log('\nAll bundle budgets within limits.');
}

main().catch((err) => {
  console.error('bundle budget check failed:', err);
  process.exit(1);
});
