# sqlite-vec loadable extension（手工 vendor 的第三方二进制）

本目录存放随 Merak 安装包分发的 sqlite-vec 预编译 loadable 扩展，由 M2S20 落地，
选型与安全边界见 ADR-0066（spike）与 ADR-0078（本地向量存储落地）。

## 已 vendor 产物

| 文件       | 平台           | 版本              | 大小（字节） | SHA-256                                                            |
| ---------- | -------------- | ----------------- | ------------ | ------------------------------------------------------------------ |
| `vec0.dll` | Windows x86_64 | sqlite-vec v0.1.9 | 289280       | `fcf98662a7ad9dce394b96a88f91032047823831b951c76636787c312a6476e6` |

- 来源：<https://github.com/asg017/sqlite-vec/releases/tag/v0.1.9>（loadable Windows x64 资产）。
- 许可：Apache-2.0（与 MIT 核心双许可兼容），登记于 `docs/third-party-licenses.md`
  「手工 vendor 的第三方二进制」小节。
- 运行期经 rusqlite `load_extension`（RAII `LoadExtensionGuard` 窗口内单次加载，窗口内不执行其他 SQL）。
- 升级时：替换对应平台文件、更新本表的版本/大小/SHA-256，并复核第三方许可表；
  macOS（`.dylib`）/Linux（`.so`）产物在三平台 CI 冒烟补齐前不放入本目录。
