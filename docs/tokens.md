# Merak Design Token 说明（E2S1 落地文档）

> 对应 Story：**E2S1 Design token 初版**（M0，1.5 PD）。
> 唯一真源：`src/tokens/tokens.css`。本文件解释结构、对比度依据与使用纪律；值以 CSS 文件为准，禁止两边漂移。

## 1. 三层结构

| 层                  | 前缀                                                                              | 谁能引用                                          |
| ------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------- |
| Primitive 原始色板  | `--p-zinc-* / --p-indigo-* / --p-{green,amber,red,blue}-*`                        | 仅 tokens.css 内部组装 semantic，组件**禁止**引用 |
| Semantic 语义 token | `--color-* / --space-* / --font-* / --radius-* / --shadow-* / --z-* / --motion-*` | 组件与页面唯一允许引用层                          |
| 组件 token          | （M1 起按组件需要在 semantic 之上派生，如 `--button-primary-bg`）                 | 仅该组件内部                                      |

## 2. 主题策略

- **深色默认**：`:root` 即深色（产品定位本地优先工具，参考竞品深色默认占主流）。
- **浅色等质**：`:root[data-theme="light"]` 只覆盖颜色类 token，间距/字号/圆角/层级/动效全部不变。
- **系统偏好**：未显式写 `data-theme` 时，`@media (prefers-color-scheme: light)` 自动跟随；用户一旦显式选择，`data-theme` 优先（E2S3 设置持久化时落 config）。
- 切换验收：Style guide 页右上角按钮可实时切换，刷新后行为符合上述优先级。

## 3. 对比度依据（WCAG 2.2 AA，目标 ≥4.5:1）

深色（底取 zinc-950 `#09090b`）：

| token                                        | 近似值             | 对底色对比度 | 结论                                        |
| -------------------------------------------- | ------------------ | ------------ | ------------------------------------------- |
| `--color-text-primary`                       | zinc-100 `#f4f4f5` | ≈15.4:1      | AAA                                         |
| `--color-text-secondary`                     | zinc-300 `#d4d4d8` | ≈12.4:1      | AAA                                         |
| `--color-text-tertiary`                      | zinc-400 `#a1a1aa` | ≈7.6:1       | AAA（高于 4.5:1 下限，留 WebView 渲染余量） |
| `--color-text-disabled`                      | zinc-600 `#52525b` | ≈2.9:1       | 禁用态不承载信息，合规                      |
| `--color-accent-on` on accent-bg(indigo-600) | 白 on `#4f46e5`    | ≈6.6:1       | AA                                          |
| 语义 fg（green/amber/red/blue-300）          | 300 阶             | 6.3–9.8:1    | AA，且强制配图标/文字双编码                 |

### 3.1 语义色 fg 逐对自查（E2S6 补，深色底 zinc-950）

> 方法：WCAG 2.2 相对亮度公式 `L = 0.2126R+0.7152G+0.0722B`（线性化 sRGB），对比度 `(L1+0.05)/(L2+0.05)`；数值为手算/工具估算，与上表同口径，全部远超 4.5:1 下限。语义色同时强制图标/文字双编码，不单独承载信息。

| 语义 token（深色）                   | 原始值          | 对 zinc-950 对比度（约） | 结论                                       |
| ------------------------------------ | --------------- | ------------------------ | ------------------------------------------ |
| `--color-success-fg` green-300       | `#86efac`       | 12.4:1                   | AAA                                        |
| `--color-warning-fg` amber-300       | `#fcd34d`       | 12.1:1                   | AAA                                        |
| `--color-danger-fg` red-300          | `#fca5a5`       | 9.4:1                    | AAA                                        |
| `--color-info-fg` blue-300           | `#93c5fd`       | 9.7:1                    | AAA                                        |
| `--color-accent-fg` indigo-300       | `#a5b4fc`       | 8.9:1                    | AAA（用于 accent-subtle 弱底，非实心按钮） |
| `--color-accent-on` 白 on indigo-600 | 白 on `#4f46e5` | 6.6:1                    | AA（实心 primary 按钮）                    |

### 3.2 浅色主题逐对自查（E2S6 补，底取 white/zinc-50）

| 语义 token（浅色）                | 原始值    | 对白底对比度（约） | 结论 |
| --------------------------------- | --------- | ------------------ | ---- |
| `--color-text-primary` zinc-900   | `#18181b` | 17.0:1             | AAA  |
| `--color-text-secondary` zinc-700 | `#3f3f46` | 10.4:1             | AAA  |
| `--color-text-tertiary` zinc-600  | `#52525b` | 7.6:1              | AAA  |
| `--color-accent-fg` indigo-700    | `#4338ca` | 7.8:1              | AAA  |
| `--color-success-fg`              | `#15803d` | 6.4:1              | AA   |
| `--color-warning-fg`              | `#b45309` | 6.2:1              | AA   |
| `--color-danger-fg`               | `#b91c1c` | 6.5:1              | AA   |
| `--color-info-fg`                 | `#1d4ed8` | 6.9:1              | AA   |

> 禁用态 `--color-text-disabled`（深 zinc-600 ≈2.9:1 / 浅 zinc-400）不承载必须可读的信息（禁用控件同时有 `cursor:not-allowed` + 降透明度），符合 WCAG 对非活动控件的豁免。

浅色（底取 white/zinc-50）：文本 primary zinc-900 ≈17:1、secondary zinc-700 ≈10.7:1、tertiary zinc-600 ≈7.6:1；语义 fg 改用 700 阶深色（如 danger `#b91c1c`）保证浅底 AA。

> 数字为 sRGB 相对亮度手算/工具估算。E2S6 已对全部承载文本的 token 完成手工逐对核账（本节 3.1/3.2），结论均 ≥4.5:1；M1 组件扩张后仍建议在真实渲染上跑一次自动化对比度检查（axe/Pa11y）做回归。

## 4. 结构 token 速查

- 间距 `--space-0/1/2/3/4/6/8/12` = 0/4/8/12/16/24/32/48px，4px 网格。
- 字号 `--font-size-xs/sm/base/lg/xl/2xl` = 12/13/14/16/20/24px；行高 token `tight 1.3 / base 1.5`。
- 圆角 `sm 6 / md 8 / lg 12 / full 9999`px。
- z 层级固定枚举 `dropdown 1000 < sticky 1100 < overlay 1200 < modal 1300 < toast 1400 < tooltip 1500`，代码审查拒绝裸 z-index。
- 动效 `fast 150 / base 200 / slow 250`ms + `--ease-standard`；`prefers-reduced-motion` 下全部归零（直播功能性高亮由组件自行豁免并注释说明）。
- 布局：`--nav-width-collapsed 56px / --nav-width-expanded 220px / --panel-min-width 280px / --titlebar-height 40px`。
- 焦点环 `--focus-ring` 双环（底色环 + indigo 环），所有可交互元素 `:focus-visible` 必须引用，禁止 `outline: none` 后不补环。

## 5. 使用纪律（代码审查项）

1. 组件内出现十六进制色值/裸间距数字即驳回，一律走 `var(--…)`。
2. 语义色不得单独承载信息（DESIGN.md a11y 节）：danger/warning 必须同时有图标或文案。
3. 面板与窗口明度差 ≤2 级：背景只用 base/surface/elevated 三档（950/900/800），不新增中间灰。
4. 阴影只用 sm/md 两档；深色主题已压低透明度，禁止再造重投影。
5. 新增 token 先改本文件与 tokens.css 并在 Style guide 加样例，再进组件。

## 6. dev 验收路径

- `pnpm dev` 后访问 `#/style-guide`（仅 `import.meta.env.DEV` 下挂载，生产构建不含该路由与代码）。
- 当前离线环境无法执行 pnpm，待网络恢复按 `docs/setup.md` 第 3 节补齐后验收；验收项：①深色默认渲染；②切换按钮切浅色；③操作系统切到浅色偏好且无 data-theme 时自动跟随；④系统开启 reduced motion 后 transition/animation 为 0ms。
