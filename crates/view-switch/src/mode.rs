//! Which view the sidebar shows, and how the choice is kept in a cookie.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Workspace,
    Admin,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Workspace => "workspace",
            Mode::Admin => "admin",
        }
    }
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "workspace" | "my-workspace" | "user" => Some(Mode::Workspace),
            "admin" => Some(Mode::Admin),
            _ => None,
        }
    }
}

/// Read one cookie value from a `Cookie` header value. Plain split, no decoding needed
/// because the value is always `workspace` or `admin`.
pub fn cookie_value<'a>(cookie_header: &'a str, name: &str) -> Option<&'a str> {
    cookie_header.split(';').find_map(|part| {
        let (k, v) = part.trim().split_once('=')?;
        (k.trim() == name).then(|| v.trim().trim_matches('"'))
    })
}

/// `Set-Cookie` value for the chosen view. HttpOnly: the widget learns the view from
/// `GET {base}/state`, so scripts never need to read the cookie.
pub fn set_cookie(name: &str, mode: Mode, secure: bool) -> String {
    format!(
        "{name}={}; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly{}",
        mode.as_str(),
        if secure { "; Secure" } else { "" }
    )
}

/// The view a viewer actually gets. Only admins can ever land in Admin.
pub fn resolve(requested: Option<Mode>, saved: Option<Mode>, is_admin: bool, admin_by_default: bool) -> Mode {
    if !is_admin {
        return Mode::Workspace;
    }
    requested
        .or(saved)
        .unwrap_or(if admin_by_default { Mode::Admin } else { Mode::Workspace })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookie_parse() {
        assert_eq!(cookie_value("a=1; vs_mode=admin; b=2", "vs_mode"), Some("admin"));
        assert_eq!(cookie_value("vs_mode_x=admin", "vs_mode"), None);
        assert_eq!(cookie_value("", "vs_mode"), None);
    }
    #[test]
    fn non_admin_never_admin() {
        assert_eq!(resolve(Some(Mode::Admin), Some(Mode::Admin), false, true), Mode::Workspace);
        assert_eq!(resolve(None, None, true, true), Mode::Admin);
        assert_eq!(resolve(None, Some(Mode::Admin), true, false), Mode::Admin);
        assert_eq!(resolve(Some(Mode::Workspace), Some(Mode::Admin), true, true), Mode::Workspace);
    }
    #[test]
    fn parse_names() {
        assert_eq!(Mode::parse("Admin"), Some(Mode::Admin));
        assert_eq!(Mode::parse("my-workspace"), Some(Mode::Workspace));
        assert_eq!(Mode::parse("root"), None);
    }
}
