// SPDX-License-Identifier: MIT

/**
 * 纯函数 unified diff 解析（M1S12，F4 前端）。
 *
 * 后端 `git diff <commit> <tree>` 产出标准 unified diff 文本。这里只做零信任的结构化解析，
 * 不做任何 HTML 拼接——渲染交给 React 文本节点（默认转义），从根上杜绝 diff 内容里的
 * 脚本注入（沿用 E4S4 不引 rehype-raw 的安全纪律）。
 *
 * 解析目标是「按文件分组 + 行级增删标记」，足以支撑同屏审查与逐项/整批接受的交互：
 * - `diff --git a/x b/x` 起一个新文件块（兼容 `--- /+++ ` 旧式头）；
 * - `@@` 行是 hunk 头，原样保留但不参与增删分类；
 * - `+`/`-` 开头（且不是 `+++`/`---` 文件头）记为增/删行；其余为上下文行。
 * 解析失败或空串都返回空数组，由视图走空态而非抛错。
 */

export type DiffLineKind = 'context' | 'add' | 'remove' | 'hunk';

export interface DiffLine {
  kind: DiffLineKind;
  /** 原始行文本（含前缀字符），渲染时原样输出、由 React 转义。 */
  text: string;
}

export interface DiffFile {
  /** `diff --git a/path b/path` 解析出的新侧路径；解析不到时回退整行。 */
  path: string;
  lines: DiffLine[];
  /** 该文件块内新增行数（不含 +++ 文件头）。 */
  additions: number;
  /** 该文件块内删除行数（不含 --- 文件头）。 */
  deletions: number;
}

const DIFF_GIT_PREFIX = 'diff --git ';
const HUNK_PREFIX = '@@';
const OLD_FILE_PREFIX = '--- ';
const NEW_FILE_PREFIX = '+++ ';

/** 从 `diff --git a/foo b/foo` 提取路径；优先取 b/ 新侧，剥离 `b/` 前缀。 */
function extractGitPath(header: string): string {
  const match = / b\/(.+)$/.exec(header);
  if (match) {
    const path = match[1];
    return path ? path.trim() : header;
  }
  return header;
}

/** 从 `+++ b/path` 或 `--- a/path` 提取路径，`/dev/null` 表示该侧不存在（新增/删除文件）。 */
function extractSidePath(header: string): string {
  const body = header.slice(4).trim();
  if (body === '/dev/null') return '/dev/null';
  const noPrefix = body.replace(/^[ab]\//, '');
  return noPrefix;
}

export function parseUnifiedDiff(diff: string): DiffFile[] {
  if (typeof diff !== 'string' || diff.trim() === '') return [];

  const files: DiffFile[] = [];
  let current: DiffFile | null = null;

  const ensureFile = (path: string): DiffFile => {
    if (current) return current;
    current = { path, lines: [], additions: 0, deletions: 0 };
    files.push(current);
    return current;
  };

  for (const rawLine of diff.split('\n')) {
    // split 末尾的空串（结尾换行产生）忽略，避免渲染幽灵行。
    if (rawLine === '' && current === null) continue;

    if (rawLine.startsWith(DIFF_GIT_PREFIX)) {
      current = { path: extractGitPath(rawLine), lines: [], additions: 0, deletions: 0 };
      files.push(current);
      continue;
    }

    // 没有 diff --git 头时（理论上 git 一定带，但保持宽容），用 +++ 侧路径开块。
    if (rawLine.startsWith(NEW_FILE_PREFIX)) {
      const path = extractSidePath(rawLine);
      current ??= ensureFile(path === '/dev/null' ? 'unknown' : path);
      current.lines.push({ kind: 'hunk', text: rawLine });
      continue;
    }
    if (rawLine.startsWith(OLD_FILE_PREFIX)) {
      current ??= ensureFile(extractSidePath(rawLine));
      current.lines.push({ kind: 'hunk', text: rawLine });
      continue;
    }

    // diff 前置元信息（index/old mode/new mode 等）在首个文件块前出现时，挂到一个缓冲块。
    current ??= ensureFile('(preamble)');

    if (rawLine.startsWith(HUNK_PREFIX)) {
      current.lines.push({ kind: 'hunk', text: rawLine });
    } else if (rawLine.startsWith('+')) {
      current.lines.push({ kind: 'add', text: rawLine });
      current.additions += 1;
    } else if (rawLine.startsWith('-')) {
      current.lines.push({ kind: 'remove', text: rawLine });
      current.deletions += 1;
    } else {
      current.lines.push({ kind: 'context', text: rawLine });
    }
  }

  // 只有 preamble、没有真实文件差异的结果对 UI 无意义，过滤掉。
  return files.filter((file) => file.path !== '(preamble)' || file.additions + file.deletions > 0);
}

/** 汇总整个 diff 的增删行数，供视图顶部统计。 */
export function summarizeDiff(files: DiffFile[]): { additions: number; deletions: number } {
  return files.reduce(
    (total, file) => ({
      additions: total.additions + file.additions,
      deletions: total.deletions + file.deletions,
    }),
    { additions: 0, deletions: 0 }
  );
}
