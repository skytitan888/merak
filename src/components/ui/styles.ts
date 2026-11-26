// SPDX-License-Identifier: MIT

// E2S5 组件样式统一入口：用 Vite 的 glob eager 导入收集并注入所有组件 CSS。
// 新增组件只要在同目录放 *.css 即自动纳入，无需回到这里登记。
// 应用入口 import 一次本文件（或经 barrel 侧效应），样式即全局生效。
import.meta.glob('./**/*.css', { eager: true });
