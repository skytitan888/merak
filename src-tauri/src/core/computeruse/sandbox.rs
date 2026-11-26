// SPDX-License-Identifier: MIT

//! 沙箱隔离策略层（M1S27，平台无关）。
//!
//! 本模块只定义「高风险动作在受限上下文里被允许什么」的**纯逻辑策略**，
//! 不创建真实 OS 沙箱（AppContainer / Windows Sandbox 的进程编排是 F18 完整
//! 形态，明确留 M2，见 ADR-0048）。这样隔离边界可在三平台做确定性单测与
//! 故障注入，不依赖真机提权或 DSH 之外的 Job 控制。
//!
//! 设计原则（brief F18「不自造虚拟化」）：
//! - **默认拒绝（fail-closed）**：策略未显式授予的资源一律拒绝；策略本身
//!   构造失败或运行时不可用时返回 [`ComputerUseError::SandboxUnavailable`]，
//!   绝不降级为裸跑。
//! - **词法路径包含**：文件系统授权按已规范化的绝对路径做前缀判定，
//!   不 canonicalize（与 `core::mcp::local_capability` 取舍一致，规避
//!   junction/沙箱下的物理解析副作用）；越界（`..`）在规范化阶段即拒。
//! - **预闸在执行前**：[`SandboxPolicy::gate_actions`] 对整段动作计划逐拍
//!   校验，任一动作越界立即返回该下标，后续动作绝不进入执行器，与
//!   [`super::run_plan`] 的失败停机语义衔接且更早（不产生任何半动作）。

use std::path::{Component, Path, PathBuf};

use super::{ComputerAction, ComputerUseError, ComputerUseResult};

/// 隔离上下文的级别。M1 只有 [`IsolationLevel::InProcess`] 策略强制可用；
/// 真正的 OS 边界（AppContainer / Windows Sandbox）是 M2 目标，当前查询
/// 可用性会得到 [`ComputerUseError::SandboxUnavailable`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationLevel {
    /// 无独立 OS 边界，仅靠本策略在进程内收口（测试 / 非 Windows / M1 默认）。
    InProcess,
    /// Windows Job Object 限制（M1S24 已实证 DSH 自身用 Job 隔离子进程）。
    JobObject,
    /// AppContainer 低权限容器（M2）。
    AppContainer,
    /// 一次性 Windows Sandbox 桌面（M2）。
    WindowsSandbox,
}

impl IsolationLevel {
    /// 该级别在 M1 是否具备真实 OS 强制边界（仅 InProcess 走纯策略，其余留 M2）。
    #[must_use]
    pub fn has_os_boundary(self) -> bool {
        !matches!(self, IsolationLevel::InProcess)
    }
}

/// 受控资源类别。高风险 computer-use 动作按类别申请授权。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    /// 读文件/目录。
    FilesystemRead,
    /// 写/删文件或目录。
    FilesystemWrite,
    /// 拉起子进程。
    ProcessSpawn,
    /// 出站网络。
    Network,
    /// UIA 自动化（Invoke/ValuePattern 等 computer-use 主动作）。
    UiAutomation,
    /// 读写剪贴板。
    Clipboard,
}

impl ResourceKind {
    /// 稳定 snake_case 线值，供审计/错误详情与未来 IPC 契约复用。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ResourceKind::FilesystemRead => "filesystem_read",
            ResourceKind::FilesystemWrite => "filesystem_write",
            ResourceKind::ProcessSpawn => "process_spawn",
            ResourceKind::Network => "network",
            ResourceKind::UiAutomation => "ui_automation",
            ResourceKind::Clipboard => "clipboard",
        }
    }
}

/// 一次资源访问请求。文件系统类请求必须带规范化绝对路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceRequest {
    pub kind: ResourceKind,
    pub path: Option<PathBuf>,
}

impl ResourceRequest {
    /// 构造非文件系统资源请求。
    #[must_use]
    pub fn new(kind: ResourceKind) -> Self {
        Self { kind, path: None }
    }

    /// 构造文件系统资源请求（路径在授权时再做规范化校验）。
    #[must_use]
    pub fn fs(kind: ResourceKind, path: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            path: Some(path.into()),
        }
    }
}

/// 沙箱策略：一组被授予的资源类别 + 文件系统授权根目录。
///
/// 构造后不可变；默认（[`SandboxPolicy::strict`]）只授予 UIA 自动化且无任何
/// 文件系统根，是高风险 computer-use 的最小权限起点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPolicy {
    level: IsolationLevel,
    allowed: Vec<ResourceKind>,
    fs_roots: Vec<PathBuf>,
}

impl SandboxPolicy {
    /// 最小权限策略：仅允许 UIA 自动化，无文件系统/进程/网络授权。
    #[must_use]
    pub fn strict(level: IsolationLevel) -> Self {
        Self {
            level,
            allowed: vec![ResourceKind::UiAutomation],
            fs_roots: Vec::new(),
        }
    }

    /// 从显式授权集合构造（测试与未来配置化入口用）；fs_roots 会被规范化，
    /// 任一非法根（相对路径/`..` 越界）直接失败关闭，不静默丢弃。
    ///
    /// # Errors
    /// 任一文件系统根无法规范化为安全绝对路径时返回
    /// [`ComputerUseError::SandboxUnavailable`]（策略构造失败不得放行）。
    pub fn with_grants(
        level: IsolationLevel,
        allowed: Vec<ResourceKind>,
        fs_roots: Vec<PathBuf>,
    ) -> ComputerUseResult<Self> {
        let mut roots = Vec::with_capacity(fs_roots.len());
        for root in fs_roots {
            let normalized = normalize_absolute(&root).ok_or_else(|| {
                ComputerUseError::SandboxUnavailable(format!(
                    "invalid sandbox fs root: {}",
                    root.display()
                ))
            })?;
            if !roots.contains(&normalized) {
                roots.push(normalized);
            }
        }
        Ok(Self {
            level,
            allowed,
            fs_roots: roots,
        })
    }

    #[must_use]
    pub fn level(&self) -> IsolationLevel {
        self.level
    }

    /// 是否显式授予某资源类别（默认拒绝）。
    #[must_use]
    pub fn allows_kind(&self, kind: ResourceKind) -> bool {
        self.allowed.contains(&kind)
    }

    /// 授权单次资源请求，失败关闭。
    ///
    /// # Errors
    /// - 类别未授予：[`ComputerUseError::SandboxDenied`]
    /// - 文件系统请求缺路径/路径非法/越出所有授权根：[`ComputerUseError::SandboxDenied`]
    pub fn authorize(&self, request: &ResourceRequest) -> ComputerUseResult<()> {
        if !self.allows_kind(request.kind) {
            return Err(ComputerUseError::SandboxDenied {
                resource: request.kind.as_str().to_string(),
                reason: "resource kind not granted by sandbox policy".to_string(),
            });
        }
        if matches!(
            request.kind,
            ResourceKind::FilesystemRead | ResourceKind::FilesystemWrite
        ) {
            let raw = request
                .path
                .as_ref()
                .ok_or_else(|| ComputerUseError::SandboxDenied {
                    resource: request.kind.as_str().to_string(),
                    reason: "filesystem request missing path".to_string(),
                })?;
            let target =
                normalize_absolute(raw).ok_or_else(|| ComputerUseError::SandboxDenied {
                    resource: request.kind.as_str().to_string(),
                    reason: format!("non-absolute or escaping path: {}", raw.display()),
                })?;
            let within = self.fs_roots.iter().any(|root| is_within(&target, root));
            if !within {
                return Err(ComputerUseError::SandboxDenied {
                    resource: request.kind.as_str().to_string(),
                    reason: format!("path outside sandbox roots: {}", target.display()),
                });
            }
        }
        Ok(())
    }

    /// 把一个 computer-use 动作映射为它需要的资源请求。
    /// M1 的 UIA 动作（Invoke/InputText）只申请 UIA 自动化类别。
    #[must_use]
    pub fn request_for_action(action: &ComputerAction) -> ResourceRequest {
        match action {
            ComputerAction::Invoke { .. } | ComputerAction::InputText { .. } => {
                ResourceRequest::new(ResourceKind::UiAutomation)
            }
        }
    }

    /// 执行前预闸：逐拍校验整段计划，返回第一个越界动作的下标。
    ///
    /// 全部通过返回 `Ok(())`；任一动作被拒返回 `Err`，且拒绝发生在任何
    /// 执行器调用之前（无半动作）。
    ///
    /// # Errors
    /// 首个越界动作对应的 [`ComputerUseError::SandboxDenied`]。
    pub fn gate_actions(&self, actions: &[ComputerAction]) -> ComputerUseResult<()> {
        for (index, action) in actions.iter().enumerate() {
            let request = Self::request_for_action(action);
            self.authorize(&request).map_err(|err| match err {
                ComputerUseError::SandboxDenied { resource, reason } => {
                    ComputerUseError::SandboxDenied {
                        resource,
                        reason: format!("action[{index}] pre-gate: {reason}"),
                    }
                }
                other => other,
            })?;
        }
        Ok(())
    }
}

/// 词法规范化绝对路径：拒绝相对路径与任何 `..` 越界，压掉 `.`，不触碰文件系统。
#[must_use]
pub fn normalize_absolute(input: &Path) -> Option<PathBuf> {
    if !input.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for component in input.components() {
        match component {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => return None,
            Component::Normal(seg) => out.push(seg),
        }
    }
    Some(out)
}

/// 目标路径是否等于或位于授权根之内（路径组件语义，避免 data 误判 data2）。
#[must_use]
pub fn is_within(target: &Path, root: &Path) -> bool {
    target == root || target.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::computeruse::ElementSelector;

    fn invoke() -> ComputerAction {
        ComputerAction::Invoke {
            selector: ElementSelector::any(),
        }
    }

    #[test]
    fn isolation_level_flags_os_boundary() {
        assert!(!IsolationLevel::InProcess.has_os_boundary());
        assert!(IsolationLevel::JobObject.has_os_boundary());
        assert!(IsolationLevel::AppContainer.has_os_boundary());
        assert!(IsolationLevel::WindowsSandbox.has_os_boundary());
    }

    #[test]
    fn resource_kind_wire_values_are_stable_snake_case() {
        assert_eq!(ResourceKind::FilesystemRead.as_str(), "filesystem_read");
        assert_eq!(ResourceKind::FilesystemWrite.as_str(), "filesystem_write");
        assert_eq!(ResourceKind::ProcessSpawn.as_str(), "process_spawn");
        assert_eq!(ResourceKind::Network.as_str(), "network");
        assert_eq!(ResourceKind::UiAutomation.as_str(), "ui_automation");
        assert_eq!(ResourceKind::Clipboard.as_str(), "clipboard");
    }

    #[test]
    fn strict_policy_allows_only_uia_and_denies_everything_else() {
        let policy = SandboxPolicy::strict(IsolationLevel::InProcess);
        assert!(policy.allows_kind(ResourceKind::UiAutomation));
        for kind in [
            ResourceKind::FilesystemRead,
            ResourceKind::FilesystemWrite,
            ResourceKind::ProcessSpawn,
            ResourceKind::Network,
            ResourceKind::Clipboard,
        ] {
            assert!(!policy.allows_kind(kind));
            let err = policy.authorize(&ResourceRequest::new(kind)).unwrap_err();
            assert_eq!(err.code(), "computeruse.sandbox_denied");
        }
    }

    #[test]
    fn uia_action_passes_strict_pre_gate() {
        let policy = SandboxPolicy::strict(IsolationLevel::InProcess);
        let actions = vec![invoke(), invoke()];
        policy.gate_actions(&actions).unwrap();
    }

    #[test]
    fn fs_grant_contains_target_but_rejects_sibling_and_escaping_paths() {
        let root = if cfg!(windows) {
            PathBuf::from(r"C:\work\sandbox")
        } else {
            PathBuf::from("/work/sandbox")
        };
        let policy = SandboxPolicy::with_grants(
            IsolationLevel::InProcess,
            vec![ResourceKind::FilesystemRead, ResourceKind::FilesystemWrite],
            vec![root.clone()],
        )
        .unwrap();

        let inside = root.join("notes").join("a.txt");
        policy
            .authorize(&ResourceRequest::fs(ResourceKind::FilesystemRead, &inside))
            .unwrap();

        // 前缀邻居：sandbox2 不在 sandbox 内。
        let sibling = if cfg!(windows) {
            PathBuf::from(r"C:\work\sandbox2\secret.txt")
        } else {
            PathBuf::from("/work/sandbox2/secret.txt")
        };
        let err = policy
            .authorize(&ResourceRequest::fs(
                ResourceKind::FilesystemWrite,
                &sibling,
            ))
            .unwrap_err();
        assert_eq!(err.code(), "computeruse.sandbox_denied");

        // 相对路径与 .. 越界在规范化阶段拒绝。
        let escaping = root.join("..").join("outside.txt");
        let err = policy
            .authorize(&ResourceRequest::fs(
                ResourceKind::FilesystemRead,
                &escaping,
            ))
            .unwrap_err();
        assert_eq!(err.code(), "computeruse.sandbox_denied");

        let relative = ResourceRequest::fs(ResourceKind::FilesystemRead, "relative/dir");
        assert_eq!(
            policy.authorize(&relative).unwrap_err().code(),
            "computeruse.sandbox_denied"
        );
    }

    #[test]
    fn fs_request_without_path_is_denied_not_panicked() {
        let policy = SandboxPolicy::with_grants(
            IsolationLevel::InProcess,
            vec![ResourceKind::FilesystemRead],
            vec![],
        )
        .unwrap();
        let err = policy
            .authorize(&ResourceRequest::new(ResourceKind::FilesystemRead))
            .unwrap_err();
        assert_eq!(err.code(), "computeruse.sandbox_denied");
    }

    #[test]
    fn invalid_root_fails_policy_construction_closed() {
        let err = SandboxPolicy::with_grants(
            IsolationLevel::InProcess,
            vec![],
            vec![PathBuf::from("relative/root")],
        )
        .unwrap_err();
        // 构造非法策略是「运行时不可用」而非一次访问拒绝。
        assert_eq!(err.code(), "computeruse.sandbox_unavailable");
    }

    #[test]
    fn normalize_rejects_parent_and_preserves_components() {
        assert!(normalize_absolute(Path::new("/a/b/../c")).is_none());
        assert!(normalize_absolute(Path::new("relative/path")).is_none());
        // 点段被压掉且仍是绝对路径（具体形态按平台，Windows 无盘符前缀即非绝对）。
        if cfg!(not(windows)) {
            let cleaned = normalize_absolute(Path::new("/a/./b/c")).unwrap();
            assert_eq!(cleaned, PathBuf::from("/a/b/c"));
        } else {
            assert!(normalize_absolute(Path::new("/a/./b/c")).is_none());
        }
    }

    #[test]
    fn is_within_respects_path_component_boundaries() {
        let root = Path::new("/work/data");
        assert!(is_within(Path::new("/work/data"), root));
        assert!(is_within(Path::new("/work/data/sub/file"), root));
        assert!(!is_within(Path::new("/work/data2"), root));
    }

    #[test]
    fn empty_grants_policy_denies_uia_too_fault_injection() {
        // 故障注入：一个被错误配置成零授权的策略必须连主动作都拒绝，
        // 证明默认拒绝不依赖「UIA 总会在」的隐含假设。
        let policy = SandboxPolicy::with_grants(IsolationLevel::InProcess, vec![], vec![]).unwrap();
        let err = policy.gate_actions(&[invoke()]).unwrap_err();
        assert_eq!(err.code(), "computeruse.sandbox_denied");
    }
}
