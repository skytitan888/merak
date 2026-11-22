# ADR-0025：测试底座——Vitest 前端测试、Tauri IPC 替身与仓外临时目录守卫

- 状态：Accepted
- 日期：2026-11-22
- 关联：`research/merak-m0-breakdown.md` §2.2（windows-gnu 与 tempfile 工程教训）、E1S5 卡（breakdown 五步验收）、ADR-0004（统一 manifest 注入）、ADR-0007（事件总线桥接）、ADR-0024（timeline，其"无前端单测"边界由本 ADR 闭环）

## 背景

M0 前 24 个 Story 的前端只有 `pnpm lint:web`（tsc + eslint + prettier）类型/风格门禁，无运行期验证；Rust 侧有 140+ 单测与集成测试，但 §2.2 记录的两个 Windows 工程隐患缺少可执行回归：① windows-gnu 测试二进制缺 Common-Controls v6 SxS manifest 导致 0xC0000139；② `tempfile` 在工作区内建临时目录时向上命中仓库 `.git`，使"需要非 Git 环境"的用例误判 `is_repo = true`。E1S5 要同时补齐前端测试能力、Tauri IPC 可替身性，以及第二条隐患的守卫与文档。

## 决策

1. **前端测试栈固定为 Vitest 5 + jsdom + Testing Library（react/dom/jest-dom），零额外运行时框架。** `vite.config.ts` 加 `test` 块（jsdom 环境、`src/test/setup.ts` 全局装配、`src/**/*.{test,spec}.{ts,tsx}` 收集、`globals: true`、`css: false`），复用既有 Vite 管线不新建独立编译链；`package.json` 加 `test`/`test:watch` 脚本。测试分三层：纯函数逻辑（timeline `types.test.ts`，无 DOM）、组件 RTL（`TimelinePanel.test.tsx`，验证 ARIA/live region/事件驱动）、数据 hook（`useSessions.test.ts`，`renderHook` + IPC 替身验证首载/创建/错误/去抖），共 18 用例。

2. **Tauri 替身按 2.12.5 真实内部契约建模，不包装应用自有 `ipc` Proxy。** 读 `@tauri-apps/api` 源码确认：`invoke` 直调 `window.__TAURI_INTERNALS__.invoke`；事件 `listen` 先 `transformCallback` 拿数字 id，再走命令 `plugin:event|listen`，回调信封是 `{id,event,payload}`，另有 `__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener`。`src/test/mockTauri.ts` 据此建最小运行时：命令按名分发（未注册显式 reject 逼测试声明依赖）、事件三命令内建（listen/unlisten/emit 内存发布订阅）、callback 注册表；`resetMockTauriRuntime` 在 `afterEach` 重装保证隔离。替身位于测试专用目录、不进生产 bundle，应用代码零改动。

3. **`is_repo` 是纯词法路径守卫，刻意不 canonicalize。** 新增 `core::paths::is_repo(start)` 逐级 `parent()` 探测 `.git`（文件与目录都认，覆盖 git worktree）；不解析符号链接/junction，因为 junction 方案的价值正是让同一物理目录在**逻辑路径**上向上看不到 `.git`。配套 `test_temp_root()` 优先读 `TEST_TMPDIR`（CI 固定仓外值），回退 `std::env::temp_dir()`。单测覆盖真仓库/嵌套目录/worktree 式 `.git` 文件/空白 env 回退；本机 TMP 被重定向进仓时负向用例诚实 skip 而非假绿。

4. **集成测试用 skip 机制承载环境前提，CI 跑完整断言。** `tests/paths_guard.rs` 在配置好的仓外临时根下建目录断言 `is_repo == false`，再放 `.git` 反向对照证明守卫非恒 false；两个前提（临时根在仓内、当前进程无权在仓外建目录——实测受限沙箱/安全软件会让新编译测试 exe 写仓外目录报 os error 5）不满足时打印修复指引并 skip。三个 cargo 包装器统一注入 `TEST_TMPDIR=%LOCALAPPDATA%\Temp\merak-test-tmp`（`if not defined` 不覆盖 CI 自带值）；经仓外 junction（逻辑无 `.git`、物理落工作区内）实测 happy path 完整通过。

5. **windows-gnu manifest 只复述现状，不重新引入 env 开关。** 拆解文档设想的 `MERAK_TEST_COMMON_CONTROLS_MANIFEST` 门控在 E3S1 已被 ADR-0004 的 `build.rs` 统一方案取代（`new_without_app_manifest()` + `embed_resource::compile_for_everything()` 把同一份 v6 manifest 注入 bin/test/bench/lib 全部 target，无需任何 env）。本 Story 只在文档记录"默认 MSVC、gnu 分支由 build.rs 统一覆盖、该 env 已废弃"，不复活手写 rc 定位。

6. **沙箱边界显式登记。** workspace-write 下 Vitest 因 esbuild spawn 报 EPERM、测试 exe 写仓外目录被拒，二者都需在提权环境运行；这属于本机 DSH/安全软件约束而非代码缺陷，CI（GitHub Actions，E1S4 落地）天然没有该限制，文档写明本机验证方式与 CI 预期。

## 后果

- 正：前端从此有运行期回归（18 用例覆盖纯逻辑/组件/hook 三层），Tauri 替身与官方内部契约对齐使组件测试不依赖 WebView；`is_repo` 守卫让 §2.2 的 tempfile 误判有了可执行回归，CI 固定 `TEST_TMPDIR` 后稳定跑完整断言；新增依赖仅 devDependencies（59 包），生产 bundle 零影响。
- 边界：替身是对 Tauri 2.12.5 内部 API 的手工建模，升级 `@tauri-apps/api` 大版本时需按其源码复核 `mockTauri.ts`；集成测试在本机受限环境走 skip（已用 junction 单独验证 happy path），完整断言依赖 CI；前端测试不追求覆盖率指标，M0 只建范式与关键路径用例，扩充随各 Story 自然进行。
- 不做：不引入 Playwright/WebDriver 等端到端框架（WebView 级 E2E 留 M1）；不改 `build.rs` manifest 方案；不把测试工具依赖打进生产依赖；不实现 gnu target 的 CI job（默认 target 锁定 MSVC）。
