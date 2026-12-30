//! The two menus. Keep them in code or in a JSON file (`NavSet::from_json`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::mode::Mode;

/// One menu link.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// Stable id, unique across both menus (used for the active state and tests).
    pub id: String,
    pub label: String,
    /// Link. `{tenant}` is replaced with the viewer's workspace id.
    pub href: String,
    /// Icon name the front end understands (the widget ships a small set).
    #[serde(default)]
    pub icon: String,
    /// Optional count badge key; the host fills counts in its own front end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// `"button"` draws the entry as a filled button at the top of its group (e.g. Create card).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Free-form tag the host can use in `ViewHost::item_visible` (e.g. "owner", "billing").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
}

/// A titled, collapsible group of links.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Group {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub collapsed: bool,
    pub items: Vec<Item>,
}

/// Both menus, plus the Help links that sit behind one button at the bottom.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NavSet {
    pub workspace: Vec<Group>,
    pub admin: Vec<Group>,
    #[serde(default)]
    pub help: Vec<Item>,
    /// Home link of each view. Both should be the analytics dashboard.
    pub home_workspace: String,
    pub home_admin: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavError {
    DuplicateId(String),
    EmptyLabel(String),
    GroupTooLong { group: String, items: usize, max: usize },
    EmptyGroup(String),
    AdminLinkOutsideAdmin { id: String, href: String },
    WorkspaceLinkInsideAdmin { id: String, href: String },
    HomeMissing(Mode),
}

impl std::fmt::Display for NavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NavError::DuplicateId(id) => write!(f, "menu id `{id}` is used twice"),
            NavError::EmptyLabel(id) => write!(f, "menu entry `{id}` has no label"),
            NavError::GroupTooLong { group, items, max } => {
                write!(f, "group `{group}` has {items} links; keep it to {max} or fewer (use tabs inside a screen)")
            }
            NavError::EmptyGroup(g) => write!(f, "group `{g}` has no links"),
            NavError::AdminLinkOutsideAdmin { id, href } => {
                write!(f, "admin link `{id}` ({href}) is not under an admin path prefix")
            }
            NavError::WorkspaceLinkInsideAdmin { id, href } => {
                write!(f, "workspace link `{id}` ({href}) points into an admin path")
            }
            NavError::HomeMissing(m) => write!(f, "the {} home link is not in the {} menu", m.as_str(), m.as_str()),
        }
    }
}

impl NavSet {
    pub fn from_json(s: &str) -> Result<NavSet, serde_json::Error> {
        serde_json::from_str(s)
    }

    pub fn groups(&self, mode: Mode) -> &[Group] {
        match mode {
            Mode::Workspace => &self.workspace,
            Mode::Admin => &self.admin,
        }
    }

    pub fn home(&self, mode: Mode) -> &str {
        match mode {
            Mode::Workspace => &self.home_workspace,
            Mode::Admin => &self.home_admin,
        }
    }

    /// Check the menu before serving it. Run this in a unit test in the host app too.
    pub fn validate(&self, admin_prefixes: &[String], max_per_group: usize) -> Vec<NavError> {
        let mut errs = Vec::new();
        let mut seen = HashSet::new();
        let is_admin_href = |h: &str| admin_prefixes.iter().any(|p| path_under(h, p));
        for (mode, groups) in [(Mode::Workspace, &self.workspace), (Mode::Admin, &self.admin)] {
            for g in groups {
                if !seen.insert(format!("group:{}", g.id)) {
                    errs.push(NavError::DuplicateId(g.id.clone()));
                }
                if g.label.trim().is_empty() {
                    errs.push(NavError::EmptyLabel(g.id.clone()));
                }
                if g.items.is_empty() {
                    errs.push(NavError::EmptyGroup(g.id.clone()));
                }
                if g.items.len() > max_per_group {
                    errs.push(NavError::GroupTooLong { group: g.id.clone(), items: g.items.len(), max: max_per_group });
                }
                for it in &g.items {
                    if !seen.insert(it.id.clone()) {
                        errs.push(NavError::DuplicateId(it.id.clone()));
                    }
                    if it.label.trim().is_empty() {
                        errs.push(NavError::EmptyLabel(it.id.clone()));
                    }
                    match mode {
                        Mode::Admin if !is_admin_href(&it.href) => {
                            errs.push(NavError::AdminLinkOutsideAdmin { id: it.id.clone(), href: it.href.clone() })
                        }
                        Mode::Workspace if is_admin_href(&it.href) => {
                            errs.push(NavError::WorkspaceLinkInsideAdmin { id: it.id.clone(), href: it.href.clone() })
                        }
                        _ => {}
                    }
                }
            }
        }
        for mode in [Mode::Workspace, Mode::Admin] {
            let home = self.home(mode);
            if !self.groups(mode).iter().flat_map(|g| &g.items).any(|i| i.href == home) {
                errs.push(NavError::HomeMissing(mode));
            }
        }
        errs
    }

    /// The menu one viewer sees: their view only, `{tenant}` filled, hidden items and
    /// then-empty groups dropped.
    pub fn for_viewer(&self, mode: Mode, tenant: Option<&str>, visible: impl Fn(&Item) -> bool) -> Vec<Group> {
        self.groups(mode)
            .iter()
            .filter_map(|g| {
                let items: Vec<Item> = g
                    .items
                    .iter()
                    .filter(|i| visible(i))
                    .map(|i| Item { href: fill(&i.href, tenant), ..i.clone() })
                    .collect();
                (!items.is_empty()).then(|| Group { items, ..g.clone() })
            })
            .collect()
    }
}

pub(crate) fn fill(href: &str, tenant: Option<&str>) -> String {
    match tenant {
        Some(t) => href.replace("{tenant}", t),
        None => href.to_string(),
    }
}

/// `true` when `path` is `prefix` or sits below it (`/admin` covers `/admin` and
/// `/admin/users`, not `/administrator`). Query strings are ignored.
pub fn path_under(path: &str, prefix: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() {
        return false;
    }
    path == prefix || path.starts_with(&format!("{prefix}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_rules() {
        assert!(path_under("/admin", "/admin"));
        assert!(path_under("/admin/users?x=1", "/admin/"));
        assert!(!path_under("/administrator", "/admin"));
        assert!(!path_under("/app/admin", "/admin"));
        assert!(!path_under("/anything", ""));
    }

    #[test]
    fn tenant_fill() {
        assert_eq!(fill("/{tenant}/home", Some("t1")), "/t1/home");
        assert_eq!(fill("/home", Some("t1")), "/home");
    }
}
