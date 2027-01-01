//! Paths as the NUL-terminated bytes that eSpeak NG opens files with.

use std::ffi::CString;
use std::path::Path;

/// `path` as the bytes that make eSpeak NG open exactly `path`, or the reason why none do.
pub(crate) fn narrow_path(path: &Path) -> Result<CString, &'static str> {
    CString::new(path_bytes(path)?).map_err(|_| "contains a NUL character")
}

#[cfg(not(windows))]
fn path_bytes(path: &Path) -> Result<Vec<u8>, &'static str> {
    path.to_str()
        .map(|text| text.as_bytes().to_vec())
        .ok_or("is not valid UTF-8")
}

#[cfg(windows)]
fn path_bytes(path: &Path) -> Result<Vec<u8>, &'static str> {
    use std::os::windows::ffi::OsStrExt;

    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let narrow = code_page::encode(&wide).ok_or("has characters outside the system code page")?;
    code_page::runtime_reads_as(&narrow, &wide)
        .then_some(narrow)
        .ok_or("has characters that a UTF-8 C runtime locale reads differently")
}

#[cfg(windows)]
mod code_page {
    use std::ffi::c_uint;
    use std::ptr;
    use windows_sys::Win32::Globalization::{
        MultiByteToWideChar, WideCharToMultiByte, CP_ACP, CP_OEMCP, CP_UTF8,
    };
    use windows_sys::Win32::Storage::FileSystem::AreFileApisANSI;

    extern "C" {
        fn ___lc_codepage_func() -> c_uint;
    }

    /// `wide` in the code page of the system's narrow file functions, which list the voices.
    /// `None` when the result does not convert back to `wide`: Windows replaces a missing
    /// character by a similar one.
    pub(super) fn encode(wide: &[u16]) -> Option<Vec<u8>> {
        let page = system_code_page();
        to_narrow(page, wide).filter(|narrow| to_wide(page, narrow).as_deref() == Some(wide))
    }

    /// Whether the C runtime, which opens the files, reads `narrow` as `wide` too. It uses UTF-8
    /// when its locale is UTF-8, else the system's code page.
    pub(super) fn runtime_reads_as(narrow: &[u8], wide: &[u16]) -> bool {
        // SAFETY: the function takes no arguments and only reads the C runtime's locale.
        let runtime_page = unsafe { ___lc_codepage_func() };
        runtime_page != CP_UTF8 || to_wide(CP_UTF8, narrow).as_deref() == Some(wide)
    }

    fn system_code_page() -> u32 {
        // SAFETY: the function takes no arguments and only reads a process-wide flag.
        if unsafe { AreFileApisANSI() } != 0 {
            CP_ACP
        } else {
            CP_OEMCP
        }
    }

    fn to_narrow(page: u32, wide: &[u16]) -> Option<Vec<u8>> {
        let length = i32::try_from(wide.len()).ok()?;
        let convert = |output: *mut u8, size: i32| {
            // SAFETY: `wide` holds `length` units, and `output` is writable for `size` bytes or
            // `size` is 0, which only asks for the size.
            unsafe {
                WideCharToMultiByte(
                    page,
                    0,
                    wide.as_ptr(),
                    length,
                    output,
                    size,
                    ptr::null(),
                    ptr::null_mut(),
                )
            }
        };
        let size = convert(ptr::null_mut(), 0);
        let mut narrow = vec![0; usize::try_from(size).ok()?];
        (size > 0 && convert(narrow.as_mut_ptr(), size) == size).then_some(narrow)
    }

    fn to_wide(page: u32, narrow: &[u8]) -> Option<Vec<u16>> {
        let length = i32::try_from(narrow.len()).ok()?;
        let convert = |output: *mut u16, size: i32| {
            // SAFETY: `narrow` holds `length` bytes, and `output` is writable for `size` units or
            // `size` is 0, which only asks for the size.
            unsafe { MultiByteToWideChar(page, 0, narrow.as_ptr(), length, output, size) }
        };
        let size = convert(ptr::null_mut(), 0);
        let mut wide = vec![0; usize::try_from(size).ok()?];
        (size > 0 && convert(wide.as_mut_ptr(), size) == size).then_some(wide)
    }
}
