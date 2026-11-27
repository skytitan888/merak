// SPDX-License-Identifier: MIT

//! 全局快捷键的平台无关规格与字符串解析（M1S7）。
//!
//! 设计：把「快捷键字符串 ↔ 修饰键/虚拟键」的纯逻辑从 Win32 FFI（[`super::hotkey`]）里拆出来，
//! 使解析/规范化/校验可在三平台 `cargo test` 无副作用地覆盖，原生注册层只负责把
//! [`HotkeySpec`] 映射成 `MOD_*`/`VK_*` 并调用系统 API。
//!
//! 线格式：`Ctrl+Shift+M`——以 `+` 分段，至少一个修饰键 + 恰好一个主键（末段），
//! 大小写不敏感，段间允许空白。修饰键集合：Ctrl/Alt/Shift/Win（也接受 Super/Meta 别名）。
//! 主键：单个字母 A-Z、数字 0-9，或固定命名键（F1-F12、Space、Enter、Esc、Tab、Home、End…）。

/// 四个可组合修饰键（对应 Win32 MOD_CONTROL/MOD_ALT/MOD_SHIFT/MOD_WIN）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(Default))]
pub enum Modifier {
    /// Ctrl（MOD_CONTROL）。
    Control,
    /// Alt（MOD_ALT）。
    Alt,
    /// Shift（MOD_SHIFT）。
    Shift,
    /// Win/Super/Meta（MOD_WIN）。
    #[cfg_attr(test, default)]
    Win,
}

impl Modifier {
    /// 解析单个修饰段（大小写不敏感，接受常见别名）；非修饰键返回 `None`。
    #[must_use]
    pub fn from_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Some(Self::Control),
            "alt" => Some(Self::Alt),
            "shift" => Some(Self::Shift),
            "win" | "super" | "meta" => Some(Self::Win),
            _ => None,
        }
    }

    /// 稳定线值，用于重新序列化（[`HotkeySpec::to_string`]）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Control => "Ctrl",
            Self::Alt => "Alt",
            Self::Shift => "Shift",
            Self::Win => "Win",
        }
    }
}

/// 主键的平台无关表示。Win32 注册层据此映射到虚拟键码（VK_*）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyKey {
    /// 字母 A-Z（存大写 ASCII）。
    Letter(u8),
    /// 数字 0-9。
    Digit(u8),
    /// 功能键 F1-F12，存序号 1-12。
    Function(u8),
    /// 固定命名键（空格/回车/Esc/Tab/Home/End/PageUp/PageDown/方向键）。
    Named(NamedKey),
}

/// 非字母数字的固定命名键。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedKey {
    /// 空格。
    Space,
    /// 回车。
    Enter,
    /// Esc。
    Escape,
    /// Tab。
    Tab,
    /// Home。
    Home,
    /// End。
    End,
    /// PageUp。
    PageUp,
    /// PageDown。
    PageDown,
    /// 方向键上。
    ArrowUp,
    /// 方向键下。
    ArrowDown,
    /// 方向键左。
    ArrowLeft,
    /// 方向键右。
    ArrowRight,
}

impl NamedKey {
    /// 命名键的解析表（大小写不敏感，接受常见同义词）。
    #[must_use]
    fn from_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "space" | "spacebar" => Some(Self::Space),
            "enter" | "return" => Some(Self::Enter),
            "esc" | "escape" => Some(Self::Escape),
            "tab" => Some(Self::Tab),
            "home" => Some(Self::Home),
            "end" => Some(Self::End),
            "pageup" | "pgup" => Some(Self::PageUp),
            "pagedown" | "pgdn" => Some(Self::PageDown),
            "up" | "arrowup" => Some(Self::ArrowUp),
            "down" | "arrowdown" => Some(Self::ArrowDown),
            "left" | "arrowleft" => Some(Self::ArrowLeft),
            "right" | "arrowright" => Some(Self::ArrowRight),
            _ => None,
        }
    }

    /// 稳定线值（重新序列化用）。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Space => "Space",
            Self::Enter => "Enter",
            Self::Escape => "Esc",
            Self::Tab => "Tab",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
            Self::ArrowUp => "Up",
            Self::ArrowDown => "Down",
            Self::ArrowLeft => "Left",
            Self::ArrowRight => "Right",
        }
    }
}

/// 解析后的快捷键规格：一组修饰键 + 一个主键。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    /// 修饰键集合（去重，顺序无关；序列化时按固定顺序输出）。
    pub modifiers: Vec<Modifier>,
    /// 主键。
    pub key: HotkeyKey,
}

/// 快捷键解析失败的稳定原因（错误信息不含用户输入外的敏感数据）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyParseError {
    /// 空字符串或全空白。
    #[error("hotkey must not be empty")]
    Empty,
    /// 没有任何修饰键（至少需要一个）。
    #[error("hotkey requires at least one modifier key")]
    MissingModifier,
    /// 出现无法识别的修饰段或主键段。
    #[error("hotkey contains an unknown token: {0}")]
    UnknownToken(String),
    /// 主键数量不为一（末段必须恰好一个主键）。
    #[error("hotkey must end with exactly one primary key")]
    InvalidPrimaryKey,
}

/// 解析主键段（末段）。
fn parse_key(token: &str) -> Result<HotkeyKey, HotkeyParseError> {
    let t = token.trim();
    if t.is_empty() {
        return Err(HotkeyParseError::InvalidPrimaryKey);
    }
    // 单字符：字母或数字。
    if t.len() == 1 {
        let c = t.as_bytes()[0];
        if c.is_ascii_alphabetic() {
            return Ok(HotkeyKey::Letter(c.to_ascii_uppercase()));
        }
        if c.is_ascii_digit() {
            return Ok(HotkeyKey::Digit(c - b'0'));
        }
        return Err(HotkeyParseError::UnknownToken(t.to_string()));
    }
    // F1-F12。
    let lower = t.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u8>() {
            if (1..=12).contains(&n) {
                return Ok(HotkeyKey::Function(n));
            }
        }
    }
    // 命名键。
    if let Some(named) = NamedKey::from_token(t) {
        return Ok(HotkeyKey::Named(named));
    }
    Err(HotkeyParseError::UnknownToken(t.to_string()))
}

/// 修饰键的固定输出顺序（与 Win32 习惯一致：Ctrl→Alt→Shift→Win）。
const MODIFIER_ORDER: [Modifier; 4] = [
    Modifier::Control,
    Modifier::Alt,
    Modifier::Shift,
    Modifier::Win,
];

impl HotkeySpec {
    /// 解析快捷键字符串，如 `Ctrl+Shift+M`。
    ///
    /// # Errors
    /// 见 [`HotkeyParseError`]：空、缺修饰键、未知 token、主键不唯一。
    pub fn parse(input: &str) -> Result<Self, HotkeyParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(HotkeyParseError::Empty);
        }
        let segments: Vec<&str> = trimmed.split('+').collect();
        if segments.len() < 2 {
            // 只有一段：要么缺修饰键，要么单主键，统一判缺修饰（单主键不合法）。
            return Err(HotkeyParseError::MissingModifier);
        }

        let mut modifiers: Vec<Modifier> = Vec::new();
        // 末段是主键，其余必须全是修饰键。
        let (key_segments, primary_segment) = segments.split_at(segments.len() - 1);
        for seg in key_segments {
            match Modifier::from_token(seg) {
                Some(m) => {
                    if !modifiers.contains(&m) {
                        modifiers.push(m);
                    }
                }
                // 非修饰键出现在主键之前：未知 token（避免把 "A+B" 误当合法）。
                None => return Err(HotkeyParseError::UnknownToken(seg.trim().to_string())),
            }
        }
        if modifiers.is_empty() {
            return Err(HotkeyParseError::MissingModifier);
        }
        let key = parse_key(primary_segment[0])?;
        // 规范化：修饰键按固定序排列，使相等性只取决于集合而非输入顺序。
        let modifiers = MODIFIER_ORDER
            .iter()
            .filter(|m| modifiers.contains(m))
            .copied()
            .collect();
        Ok(Self { modifiers, key })
    }

    /// 规范化为稳定线格式：修饰键按 [`MODIFIER_ORDER`] 输出、主键大写/命名统一，
    /// 段间无多余空白。用于持久化与 IPC 回显，保证同义输入（`shift+ctrl+m`）落盘一致。
    #[must_use]
    pub fn to_wire_string(&self) -> String {
        self.to_string()
    }
}

impl std::fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<&str> = Vec::new();
        for m in MODIFIER_ORDER {
            if self.modifiers.contains(&m) {
                parts.push(m.as_str());
            }
        }
        let key_label = match self.key {
            HotkeyKey::Letter(c) => (c as char).to_string(),
            HotkeyKey::Digit(d) => d.to_string(),
            HotkeyKey::Function(n) => format!("F{n}"),
            HotkeyKey::Named(n) => n.as_str().to_string(),
        };
        write!(f, "{}+{key_label}", parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_hotkey_ctrl_shift_m() {
        let spec = HotkeySpec::parse("Ctrl+Shift+M").expect("default hotkey parses");
        assert!(spec.modifiers.contains(&Modifier::Control));
        assert!(spec.modifiers.contains(&Modifier::Shift));
        assert_eq!(spec.modifiers.len(), 2);
        assert_eq!(spec.key, HotkeyKey::Letter(b'M'));
    }

    #[test]
    fn parse_is_case_insensitive_and_whitespace_tolerant() {
        let spec = HotkeySpec::parse(" shift + ctrl + m ").expect("normalize");
        // 去重 + 解析为同一规格。
        assert_eq!(spec, HotkeySpec::parse("Ctrl+Shift+M").unwrap());
    }

    #[test]
    fn canonical_wire_string_is_stable() {
        // 乱序、小写输入规范化为统一线格式。
        let spec = HotkeySpec::parse("shift+ctrl+m").unwrap();
        assert_eq!(spec.to_wire_string(), "Ctrl+Shift+M");
        assert_eq!(spec.to_string(), "Ctrl+Shift+M");
    }

    #[test]
    fn parses_digits_function_and_named_keys() {
        assert_eq!(
            HotkeySpec::parse("Ctrl+1").unwrap().key,
            HotkeyKey::Digit(1)
        );
        assert_eq!(
            HotkeySpec::parse("Alt+F12").unwrap().key,
            HotkeyKey::Function(12)
        );
        assert_eq!(
            HotkeySpec::parse("Win+Space").unwrap().key,
            HotkeyKey::Named(NamedKey::Space)
        );
        assert_eq!(
            HotkeySpec::parse("Ctrl+Return").unwrap().key,
            HotkeyKey::Named(NamedKey::Enter)
        );
    }

    #[test]
    fn modifier_aliases_map_to_win() {
        let spec = HotkeySpec::parse("Super+M").expect("super alias needs another modifier?");
        // 单修饰也算合法（至少一个修饰键）。
        assert_eq!(spec.modifiers, vec![Modifier::Win]);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert_eq!(
            HotkeySpec::parse("   ").unwrap_err(),
            HotkeyParseError::Empty
        );
        assert_eq!(
            HotkeySpec::parse("M").unwrap_err(),
            HotkeyParseError::MissingModifier
        );
        assert!(matches!(
            HotkeySpec::parse("Ctrl+F13").unwrap_err(),
            HotkeyParseError::UnknownToken(_)
        ));
        assert!(matches!(
            HotkeySpec::parse("Ctrl+Bogus").unwrap_err(),
            HotkeyParseError::UnknownToken(_)
        ));
        // 修饰键出现在主键位置（末段是修饰词）→主键解析失败。
        assert!(HotkeySpec::parse("Ctrl+Shift").is_err());
    }

    #[test]
    fn duplicate_modifiers_dedup() {
        let spec = HotkeySpec::parse("Ctrl+Ctrl+M").unwrap();
        assert_eq!(spec.modifiers, vec![Modifier::Control]);
        assert_eq!(spec.to_wire_string(), "Ctrl+M");
    }
}
