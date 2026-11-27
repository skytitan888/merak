// SPDX-License-Identifier: MIT

import { defineConfig, devices } from '@playwright/test';

/**
 * M1S2 WebView 级 E2E 底座。
 *
 * 架构取舍（见 ADR-0053）：不引入 Tauri WebDriver（需编译 Rust 二进制 + 平台
 * webdriver，沙箱内重且不稳），改为 Playwright 驱动 Vite dev server，并在每个
 * 页面初始化前注入 Tauri 运行时 shim（e2e/support/tauriShim.ts），让纯 React SPA
 * 在无原生壳的浏览器里走真实的 ipc/useEvent 代码路径。真实 Tauri 原生集成边界
 * （窗口/托盘/快捷键/UIA）仍由 Rust 单测与非沙箱真机验收覆盖。
 *
 * 复用 vite.config.ts 的 1420 端口与 strictPort，dev server 与 `pnpm tauri:dev`
 * 同一条 Vite 管道；CI 与本地都用 chromium 无头，跨浏览器矩阵留后续。
 */
const PORT = 1420;
// 与 Vite dev server 实际监听地址保持一致（vite 默认绑 localhost 而非 127.0.0.1），
// 否则 Playwright 的 url 探活会因主机名不匹配超时，而服务器本身已就绪。
const BASE_URL = `http://localhost:${PORT}`;

export default defineConfig({
  testDir: './e2e',
  // E2E 涉及真实服务器启动与事件等待，给足超时；默认 30s 断言仍由各 spec 控制。
  timeout: 60_000,
  expect: { timeout: 15_000 },
  fullyParallel: false,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  workers: 1,
  reporter: process.env.CI ? [['github'], ['html', { open: 'never' }]] : 'list',
  use: {
    baseURL: BASE_URL,
    // 固定宽视口确保 AppShell 走 wide 档、NavRail 展开；同时让 axe 对比/布局确定性可复现。
    viewport: { width: 1440, height: 900 },
    trace: 'on-first-retry',
    screenshot: 'only-on-failure',
    video: 'retain-on-failure',
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
  webServer: {
    // dev 模式免构建即可服务；strictPort 保证端口漂移时直接失败而非静默连错。
    command: 'pnpm dev',
    url: `${BASE_URL}/`,
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
    stdout: 'pipe',
    stderr: 'pipe',
  },
});
