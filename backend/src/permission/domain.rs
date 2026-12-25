//! Permissions: one code per thing a user may do, and what a user ends up
//! being allowed.

use std::collections::HashSet;

use serde::Serialize;

use super::seed;
use crate::role::domain::DataScope;

crate::varchar_enum! {
    /// What a permission stands for in the interface.
    pub enum PermissionKind {
        /// A page in the sidebar. Guards that page and the queries it makes.
        Menu = "menu",
        /// An action inside a page. Guards the endpoint behind it.
        Button = "button",
        /// Nothing visible; an endpoint only.
        Api = "api",
    }
}

/// A row of `sys_permission`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Permission {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    /// `模块:资源:动作`, for example `system:user:create`.
    pub code: String,
    pub kind: PermissionKind,
    /// The route of a menu; empty for everything else.
    pub path: String,
    /// The name of a menu's icon; the frontend knows what it means.
    pub icon: String,
    pub sort_order: i32,
    pub enabled: bool,
}

/// A permission as its creator describes it: everything but the id.
#[derive(Debug, Clone)]
pub struct NewPermission<'a> {
    pub parent_id: Option<i64>,
    pub name: &'a str,
    pub code: &'a str,
    pub kind: PermissionKind,
    pub path: &'a str,
    pub icon: &'a str,
    pub sort_order: i32,
}

/// Column widths, in characters.
pub const NAME_MAX_LEN: usize = 32;
pub const CODE_MAX_LEN: usize = 64;
pub const PATH_MAX_LEN: usize = 128;
pub const ICON_MAX_LEN: usize = 32;

/// A permission code: `模块:资源:动作`. Each part starts with a lowercase
/// letter and goes on with lowercase letters, digits and underscores.
pub fn is_valid_permission_code(code: &str) -> bool {
    let parts: Vec<&str> = code.split(':').collect();
    code.len() <= CODE_MAX_LEN
        && parts.len() == 3
        && parts.iter().all(|part| {
            let bytes = part.as_bytes();
            matches!(bytes.first(), Some(first) if first.is_ascii_lowercase())
                && bytes
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
        })
}

/// Whether this build guards its own routes with `code`. Such a permission
/// can be renamed and moved, never deleted or switched off: without it
/// nobody but the super administrator could administer anything again.
pub fn guards_this_build(code: &str) -> bool {
    seed::SYSTEM_PERMISSIONS.contains(&code)
}

/// A node of the whole tree, as an administrator sees it: everything, also
/// what is switched off, or this build could not switch it back on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct PermissionNode {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub code: String,
    pub kind: PermissionKind,
    pub path: String,
    pub icon: String,
    pub sort_order: i32,
    pub enabled: bool,
    /// A tree refers to itself: in the interface document the entries below
    /// are a reference to this very type, not the type written out again.
    #[schema(no_recursion)]
    pub children: Vec<PermissionNode>,
}

impl From<&Permission> for PermissionNode {
    fn from(permission: &Permission) -> Self {
        Self {
            id: permission.id,
            parent_id: permission.parent_id,
            name: permission.name.clone(),
            code: permission.code.clone(),
            kind: permission.kind,
            path: permission.path.clone(),
            icon: permission.icon.clone(),
            sort_order: permission.sort_order,
            enabled: permission.enabled,
            children: Vec::new(),
        }
    }
}

/// Every permission, nested: children under their parent, orphans at the
/// top, and a row inside a cycle left out, since it has no path to the top.
pub fn full_tree(all: &[Permission]) -> Vec<PermissionNode> {
    fn has_a_parent(permission: &Permission, all: &[Permission]) -> bool {
        permission
            .parent_id
            .is_some_and(|parent| all.iter().any(|candidate| candidate.id == parent))
    }

    fn level(parent: Option<i64>, all: &[Permission]) -> Vec<PermissionNode> {
        let mut nodes: Vec<PermissionNode> = all
            .iter()
            .filter(|permission| match parent {
                None => !has_a_parent(permission, all),
                Some(parent) => permission.parent_id == Some(parent),
            })
            .map(|permission| PermissionNode {
                children: level(Some(permission.id), all),
                ..PermissionNode::from(permission)
            })
            .collect();
        nodes.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then(a.id.cmp(&b.id)));
        nodes
    }

    level(None, all)
}

/// Everything a user is allowed, resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionSet {
    /// The codes the user holds through their roles.
    codes: HashSet<String>,
    /// The super administrator holds every code without being linked to it,
    /// including the ones added after the user was created.
    pub is_superuser: bool,
    pub data_scope: DataScope,
}

impl PermissionSet {
    pub fn new(codes: impl IntoIterator<Item = String>, data_scope: DataScope) -> Self {
        Self {
            codes: codes.into_iter().collect(),
            is_superuser: false,
            data_scope,
        }
    }

    pub fn superuser() -> Self {
        Self {
            codes: HashSet::from([seed::WILDCARD.to_owned()]),
            is_superuser: true,
            data_scope: DataScope::All,
        }
    }

    /// Whether the user may do what `code` names.
    pub fn has(&self, code: &str) -> bool {
        self.is_superuser || self.codes.contains(code)
    }

    /// The codes in a stable order, for responses and comparisons.
    pub fn sorted_codes(&self) -> Vec<String> {
        let mut codes: Vec<String> = self.codes.iter().cloned().collect();
        codes.sort();
        codes
    }
}

/// One entry of the sidebar, with the entries below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct MenuNode {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub path: String,
    pub icon: String,
    pub sort_order: i32,
    #[schema(no_recursion)]
    pub children: Vec<MenuNode>,
}

/// The sidebar for a user: the menu permissions they hold, with every parent
/// needed to reach them.
///
/// A folder is shown when any of the entries below it is: a folder's own code
/// guards nothing. Entries the user does not hold are left out, so a user
/// never sees a page they cannot open.
pub fn menu_tree(menus: &[Permission], granted: &PermissionSet) -> Vec<MenuNode> {
    /// Whether the row's parent is itself a menu in `menus`. A row whose
    /// parent is missing is treated as a top-level entry; a row inside a
    /// cycle has no path to the top and is left out.
    fn has_a_menu_parent(permission: &Permission, menus: &[Permission]) -> bool {
        permission.parent_id.is_some_and(|parent| {
            menus
                .iter()
                .any(|candidate| candidate.id == parent && candidate.kind == PermissionKind::Menu)
        })
    }

    fn level(parent: Option<i64>, menus: &[Permission], granted: &PermissionSet) -> Vec<MenuNode> {
        let mut nodes: Vec<MenuNode> = menus
            .iter()
            .filter(|permission| permission.kind == PermissionKind::Menu)
            // At the top: every row without a parent of its own kind.
            .filter(|permission| match parent {
                None => !has_a_menu_parent(permission, menus),
                Some(parent) => permission.parent_id == Some(parent),
            })
            .filter_map(|permission| {
                let children = level(Some(permission.id), menus, granted);
                if children.is_empty() && !granted.has(&permission.code) {
                    return None;
                }
                Some(MenuNode {
                    id: permission.id,
                    name: permission.name.clone(),
                    code: permission.code.clone(),
                    path: permission.path.clone(),
                    icon: permission.icon.clone(),
                    sort_order: permission.sort_order,
                    children,
                })
            })
            .collect();
        nodes.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then(a.id.cmp(&b.id)));
        nodes
    }

    level(None, menus, granted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(id: i64, parent_id: Option<i64>, code: &str, sort_order: i32) -> Permission {
        Permission {
            id,
            parent_id,
            name: code.to_owned(),
            code: code.to_owned(),
            kind: PermissionKind::Menu,
            path: String::new(),
            icon: String::new(),
            sort_order,
            enabled: true,
        }
    }

    fn system_menus() -> Vec<Permission> {
        vec![
            menu(1, None, "system:manage:view", 900),
            menu(10, Some(1), "system:user:view", 10),
            menu(20, Some(1), "system:role:view", 20),
            menu(30, Some(1), "system:log:view", 30),
        ]
    }

    #[test]
    fn a_superuser_holds_every_code() {
        let set = PermissionSet::superuser();
        assert!(set.has("system:user:view"));
        assert!(set.has("something:added:later"));
        assert_eq!(set.sorted_codes(), vec!["*"]);
    }

    #[test]
    fn an_ordinary_user_holds_exactly_their_codes() {
        let set = PermissionSet::new(["system:user:view".to_owned()], DataScope::SelfOnly);
        assert!(set.has("system:user:view"));
        assert!(!set.has("system:user:create"));
        assert!(!set.is_superuser);
    }

    #[test]
    fn a_folder_shows_when_anything_below_it_does() {
        // The user holds no `system:manage:view`; the folder still appears,
        // because the user can open the user page under it.
        let set = PermissionSet::new(["system:user:view".to_owned()], DataScope::SelfOnly);
        let tree = menu_tree(&system_menus(), &set);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].code, "system:manage:view");
        assert_eq!(tree[0].children.len(), 1);
        assert_eq!(tree[0].children[0].code, "system:user:view");
    }

    #[test]
    fn a_folder_with_nothing_to_show_is_hidden() {
        let set = PermissionSet::new([], DataScope::SelfOnly);
        assert!(menu_tree(&system_menus(), &set).is_empty());
    }

    #[test]
    fn entries_keep_their_order() {
        let set = PermissionSet::superuser();
        let tree = menu_tree(&system_menus(), &set);
        let codes: Vec<&str> = tree[0]
            .children
            .iter()
            .map(|node| node.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["system:user:view", "system:role:view", "system:log:view"]
        );
    }

    #[test]
    fn an_orphan_whose_parent_is_missing_becomes_a_root() {
        let menus = vec![menu(7, Some(999), "lost:page:view", 1)];
        let tree = menu_tree(&menus, &PermissionSet::superuser());
        assert_eq!(tree.len(), 1);
        assert!(tree[0].children.is_empty());
    }

    #[test]
    fn a_cycle_does_not_hang() {
        // Two rows that name each other as parent are nobody's child.
        let menus = vec![
            menu(1, Some(2), "a:one:view", 1),
            menu(2, Some(1), "a:two:view", 2),
        ];
        assert!(menu_tree(&menus, &PermissionSet::superuser()).is_empty());
    }

    #[test]
    fn the_whole_tree_nests_children_and_keeps_what_is_off() {
        let mut off = menu(3, Some(1), "a:off:view", 30);
        off.enabled = false;
        let all = vec![
            // Given out of order, and with the same sort value as another.
            menu(1, None, "a:folder:view", 900),
            menu(2, Some(1), "a:page:view", 10),
            menu(5, Some(1), "a:later:view", 10),
            off,
            // A button under the page.
            Permission {
                kind: PermissionKind::Button,
                ..menu(4, Some(2), "a:page:create", 11)
            },
        ];
        let tree = full_tree(&all);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].code, "a:folder:view");
        // By sort value, the lower first; the same sort value keeps id order.
        let codes: Vec<&str> = tree[0]
            .children
            .iter()
            .map(|node| node.code.as_str())
            .collect();
        assert_eq!(codes, ["a:page:view", "a:later:view", "a:off:view"]);
        // What is switched off is still there for an administrator to switch back on.
        assert!(!tree[0].children[2].enabled);
        assert!(tree[0].children[0].enabled);
        let button = &tree[0].children[0].children[0];
        assert_eq!(button.kind, PermissionKind::Button);
        assert!(button.children.is_empty());
    }

    #[test]
    fn the_whole_tree_puts_an_orphan_on_top_and_leaves_a_cycle_out() {
        let orphan = vec![menu(7, Some(999), "lost:page:view", 1)];
        assert_eq!(full_tree(&orphan)[0].code, "lost:page:view");

        let cycle = vec![
            menu(1, Some(2), "a:one:view", 1),
            menu(2, Some(1), "a:two:view", 2),
        ];
        assert!(full_tree(&cycle).is_empty());
    }

    #[test]
    fn a_permission_code_passes_only_with_the_rules() {
        for good in [
            "system:user:view",
            "report:daily:view",
            "a1:b2:c3",
            "dialogue:session:start_now",
        ] {
            assert!(is_valid_permission_code(good), "{good}");
        }
        for bad in [
            "",
            "system:user",
            "system:user:view:extra",
            "System:user:view",
            "system:user-view",
            "system:user:",
            ":user:view",
            "system:用户:view",
            "system:user:view!",
        ] {
            assert!(!is_valid_permission_code(bad), "{bad:?}");
        }
    }

    #[test]
    fn what_guards_this_build_is_known_by_name() {
        assert!(guards_this_build("system:user:view"));
        assert!(guards_this_build("system:manage:view"));
        // A module is not a promise: only the codes the seed puts there.
        assert!(!guards_this_build("system:user:export"));
        assert!(!guards_this_build("dialogue:session:start"));
    }
}
