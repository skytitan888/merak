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
});
