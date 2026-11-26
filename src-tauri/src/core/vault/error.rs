// SPDX-License-Identifier: MIT

//! 密钥保险库错误类型（E3S4）。
//!
//! 设计原则：错误信息**绝不携带密钥明文**，只描述键与失败类别，可安全进日志。

/// 保险库操作失败的稳定分类。
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    /// 底层凭据存储未初始化或当前平台无可用后端（如 Linux 无 Secret Service）。
    #[error("credential store unavailable for key '{0}'")]
    StoreUnavailable(String),
    /// 请求的键不存在（区别于"读取失败"，调用方可据此决定走首次录入流程）。
    #[error("no secret stored under key '{0}'")]
    NotFound(String),
    /// 平台 store 返回的其他失败（权限、IPC、序列化等），只保留安全摘要。
    #[error("credential backend failed for key '{0}'")]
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

/// 保险库结果别名。
pub type VaultResult<T> = Result<T, VaultError>;
