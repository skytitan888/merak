# ADR-0012：密钥保险库用 SecretStore trait + keyring 4.x 平台原生后端，内存后端仅供测试

- 状态：Accepted（2026-11-17，E3S4 落地，4 个单测全绿）
- 相关：`src-tauri/src/core/vault/`、E3S4、E5S2（MCP server env 密钥来源）、`docs/setup.md`

## 背景

M0 的 provider API key 与 MCP server 的环境变量密钥必须满足三条硬约束（brief 安全模型）：① 密钥不落明文文件、不进配置 JSON、不进任何日志/格式化路径；② 复用操作系统凭据库（Windows Credential Manager、macOS Keychain、Linux Secret Service），而非自造加密；③ 业务代码面向可注入的抽象编程，使无窗口单元测试不依赖真实凭据库、不污染用户凭据。

候选（crates.io 实测，2026-11-17）：

- **keyring 4.2.0**（下载 4066 万，MSRV 1.88 与 workspace 一致）：4.x 把平台后端拆成独立 crate（`windows-native-keyring-store` / `apple-native-keyring-store` / `zbus-secret-service-keyring-store`），本体经 `v1`/`cli` feature 暴露 API，且 `compile_error!` 强制至少启用其一。`default = ["v1"]` 会把三平台 store 全部拉入依赖图。
- 自造加密文件（如 age + 主密码）：需要自己管理主密钥派生、解锁会话与文件竞态，桌面 M0 阶段是重复造轮子且安全面更大，排除。

## 决策

1. 定义领域 trait `SecretStore: Send + Sync`（`set_secret/get_secret/delete_secret/exists`），位于 `core::vault::store`，core 层不依赖 keyring；业务与后续 E5S2 只依赖该 trait。
2. 两个实现：
   - `KeyringSecretStore`（生产）：经 `keyring::v1::Entry::new(SERVICE_NAME, key)` 访问系统凭据库，`SERVICE_NAME = "dev.merak.desktop"`，业务键放在 username 段；启动时 `keyring_core::set_default_store(...)` 安装对应平台 store，失败显式返回 `VaultError::StoreUnavailable`，**不静默降级到内存**（静默降级会让用户误以为密钥已持久化）。
   - `InMemorySecretStore`（测试/无后端场景）：`Mutex<HashMap<String,String>>`，字段私有，不持久化、进程退出即清空。
3. 平台后端按 target 裁剪依赖（`Cargo.toml` 三段 `[target.'cfg(...)'.dependencies]`），每段显式声明 `keyring`（`default-features=false, features=["v1"]`）+ `keyring-core`（显式依赖，禁止走传递路径）+ 单一平台 store。`cargo tree` 实测 Windows 构建只含 keyring/keyring-core/windows-native-keyring-store，无 apple/zbus crate。
4. 错误归一为 `VaultError`（`StoreUnavailable/NotFound/Backend`），稳定错误码 `vault.store_unavailable/vault.not_found/vault.backend_error`；`NoEntry` 映射为 `NotFound`，删除对 `NotFound` 幂等；错误 `Display` 只含类别与键名，**绝不透传底层文本或密钥值**。
5. 防泄密的格式化纪律：`InMemorySecretStore` 不派生 `Debug`（默认 derive 会打印整张 HashMap），改为手写 `Debug`，仅输出 `secret_count` 与 `secrets: "<redacted>"`；不实现 `Serialize`。单测 `error_display_never_contains_secret_value` 用固定密钥串 `sk-MUST-NOT-LEAK-9999` 做负向断言（Display 与 Debug 均不含该串）。
6. 键命名约定 `<域>.<标识>`：provider 密钥如 `provider.openai`；MCP env 密钥如 `mcp.<server-id>.env.<var>`（E5S2 落地），避免跨域碰撞且可在凭据管理器中人工辨认。
7. 测试边界：全部 vault 单测只走 `InMemorySecretStore`，不触碰真实 Credential Manager（避免在开发机留下测试凭据、也避免 CI 无凭据库而失败）；keyring 后端的真机验证留作手动验收项。

## 后果

- 正面：密钥走操作系统级加密存储，应用目录无明文；trait 抽象让 core 保持纯 Rust 可单测（4 测试：往返覆盖、删除幂等、Debug/Display 不泄密、错误码稳定）；target 裁剪使各平台安装包不带异平台凭据库依赖；全量 44 个 lib 测试与 `clippy -D warnings` 全绿。
- 代价/风险：keyring 4.x 的模块化 API（`set_default_store` + 独立 store crate）比 3.x 单体 API 繁琐，且 `v1` feature 是编译硬门槛（漏配即 `compile_error!`）；Linux Secret Service 依赖桌面会话的 D-Bus 服务，无头环境需 `StoreUnavailable` 显式提示（已在错误模型内）。
- 已知边界：M0 尚未接 provider/MCP 的实际存取调用（仅保险库能力与测试就绪）；密钥轮换、过期与导入导出不在 M0 范围。
