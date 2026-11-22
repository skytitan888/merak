/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Tauri 2.x 约定端口 1420；strictPort 防止端口漂移导致 tauri.conf 白名单失配。
// E1S2 接入 @tauri-apps/cli 后，TAURI_DEV_HOST 环境变量用于 WSL/局域网真机调试。
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // exactOptionalPropertyTypes 下不能给可选属性显式传 undefined，用条件展开保持属性缺席。
    ...(host ? { host, hmr: { protocol: 'ws' as const, host, port: 1421 } } : {}),
    watch: {
      // Rust 侧变更由 cargo/tauri 监听，Vite 忽略避免双触发热更新。
      ignored: ['**/src-tauri/**'],
    },
  },
  // E1S5 测试底座：Vitest 与应用共用同一条 Vite/esbuild 管道与 React 插件。
  test: {
    // jsdom 提供 DOM；组件测试经 @testing-library/react 在仿真浏览器环境运行。
    environment: 'jsdom',
    // 每个测试文件前注入 jest-dom 匹配器与 Tauri 运行时替身（见 setup）。
    setupFiles: ['./src/test/setup.ts'],
    // 显式圈定测试文件，避免误扫 .toolchain 与 node_modules 内的同名 spec。
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
    globals: true,
    css: false,
  },
});
