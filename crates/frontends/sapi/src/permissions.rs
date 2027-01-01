//! Decides whether only administrators can change the files a machine-wide voice loads.
#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const ADMINISTRATORS: &str = "S-1-5-32-544";
const SYSTEM: &str = "S-1-5-18";
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
/// Placeholders that grant nothing to another account on the object they are on.
const OWNER_PLACEHOLDERS: [&str; 2] = ["S-1-3-0", "S-1-3-4"];

const FILE_WRITE_DATA: u32 = 0x2;
const FILE_APPEND_DATA: u32 = 0x4;
const FILE_DELETE_CHILD: u32 = 0x40;
const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
const DELETE: u32 = 0x1_0000;
const WRITE_DAC: u32 = 0x4_0000;
const WRITE_OWNER: u32 = 0x8_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

/// Rights that let an account swap out an existing entry.
const REPLACE: u32 = FILE_DELETE_CHILD | DELETE | WRITE_DAC | WRITE_OWNER | GENERIC_ALL;
/// Rights that let an account change what is loaded, including by adding files.
const MODIFY: u32 =
    REPLACE | FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_ATTRIBUTES | GENERIC_WRITE;

/// One "allow" entry of a permission list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub sid: String,
    pub mask: u32,
    /// Whether it applies only to what is created inside, not to the object itself.
    pub inherit_only: bool,
}

/// Who owns a file or folder, and what its permission list allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permissions {
    pub owner: String,
    pub grants: Vec<Grant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A file that is loaded, or a folder it is loaded from, including what is added to it later.
    Contents,
    /// A folder above the contents, where creating new entries is harmless.
    Parent,
    /// A parent that cannot itself be deleted or renamed.
    DriveRoot,
}

/// The account that makes a file or folder unsafe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Weakness {
    Owner(String),
    Access(String),
}

#[derive(Debug)]
pub enum Rejection {
    Weak { path: PathBuf, weakness: Weakness },
    Unreadable { path: PathBuf, error: io::Error },
    Link { path: PathBuf },
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Weak { path, weakness } => {
                let (verb, sid) = match weakness {
                    Weakness::Owner(sid) => ("is owned by", sid),
                    Weakness::Access(sid) => ("can be changed by", sid),
                };
                write!(f, "{} {verb} the non-administrator {sid}", path.display())
            }
            Self::Unreadable { path, error } => {
                write!(f, "cannot check {}: {error}", path.display())
            }
            Self::Link { path } => write!(f, "{} is a link", path.display()),
        }
    }
}

/// Whether `sid` is the Domain Admins or Enterprise Admins group of a domain.
fn is_domain_administrators(sid: &str) -> bool {
    sid.strip_prefix("S-1-5-21-").is_some_and(|rest| {
        let parts: Vec<&str> = rest.split('-').collect();
        matches!(parts[..], [_, _, _, "512" | "519"])
    })
}

fn is_trusted(sid: &str) -> bool {
    [ADMINISTRATORS, SYSTEM, TRUSTED_INSTALLER].contains(&sid) || is_domain_administrators(sid)
}

/// Whether only trusted accounts can change an object used in `role`.
pub fn check(permissions: &Permissions, role: Role) -> Result<(), Weakness> {
    // An owner can always rewrite the permission list, whatever it says now.
    if !is_trusted(&permissions.owner) {
        return Err(Weakness::Owner(permissions.owner.clone()));
    }
    let inherited_counts = role == Role::Contents;
    let forbidden = match role {
        Role::Contents => MODIFY,
        Role::Parent => REPLACE,
        Role::DriveRoot => REPLACE & !DELETE,
    };
    permissions
        .grants
        .iter()
        .find(|grant| {
            grant.mask & forbidden != 0
                && (inherited_counts || !grant.inherit_only)
                && !is_trusted(&grant.sid)
                && !OWNER_PLACEHOLDERS.contains(&grant.sid.as_str())
        })
        .map_or(Ok(()), |grant| Err(Weakness::Access(grant.sid.clone())))
}

fn unreadable(path: &Path) -> impl FnOnce(io::Error) -> Rejection + '_ {
    |error| Rejection::Unreadable {
        path: path.to_owned(),
        error,
    }
}

fn check_path(
    path: &Path,
    role: Role,
    read: &impl Fn(&Path) -> io::Result<Permissions>,
) -> Result<(), Rejection> {
    let permissions = read(path).map_err(unreadable(path))?;
    check(&permissions, role).map_err(|weakness| Rejection::Weak {
        path: path.to_owned(),
        weakness,
    })
}

fn refuse_link(path: &Path) -> Result<(), Rejection> {
    if fs::symlink_metadata(path)
        .map_err(unreadable(path))?
        .is_symlink()
    {
        return Err(Rejection::Link {
            path: path.to_owned(),
        });
    }
    Ok(())
}

/// A folder's entries, none of which may be a link; none for a file.
fn entries(path: &Path) -> Result<Vec<PathBuf>, Rejection> {
    if !fs::metadata(path).map_err(unreadable(path))?.is_dir() {
        return Ok(Vec::new());
    }
    fs::read_dir(path)
        .map_err(unreadable(path))?
        .map(|entry| {
            let entry = entry.map_err(unreadable(path))?.path();
            refuse_link(&entry)?;
            Ok(entry)
        })
        .collect()
}

/// The drive-letter form of a resolved Windows path; `None` for network and volume paths, and
/// for paths that would name something else without the `\\?\` prefix.
pub fn local_path(resolved: &Path) -> Option<PathBuf> {
    let text = resolved.to_str()?;
    let plain = text.strip_prefix(r"\\?\").unwrap_or(text);
    let keeps_meaning = !plain.split('\\').any(|part| part.ends_with(['.', ' ']));
    (plain.as_bytes().get(1) == Some(&b':') && keeps_meaning).then(|| PathBuf::from(plain))
}

fn parent_role(parent: &Path) -> Role {
    if parent.parent().is_some() {
        Role::Parent
    } else {
        Role::DriveRoot
    }
}

fn check_parents(
    path: &Path,
    checked: &mut HashSet<PathBuf>,
    read: &impl Fn(&Path) -> io::Result<Permissions>,
) -> Result<(), Rejection> {
    path.ancestors()
        .skip(1)
        .filter(|parent| checked.insert(parent.to_path_buf()))
        .try_for_each(|parent| check_path(parent, parent_role(parent), read))
}

/// Checks `roots`, everything inside them and every folder above. `roots` must be absolute, and
/// neither they nor anything inside them may be or go through a link.
pub fn verify_admin_only(
    roots: &[&Path],
    read: impl Fn(&Path) -> io::Result<Permissions>,
) -> Result<(), Rejection> {
    roots
        .iter()
        .flat_map(|root| root.ancestors())
        .try_for_each(refuse_link)?;
    let mut pending: Vec<PathBuf> = roots.iter().map(|root| root.to_path_buf()).collect();
    let mut contents = HashSet::new();
    let mut parents = HashSet::new();
    while let Some(path) = pending.pop() {
        if contents.insert(path.clone()) {
            check_path(&path, Role::Contents, &read)?;
            pending.extend(entries(&path)?);
            check_parents(&path, &mut parents, &read)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const ADMINS: &str = "S-1-5-32-544";
    const SYSTEM: &str = "S-1-5-18";
    const TRUSTED_INSTALLER: &str =
        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
    const USERS: &str = "S-1-5-32-545";
    const AUTHENTICATED: &str = "S-1-5-11";
    const FULL: u32 = 0x001F_01FF;
    const READ_EXECUTE: u32 = 0x0012_00A9;

    fn owned_by(owner: &str, grants: &[(&str, u32)]) -> Permissions {
        Permissions {
            owner: owner.to_owned(),
            grants: grants
                .iter()
                .map(|&(sid, mask)| Grant {
                    sid: sid.to_owned(),
                    mask,
                    inherit_only: false,
                })
                .collect(),
        }
    }

    fn locked() -> Permissions {
        owned_by(ADMINS, &[(ADMINS, FULL), (USERS, READ_EXECUTE)])
    }

    fn users_may(mask: u32) -> Permissions {
        owned_by(ADMINS, &[(ADMINS, FULL), (USERS, mask)])
    }

    #[test]
    fn domain_and_enterprise_administrators_are_trusted() {
        for sid in [
            "S-1-5-21-1111111111-2222222222-333333333-512",
            "S-1-5-21-1111111111-2222222222-333333333-519",
        ] {
            let permissions = owned_by(sid, &[(sid, FULL)]);
            assert_eq!(check(&permissions, Role::Contents), Ok(()), "{sid}");
        }
    }

    #[test]
    fn other_domain_accounts_and_look_alike_identifiers_are_rejected() {
        for sid in [
            "S-1-5-21-1111111111-2222222222-333333333-513",
            "S-1-5-21-1111111111-2222222222-333333333-1001",
            "S-1-5-21-1111111111-2222222222-512",
            "S-1-5-21-1111111111-2222222222-333333333-444-512",
            "S-1-5-32-512",
        ] {
            let permissions = owned_by(sid, &[(ADMINS, FULL)]);
            assert_eq!(
                check(&permissions, Role::Contents),
                Err(Weakness::Owner(sid.to_owned())),
                "{sid}"
            );
        }
    }

    #[test]
    fn program_files_defaults_pass() {
        let permissions = owned_by(
            TRUSTED_INSTALLER,
            &[
                (TRUSTED_INSTALLER, FULL),
                (SYSTEM, FULL),
                (ADMINS, FULL),
                (USERS, READ_EXECUTE),
                ("S-1-15-2-1", READ_EXECUTE),
            ],
        );
        assert_eq!(check(&permissions, Role::Contents), Ok(()));
        assert_eq!(check(&permissions, Role::Parent), Ok(()));
    }

    #[test]
    fn a_drive_root_that_lets_users_create_folders_passes_only_as_a_parent() {
        let root = owned_by(
            TRUSTED_INSTALLER,
            &[(ADMINS, FULL), (USERS, READ_EXECUTE), (AUTHENTICATED, 0x4)],
        );
        assert_eq!(check(&root, Role::Parent), Ok(()));
        assert_eq!(
            check(&root, Role::Contents),
            Err(Weakness::Access(AUTHENTICATED.to_owned()))
        );
    }

    #[test]
    fn every_way_to_change_contents_is_rejected() {
        // write, append, delete child, set attributes, delete, permissions, ownership, generics
        for mask in [
            0x2,
            0x4,
            0x40,
            0x100,
            0x1_0000,
            0x4_0000,
            0x8_0000,
            0x1000_0000,
            0x4000_0000,
        ] {
            assert_eq!(
                check(&users_may(mask), Role::Contents),
                Err(Weakness::Access(USERS.to_owned())),
                "{mask:#x}"
            );
        }
    }

    #[test]
    fn a_parent_is_rejected_only_when_the_child_can_be_replaced() {
        for mask in [0x40, 0x1_0000, 0x4_0000, 0x8_0000, 0x1000_0000] {
            assert!(check(&users_may(mask), Role::Parent).is_err(), "{mask:#x}");
        }
        for mask in [0x2, 0x4, 0x4000_0000] {
            assert_eq!(check(&users_may(mask), Role::Parent), Ok(()), "{mask:#x}");
        }
    }

    #[test]
    fn delete_on_a_drive_root_is_harmless_but_deleting_its_children_is_not() {
        let tree = TempTree::new();
        let drive = tree.0.ancestors().last().unwrap();
        assert!(verify_admin_only(&[&tree.0], reader(&[(drive, 0x1_0000)])).is_ok());
        let result = verify_admin_only(&[&tree.0], reader(&[(drive, 0x40)]));
        assert_eq!(rejected_path(result), drive);
    }

    #[test]
    fn a_grant_that_only_new_files_inherit_is_rejected_for_contents() {
        let mut permissions = users_may(0x1000_0000);
        permissions.grants[1].inherit_only = true;
        assert_eq!(
            check(&permissions, Role::Contents),
            Err(Weakness::Access(USERS.to_owned()))
        );
        assert_eq!(check(&permissions, Role::Parent), Ok(()));
        assert_eq!(check(&permissions, Role::DriveRoot), Ok(()));
    }

    #[test]
    fn an_untrusted_owner_is_rejected() {
        let user = "S-1-5-21-1-2-3-1001";
        assert_eq!(
            check(&owned_by(user, &[(ADMINS, FULL)]), Role::Parent),
            Err(Weakness::Owner(user.to_owned()))
        );
    }

    #[test]
    fn creator_owner_and_owner_rights_grants_pass() {
        let permissions = owned_by(ADMINS, &[("S-1-3-0", FULL), ("S-1-3-4", FULL)]);
        assert_eq!(check(&permissions, Role::Contents), Ok(()));
    }

    struct TempTree(PathBuf);

    impl TempTree {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "dengjen-sapi-acl-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(fs::canonicalize(dir).unwrap())
        }

        fn file(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"x").unwrap();
            path
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn reader(weak: &[(&Path, u32)]) -> impl Fn(&Path) -> io::Result<Permissions> {
        let weak: HashMap<PathBuf, u32> = weak
            .iter()
            .map(|&(path, mask)| (path.to_owned(), mask))
            .collect();
        move |path| Ok(weak.get(path).map_or_else(locked, |&mask| users_may(mask)))
    }

    fn rejected_path(result: Result<(), Rejection>) -> PathBuf {
        match result {
            Err(Rejection::Weak { path, .. }) => path,
            other => panic!("expected a weak path, got {other:?}"),
        }
    }

    #[test]
    fn a_locked_tree_passes() {
        let tree = TempTree::new();
        tree.file("app/voices/piper/v/v.onnx");
        let app = tree.0.join("app");
        assert!(verify_admin_only(&[&app], reader(&[])).is_ok());
    }

    #[test]
    fn a_writable_file_deep_in_the_tree_is_rejected() {
        let tree = TempTree::new();
        let model = tree.file("app/voices/piper/v/v.onnx");
        let app = tree.0.join("app");
        let result = verify_admin_only(&[&app], reader(&[(&model, 0x2)]));
        assert_eq!(rejected_path(result), model);
    }

    #[test]
    fn a_parent_that_allows_renaming_is_rejected() {
        let tree = TempTree::new();
        tree.file("outer/app/dengjen_sapi.dll");
        let outer = tree.0.join("outer");
        let app = outer.join("app");
        let result = verify_admin_only(&[&app], reader(&[(&outer, 0x40)]));
        assert_eq!(rejected_path(result), outer);
    }

    #[test]
    fn unreadable_permissions_are_rejected() {
        let tree = TempTree::new();
        let result = verify_admin_only(&[&tree.0], |_: &Path| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });
        assert!(matches!(result, Err(Rejection::Unreadable { .. })));
    }

    #[test]
    fn only_paths_on_a_local_drive_can_be_registered() {
        let local = Some(PathBuf::from(r"C:\Program Files\x"));
        assert_eq!(local_path(Path::new(r"\\?\C:\Program Files\x")), local);
        assert_eq!(local_path(Path::new(r"C:\Program Files\x")), local);
        for remote in [
            r"\\?\UNC\server\share",
            r"\\server\share",
            r"\\?\Volume{1}\x",
            // Without the prefix, Windows drops the trailing dot or space and names another folder.
            r"\\?\C:\apps.\x",
            r"\\?\C:\apps \x",
        ] {
            assert_eq!(local_path(Path::new(remote)), None, "{remote}");
        }
    }

    #[cfg(unix)]
    fn rejected_link(result: Result<(), Rejection>) -> PathBuf {
        match result {
            Err(Rejection::Link { path }) => path,
            other => panic!("expected a link, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_a_checked_folder_is_rejected_even_when_its_target_is_safe() {
        for target in ["elsewhere/model.onnx", "elsewhere"] {
            let tree = TempTree::new();
            tree.file("elsewhere/model.onnx");
            tree.file("app/dengjen_sapi.dll");
            let link = tree.0.join("app/link");
            std::os::unix::fs::symlink(tree.0.join(target), &link).unwrap();
            let app = tree.0.join("app");
            let result = verify_admin_only(&[&app], reader(&[]));
            assert_eq!(rejected_link(result), link, "{target}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_or_goes_through_a_link_is_rejected() {
        let tree = TempTree::new();
        tree.file("real/app/dengjen_sapi.dll");
        let link = tree.0.join("link");
        std::os::unix::fs::symlink(tree.0.join("real"), &link).unwrap();
        for root in [link.clone(), link.join("app")] {
            let result = verify_admin_only(&[&root], reader(&[]));
            assert_eq!(rejected_link(result), link, "{}", root.display());
        }
    }
}
