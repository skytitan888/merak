//! 密钥保险库错误类型（E3S4）。
//!
//! 设计原则：错误信息**绝不携带密钥明文**，只描述键与失败类别，可安全进日志。

use std::fmt;

/// 保险库操作失败的稳定分类。
#[derive(Debug)]
pub enum VaultError {
    /// 底层凭据存储未初始化或当前平台无可用后端（如 Linux 无 Secret Service）。
    StoreUnavailable(String),
    /// 请求的键不存在（区别于"读取失败"，调用方可据此决定走首次录入流程）。
    NotFound(String),
    /// 平台 store 返回的其他失败（权限、IPC、序列化等），只保留安全摘要。
    Backend(String),
}

impl VaultError {
    /// 稳定机器可读码，供 IPC 层映射到 AppError.code 与前端可诊断展示。
    pub fn code(&self) -> &'static str {
        match self {
            VaultError::StoreUnavailable(_) => "vault.store_unavailable",
            VaultError::NotFound(_) => "vault.not_found",
            VaultError::Backend(_) => "vault.backend_error",
        }
    }

    /// 出错的键名（非密钥值），用于日志与前端定位。
    pub fn key(&self) -> &str {
        match self {
            VaultError::StoreUnavailable(k) | VaultError::NotFound(k) | VaultError::Backend(k) => k,
        }
    }
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 刻意只输出类别与键，不触碰任何 secret 字节。
        match self {
            VaultError::StoreUnavailable(k) => {
                write!(f, "credential store unavailable for key '{k}'")
            }
            VaultError::NotFound(k) => write!(f, "no secret stored under key '{k}'"),
            VaultError::Backend(k) => write!(f, "credential backend failed for key '{k}'"),
        }
    }
}

impl std::error::Error for VaultError {}

/// 保险库结果别名。
pub type VaultResult<T> = Result<T, VaultError>;
