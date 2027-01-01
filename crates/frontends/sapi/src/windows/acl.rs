//! Asks Windows what [`crate::permissions`] and registration need to know about a path.

use std::ffi::{c_void, OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};

use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    GetAce, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows_core::{PCWSTR, PWSTR};

use crate::permissions::{Grant, Permissions};

const ALLOWED: [u8; 2] = [0, 9];
/// Deny entries: ignoring them can only make a path look weaker than it is.
const DENIED: [u8; 4] = [1, 6, 10, 12];
const INHERIT_ONLY: u8 = 0x8;
/// `GetDriveTypeW`'s answer for a drive whose media cannot be removed.
const DRIVE_FIXED: u32 = 3;

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// Whether Windows reports the drive of a drive-letter `path` as fixed.
pub(super) fn is_on_fixed_drive(path: &Path) -> bool {
    path.ancestors().last().is_some_and(|root| {
        let root = wide(root.as_os_str());
        // SAFETY: `root` is NUL-terminated and outlives the call.
        unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_FIXED }
    })
}

/// Memory Windows allocated with `LocalAlloc`.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a call that documents `LocalFree` as its release, and
        // nothing borrows from it once its owner is dropped.
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

/// The text form of `sid`; a null one is an error.
///
/// # Safety
///
/// `sid` must be null or point to a valid security identifier.
unsafe fn sid_string(sid: PSID) -> io::Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: `sid` is null, which Windows refuses, or valid per this function's contract, and
    // `text` is a valid out-pointer.
    unsafe { ConvertSidToStringSidW(sid, &mut text) }?;
    let _owned = Local(text.0.cast());
    // SAFETY: on success `text` is a NUL-terminated string that `_owned` keeps alive.
    unsafe { text.to_string() }.map_err(io::Error::other)
}

/// The grant an entry makes, if it is an "allow" entry.
///
/// # Safety
///
/// `acl` must point to a valid access control list.
unsafe fn grant(acl: *const ACL, index: u32) -> io::Result<Option<Grant>> {
    let mut entry = ptr::null_mut();
    // SAFETY: `acl` is valid per this function's contract and `entry` is a valid out-pointer.
    unsafe { GetAce(acl, index, &mut entry) }?;
    let entry = NonNull::new(entry)
        .ok_or_else(|| io::Error::other("Windows returned no permission entry"))?;
    // SAFETY: on success `entry` is a DWORD-aligned entry inside the valid `acl`, and every entry
    // starts with an `ACE_HEADER`.
    let header = unsafe { entry.cast::<ACE_HEADER>().read() };
    if DENIED.contains(&header.AceType) {
        return Ok(None);
    }
    if !ALLOWED.contains(&header.AceType) {
        let kind = header.AceType;
        return Err(io::Error::other(format!("unknown permission type {kind}")));
    }
    let allowed = entry.cast::<ACCESS_ALLOWED_ACE>().as_ptr();
    // SAFETY: both allow types share `ACCESS_ALLOWED_ACE`'s layout, with the SID at `SidStart`.
    let (mask, sid) = unsafe { ((*allowed).Mask, ptr::addr_of_mut!((*allowed).SidStart)) };
    // SAFETY: an allow entry of the valid `acl` holds a valid security identifier at `SidStart`.
    let sid = unsafe { sid_string(PSID(sid.cast())) }?;
    let inherit_only = header.AceFlags & INHERIT_ONLY != 0;
    Ok(Some(Grant {
        sid,
        mask,
        inherit_only,
    }))
}

/// Every grant in `acl`; an absent list grants everyone everything, so it is an error.
///
/// # Safety
///
/// `acl` must be null or point to a valid access control list.
unsafe fn grants(acl: *const ACL) -> io::Result<Vec<Grant>> {
    if acl.is_null() {
        return Err(io::Error::other("it has no permission list"));
    }
    // SAFETY: non-null, so valid per this function's contract.
    let count = u32::from(unsafe { (*acl).AceCount });
    (0..count)
        // SAFETY: `acl` is valid per this function's contract.
        .filter_map(|index| unsafe { grant(acl, index) }.transpose())
        .collect()
}

/// The owner and permission list of a drive-letter `path`, however long it is.
pub(super) fn read(path: &Path) -> io::Result<Permissions> {
    let mut verbatim = OsString::from(r"\\?\");
    verbatim.push(path);
    let name = wide(&verbatim);
    let mut owner = PSID::default();
    let mut acl = ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `name` is NUL-terminated and outlives the call; the other arguments are valid
    // out-pointers.
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut acl),
            None,
            &mut descriptor,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status.0 as i32));
    }
    let _owned = Local(descriptor.0);
    // SAFETY: on success `acl` is null or points into `descriptor`, which `_owned` keeps alive.
    let grants = unsafe { grants(acl) }?;
    // SAFETY: on success `owner` is null or points into `descriptor`, which `_owned` keeps alive.
    let owner = unsafe { sid_string(owner) }?;
    Ok(Permissions { owner, grants })
}
