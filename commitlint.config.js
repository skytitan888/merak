// Conventional Commits 1.0。type 白名单与 docs/commit-conventions.md 保持单一事实源。
export default {
  extends: ['@commitlint/config-conventional'],
  rules: {
    'type-enum': [
      2,
      'always',
      [
        'feat', // 新功能
        'fix', // 缺陷修复
        'docs', // 文档 only
        'style', // 格式（不影响代码含义）
        'refactor', // 重构（非 feat/fix）
        'perf', // 性能优化
        'test', // 测试增补/修正
        'build', // 构建系统、依赖（Cargo/pnpm/tauri.conf）
        'ci', // CI 配置与脚本
        'chore', // 杂项（不修改 src/测试）
        'revert', // 回滚提交
      ],
    ],
    'subject-case': [0],
    'header-max-length': [2, 'always', 100],
    'body-max-line-length': [2, 'always', 200],
  },
};
