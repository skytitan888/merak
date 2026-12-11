// ESLint 9 flat config。类型感知规则仅作用于 src/（tsconfig include 范围）；
// 配置文件与脚本走非类型感知块，避免 Node 全局与 process 误报。
import js from '@eslint/js';
import tseslint from 'typescript-eslint';
import reactHooks from 'eslint-plugin-react-hooks';
import prettier from 'eslint-config-prettier';
import globals from 'globals';

export default tseslint.config(
  {
    ignores: [
      'dist/**',
      'node_modules/**',
      'target/**',
      // 工具链产物（本地 MCP server 依赖、Playwright Edge profile/扩展），非项目源码；
      // 与 check-license-headers 的 EXCLUDE_PARTS 保持同一排除面。
      '.toolchain/**',
      'src-tauri/**',
      'src-tauri/icons/**',
      // tauri-specta 生成的绑定：内部含 specta 固定输出（type 别名/断言），不手改也不参与 lint。
      'src/lib/ipc/bindings.ts',
      // Playwright E2E：独立工具链（自带类型检查），不纳入主 tsc/eslint 严格门禁，仅 Prettier 格式化。
      'e2e/**',
      'playwright.config.ts',
      // Playwright 产物
      'playwright-report/**',
      'test-results/**',
    ],
  },
  js.configs.recommended,
  // 应用源码：严格类型感知（project service 自动发现 tsconfig.json）
  {
    files: ['src/**/*.{ts,tsx}'],
    extends: [...tseslint.configs.recommendedTypeChecked, ...tseslint.configs.stylisticTypeChecked],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: {
      'react-hooks': reactHooks,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      // tsc 的 noUnusedLocals/noUnusedParameters 已硬拦，ESLint 侧降为 warning 减少双报
      '@typescript-eslint/no-unused-vars': 'warn',
      // M0 开发期允许 console（E1S6 日志底座落地后再收窄为结构化日志）
      'no-console': 'off',
    },
  },
  // 构建配置与脚本：Node 环境、不做类型感知
  {
    files: ['*.{js,mjs,cjs,ts}', 'scripts/**/*.{js,mjs,cjs}'],
    extends: [...tseslint.configs.recommended],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.node,
    },
    rules: {
      '@typescript-eslint/no-require-imports': 'off',
    },
  },
  // 必须放最后：关闭与 Prettier 冲突的格式化规则
  prettier
);
