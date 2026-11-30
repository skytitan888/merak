# Merak 签名发布操作手册（M1S5 人工移交项）

> 本手册是 M1S5 流水线骨架（`.github/workflows/release.yml`）的人工配套步骤。
> 私钥只在维护者本机生成并直接写入 GitHub Secrets，**任何 agent、CI 日志、仓库源码都不接触私钥明文**。
> 在完成下列密钥配置前，release workflow 会在签名校验步骤 fail-closed 退出，不会产出未签名安装包。

## 1. 一次性生成签名密钥对（维护者本机，离线）

使用 Tauri 自带 signer（仓库已含 `@tauri-apps/cli`）：

```powershell
pnpm tauri signer generate -w "$env:USERPROFILE\.tauri\merak.key"
```

- 命令交互式要求设置一个私钥密码（可留空，但建议设置强密码）。
- 产物：
  - `merak.key`：**私钥**，保密，绝不提交、绝不贴进对话或 issue。
  - 终端同时打印公钥（`Public key:` 后的字符串）与环境变量提示。
- 备份：把 `merak.key` 与密码存入团队密码管理器（如 1Password/Bitwarden），丢失则无法再签发同一信任链的更新。

## 2. 配置 GitHub Secrets

仓库 `Settings → Secrets and variables → Actions → New repository secret`，新建两条：

| Secret 名                            | 值                                   |
| ------------------------------------ | ------------------------------------ |
| `TAURI_SIGNING_PRIVATE_KEY`          | `merak.key` 文件的完整内容（私钥）   |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 生成时设置的密码；无密码则留空字符串 |

> 免费计划私有仓支持 repository secrets；无需 environments。配置后可在 Actions 日志看到 `Signing key present.`，但日志不会回显密钥内容。

## 3. 公钥与 updater 插件的衔接

updater 插件（tauri-plugin-updater 2.14.1）已集成，构建期签名链路完整：

1. `tauri.conf.json` 已含 `plugins.updater.pubkey`（填第 1 步生成的 minisign 公钥；公钥非机密可入仓）。`lib.rs` 已注册插件，`capabilities/default.json` 刻意不授 `updater:*` 权限——M1 只做构建期 `.sig` 签名，前端不调用检查/下载/安装命令。
2. 构建脚本按是否带密钥分两条（见 ADR-0057 决策 4 的实测依据，早期 `--config` merge 方案在 tauri-cli 2.12.5 对该字段不可靠，已废弃）：
   - `pnpm tauri:build`（= `tauri build --no-sign`）：日常与 `ci.yml` 用，无密钥也能构建安装包，`--no-sign` 在签名私钥硬校验之前干净跳过，不产 `.sig` 也不报错。
   - `pnpm tauri:build:signed`（= 裸 `tauri build`）：release.yml 用，配合两个 `TAURI_SIGNING_*` env 对 msi/nsis 产出 `.sig` 旁车签名（本地带私钥实测各 432B，日志 `Finished 2 updater signatures`）。
   - `tauri.conf.json` 已直写 `bundle.createUpdaterArtifacts=true` 并含 `plugins.updater.pubkey`，不需要任何 merge 配置文件。
3. 私钥始终只在 GitHub secret 里，不进仓库、不进日志。
4. **尚未实现的部分（后续里程碑）**：运行时自动更新。届时补 `plugins.updater.endpoints`（指向更新清单 URL，updater Config 的 endpoints 有 serde default，当前省略为空）、在 `capabilities` 授权 `updater:default`、前端接入检查/下载/安装交互，并补对应测试。

## 4. 发布一个版本

```powershell
# 版本号先在 package.json 与 src-tauri/tauri.conf.json 对齐（如 0.2.0），提交后：
git tag v0.2.0
git push origin v0.2.0
```

- tag（`v*`）推送触发 release workflow 的 `build-windows` job。
- 流程：装工具链 → 校验 secret 存在（缺失即 fail-closed）→ `pnpm tauri:build:signed` 自动读取两个 `TAURI_SIGNING_*` env 签名，对 msi/nsis 产出 `.sig` → 上传 artifact → `softprops/action-gh-release` 把 msi/nsis/exe/`.sig` 挂到该 tag 的 GitHub Release（自动生成 release notes）。
- 安装包产物路径在仓库根 `target/release/bundle/**`（workspace 布局，非 `src-tauri/target`）。

## 5. 发布后验证清单

- [ ] Release 资产含 `.msi`/`.nsis`（或 `.exe`）与对应 `.sig`。
- [ ] 本地安装后在 Windows 文件属性/ SmartScreen 看到签名主体（自签证书首次仍会有 SmartScreen 警告，信誉累积后消失；EV 证书是后续商业化事项，不在 M1 范围）。
- [ ] CI 的常规 `ci.yml` 三矩阵仍全绿——它不依赖签名 secret，日常构建保持无签名默认行为。
- [ ] 手动试跑：Actions → release → Run workflow（workflow_dispatch），此时不创建 Release，仅验证构建+签名链路。

## 边界与诚实声明

- 本手册与 release.yml 是 M1S5 的可交付骨架；**真实 tag 发布与密钥生成是人工动作**，agent 不代持私钥，故对应看板卡保持 todo，直到维护者完成一次真实签名发布作为验收证据。
- 代码签名（Authenticode/EV 证书，区别于 Tauri updater 的 minisign 签名）需要向 CA 采购证书，属商业化阶段事项，M1 不覆盖；当前 `.sig` 保证更新包来源可校验，安装包级别的 OS 信任链留待证书采购。
