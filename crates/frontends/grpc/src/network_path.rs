//! Recognition of Windows paths that name a network share or a device, from their text alone.
//! Resolving such a path contacts the server it names and can send it the user's credentials.

use std::path::{Path, PathBuf};

/// Always `false`: outside Windows the text of a path names no server.
#[cfg(not(windows))]
pub fn leaves_roots(_path: &Path, _roots: &[PathBuf]) -> bool {
    false
}

/// Whether `path` names a device, also as a reserved name such as `NUL` inside a folder, or a
/// network share that holds none of the canonical `roots`. A share is compared by its text, so
/// another name of the same server is refused. A mapped drive or a link on a local drive that
/// leads to a share is not recognised.
#[cfg(windows)]
pub fn leaves_roots(path: &Path, roots: &[PathBuf]) -> bool {
    use std::path::Prefix::{DeviceNS, Disk, Verbatim, VerbatimDisk, VerbatimUNC, UNC};
    if windows::has_device_name(path) {
        return true;
    }
    match windows::prefix(path) {
        Some(Disk(_) | VerbatimDisk(_)) => false,
        Some(UNC(..) | VerbatimUNC(..)) => {
            let share = windows::share(path);
            !roots.iter().any(|root| windows::share(root) == share)
        }
        Some(DeviceNS(_) | Verbatim(_)) => true,
        None => windows::starts_like_a_share_or_nt_path(path),
    }
}

#[cfg(windows)]
mod windows {
    use std::path::{Component, Path, Prefix};

    pub fn prefix(path: &Path) -> Option<Prefix<'_>> {
        match path.components().next() {
            Some(Component::Prefix(prefix)) => Some(prefix.kind()),
            _ => None,
        }
    }

    pub fn has_device_name(path: &Path) -> bool {
        path.components().any(|component| match component {
            Component::Normal(name) => is_device_name(&name.to_string_lossy()),
            _ => false,
        })
    }

    /// Windows ignores the case, an extension, a stream name and trailing spaces after a device
    /// name.
    fn is_device_name(name: &str) -> bool {
        let stem = name.split(['.', ':']).next().unwrap_or_default();
        let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
        matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || is_port_name(&stem)
    }

    fn is_port_name(stem: &str) -> bool {
        ["COM", "LPT"]
            .into_iter()
            .filter_map(|port| stem.strip_prefix(port))
            .any(|number| {
                let mut digits = number.chars();
                matches!(digits.next(), Some('1'..='9' | '¹' | '²' | '³'))
                    && digits.next().is_none()
            })
    }

    /// The server and share of a network path, in lower case because Windows ignores their case.
    pub fn share(path: &Path) -> Option<(String, String)> {
        match prefix(path)? {
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Some((
                server.to_string_lossy().to_lowercase(),
                share.to_string_lossy().to_lowercase(),
            )),
            _ => None,
        }
    }

    /// Matches `\\server` without a share and the `\??\` form, which the standard library parses
    /// as paths on the current drive but Windows does not.
    pub fn starts_like_a_share_or_nt_path(path: &Path) -> bool {
        let separator = |byte: &u8| matches!(byte, b'\\' | b'/');
        match path.as_os_str().as_encoded_bytes() {
            [first, b'?', b'?', ..] => separator(first),
            [first, second, ..] => separator(first) && separator(second),
            _ => false,
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn leaves(path: &str, roots: &[&str]) -> bool {
        let roots: Vec<_> = roots.iter().map(PathBuf::from).collect();
        leaves_roots(Path::new(path), &roots)
    }

    #[test]
    fn local_and_relative_paths_are_left_to_the_resolving_check() {
        for path in [
            r"C:\voices\v.json",
            r"\\?\C:\voices\v.json",
            r"C:v.json",
            r"\voices\v.json",
            r"voices\v.json",
            "v.json",
            "",
        ] {
            assert!(!leaves(path, &[r"\\?\D:\other"]), "{path}");
        }
    }

    #[test]
    fn a_share_is_accepted_only_when_it_holds_a_root() {
        let roots = [r"\\?\C:\voices", r"\\?\UNC\server\Voices\piper"];
        for path in [
            r"\\server\voices\piper\v.json",
            r"\\SERVER\Voices\v.json",
            "//server/voices/v.json",
            r"\\?\UNC\server\voices\v.json",
        ] {
            assert!(!leaves(path, &roots), "{path}");
        }
        for path in [
            r"\\server\other\v.json",
            r"\\server2\voices\v.json",
            r"\\?\UNC\server\other\v.json",
        ] {
            assert!(leaves(path, &roots), "{path}");
        }
        assert!(leaves(r"\\server\voices\v.json", &[]));
    }

    #[test]
    fn devices_and_nt_paths_are_never_accepted() {
        let roots = [r"\\?\UNC\server\voices"];
        for path in [
            r"\\.\UNC\server\voices\v.json",
            r"\\.\pipe\v",
            r"\\?\GLOBALROOT\Device\Mup\server\voices\v.json",
            r"\??\UNC\server\voices\v.json",
            "//?/UNC/server/voices/v.json",
            r"\\server",
        ] {
            assert!(leaves(path, &roots), "{path}");
        }
    }

    #[test]
    fn a_device_name_anywhere_in_the_path_is_never_accepted() {
        for path in [
            r"C:\voices\NUL",
            r"C:\voices\com1",
            r"C:\voices\nul.json",
            r"C:\voices\NUL \v.json",
            r"C:\voices\AUX:x",
            r"C:\voices\LPT².json",
            "CONIN$",
            "COM1",
            r"\\server\voices\NUL",
        ] {
            assert!(leaves(path, &[r"\\?\UNC\server\voices"]), "{path}");
        }
    }

    #[test]
    fn a_name_that_only_starts_like_a_device_is_left_to_the_resolving_check() {
        for name in [
            "console.json",
            "com10.json",
            "com0.json",
            "null.json",
            "v.nul",
        ] {
            assert!(!leaves(&format!(r"C:\voices\{name}"), &[]), "{name}");
        }
    }
}
