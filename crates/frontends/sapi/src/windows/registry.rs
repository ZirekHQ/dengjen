//! Writes and removes the registration that [`crate::registration`] describes.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, E_ACCESSDENIED, E_FAIL};
use windows_registry::{Key, CURRENT_USER, LOCAL_MACHINE};

use super::acl;
use crate::permissions;
use crate::registration::{self, InstallOptions, Scope};

fn hive(scope: Scope) -> &'static Key {
    match scope {
        Scope::Machine => LOCAL_MACHINE,
        Scope::User => CURRENT_USER,
    }
}

fn write(root: &Key, values: &[registration::Value]) -> windows_core::Result<()> {
    values.iter().try_for_each(|value| {
        root.create(&value.key)?
            .set_string(value.name.as_deref().unwrap_or(""), &value.data)
    })
}

fn requested_voices_dir(options: &InstallOptions) -> windows_core::Result<PathBuf> {
    match &options.voices_dir {
        // The path is stored in each voice token and read back inside the host process, whose
        // working directory is not regsvr32's, so a relative `voices=` must be made absolute now.
        Some(dir) => std::path::absolute(dir).map_err(|error| {
            windows_core::Error::new(
                E_FAIL,
                format!("cannot resolve voices directory {}: {error}", dir.display()),
            )
        }),
        None => Ok(super::dll_dir()?.join("voices")),
    }
}

fn denied(reason: impl std::fmt::Display) -> windows_core::Error {
    windows_core::Error::new(
        E_ACCESSDENIED,
        format!("not registering for all users: {reason}; use /n /i:user instead"),
    )
}

/// The path with every link resolved, so that what is checked is what gets registered.
fn resolved(path: &Path) -> windows_core::Result<PathBuf> {
    let target = std::fs::canonicalize(path)
        .map_err(|error| denied(format!("cannot resolve {}: {error}", path.display())))?;
    permissions::local_path(&target)
        .filter(|local| acl::is_on_fixed_drive(local))
        .ok_or_else(|| denied(format!("{} is not on a fixed drive", path.display())))
}

/// The DLL and voices paths to register for `scope`.
fn locations(scope: Scope, voices_dir: PathBuf) -> windows_core::Result<(PathBuf, PathBuf)> {
    let dll = super::dll_path()?;
    if scope == Scope::User {
        return Ok((dll, voices_dir));
    }
    let (dll, voices_dir) = (resolved(&dll)?, resolved(&voices_dir)?);
    let dll_dir = dll
        .parent()
        .ok_or_else(|| denied("the DLL has no folder"))?;
    permissions::verify_admin_only(&[dll_dir, &voices_dir], acl::read).map_err(denied)?;
    Ok((dll, voices_dir))
}

fn voices_in(dir: &Path) -> windows_core::Result<Vec<registration::Voice>> {
    let voices = registration::discover(dir);
    if voices.is_empty() {
        return Err(windows_core::Error::new(
            E_FAIL,
            format!(
                "no voices in {}; put voices there as piper/<key>/<key>.onnx.json first",
                dir.display()
            ),
        ));
    }
    Ok(voices)
}

pub(super) fn register(options: &InstallOptions) -> windows_core::Result<()> {
    let requested = requested_voices_dir(options)?;
    voices_in(&requested)?;
    let (dll, voices_dir) = locations(options.scope, requested)?;
    let voices = voices_in(&voices_dir)?;
    let root = hive(options.scope);
    // Start from a clean slate so voices removed from disk disappear from the voice list too.
    unregister(options.scope)?;
    write(root, &registration::class_values(&dll))?;
    voices
        .iter()
        .try_for_each(|voice| write(root, &registration::token_values(voice, options.kurdish)))
}

pub(super) fn unregister(scope: Scope) -> windows_core::Result<()> {
    let root = hive(scope);
    if let Ok(tokens) = root.options().read().write().open(registration::TOKENS_KEY) {
        let ours: Vec<String> = tokens
            .keys()?
            .filter(|name| name.starts_with(registration::TOKEN_PREFIX))
            .collect();
        ours.iter().try_for_each(|name| tokens.remove_tree(name))?;
    }
    match root.remove_tree(registration::CLASS_KEY) {
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
        other => other,
    }
}
