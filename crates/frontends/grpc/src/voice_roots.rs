//! Optional confinement of `LoadVoice` to configured directories, and cheap checks on the config
//! file. With roots configured, a local client cannot make the server read arbitrary files as
//! voice configs.

use std::path::{Path, PathBuf};

pub(crate) const VOICE_ROOTS_VAR: &str = "DENGJEN_GRPC_VOICE_ROOTS";

/// Largest voice config `LoadVoice` reads.
pub(crate) const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Directories voice configs may be loaded from. No roots configured means any path is allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct VoiceRoots(Option<Vec<PathBuf>>);

impl VoiceRoots {
    /// Reads a platform path list from [`VOICE_ROOTS_VAR`]. Unset or blank leaves loading open;
    /// an entry that is not an existing directory is an error, so a typo cannot silently open it.
    pub(crate) fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let Some(raw) = lookup(VOICE_ROOTS_VAR).filter(|value| !value.trim().is_empty()) else {
            return Ok(Self(None));
        };
        let roots = std::env::split_paths(&raw)
            .filter(|root| !root.as_os_str().is_empty())
            .map(|root| {
                root.canonicalize()
                    .ok()
                    .filter(|canonical| canonical.is_dir())
                    .ok_or_else(|| {
                        format!(
                            "{VOICE_ROOTS_VAR} entry `{}` is not an existing directory",
                            root.display()
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if roots.is_empty() {
            return Err(format!("{VOICE_ROOTS_VAR} lists no directory"));
        }
        Ok(Self(Some(roots)))
    }

    /// Reads a variable so that a value that is not valid Unicode is kept, with replacement
    /// characters, instead of reading as unset; `from_lookup` then refuses the entry it names.
    pub(crate) fn env_lookup(name: &str) -> Option<String> {
        std::env::var_os(name).map(text_of)
    }

    pub(crate) fn describe(&self) -> String {
        match &self.0 {
            None => "any path".to_owned(),
            Some(roots) => roots
                .iter()
                .map(|root| root.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    fn contains(&self, canonical: &Path) -> bool {
        self.0
            .as_ref()
            .is_none_or(|roots| roots.iter().any(|root| canonical.starts_with(root)))
    }
}

/// Resolves `path` and checks that it is a regular file inside the roots and within the size cap.
/// The error text is for the server log only and must not reach the client.
pub(crate) fn vetted_config(path: &Path, roots: &VoiceRoots) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|source| format!("cannot resolve the path: {source}"))?;
    if !roots.contains(&canonical) {
        return Err(format!("outside the directories in {VOICE_ROOTS_VAR}"));
    }
    let metadata = std::fs::metadata(&canonical)
        .map_err(|source| format!("cannot read its metadata: {source}"))?;
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    if metadata.len() > MAX_CONFIG_BYTES {
        return Err(format!(
            "{} bytes exceeds the {MAX_CONFIG_BYTES} byte limit",
            metadata.len()
        ));
    }
    Ok(canonical)
}

fn text_of(value: std::ffi::OsString) -> String {
    value.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[cfg(unix)]
    #[test]
    fn a_roots_value_that_is_not_unicode_is_refused_not_read_as_unset() {
        use std::os::unix::ffi::OsStringExt;
        let value = std::ffi::OsString::from_vec(b"/voices/caf\xe9".to_vec());

        let outcome = VoiceRoots::from_lookup(|_| Some(text_of(value.clone())));

        assert!(outcome
            .unwrap_err()
            .contains("is not an existing directory"));
    }

    fn roots_of(dirs: &[&Path]) -> VoiceRoots {
        let joined = std::env::join_paths(dirs).unwrap();
        VoiceRoots::from_lookup(|_| joined.to_str().map(str::to_owned)).unwrap()
    }

    fn config_in(dir: &Path, name: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, "{}").unwrap();
        path
    }

    #[test]
    fn unset_or_blank_leaves_loading_open() {
        let dir = tempfile::tempdir().unwrap();
        let config = config_in(dir.path(), "voice.json");
        for value in [None, Some(""), Some("  ")] {
            let roots = VoiceRoots::from_lookup(|_| value.map(str::to_owned)).unwrap();
            assert_eq!(roots, VoiceRoots::default());
            assert!(vetted_config(&config, &roots).is_ok());
        }
    }

    #[test]
    fn a_config_inside_a_root_is_allowed_and_one_outside_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (voices, other) = (dir.path().join("voices"), dir.path().join("other"));
        let inside = config_in(&voices.join("ku"), "voice.json");
        let outside = config_in(&other, "voice.json");
        let roots = roots_of(&[&voices]);

        assert!(vetted_config(&inside, &roots).is_ok());
        assert!(vetted_config(&outside, &roots)
            .unwrap_err()
            .contains(VOICE_ROOTS_VAR));
    }

    #[test]
    fn a_sibling_directory_sharing_the_root_name_prefix_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (voices, evil) = (dir.path().join("voices"), dir.path().join("voices-evil"));
        fs::create_dir_all(&voices).unwrap();
        let config = config_in(&evil, "voice.json");

        assert!(vetted_config(&config, &roots_of(&[&voices])).is_err());
    }

    #[test]
    fn dot_dot_segments_cannot_leave_a_root() {
        let dir = tempfile::tempdir().unwrap();
        let (voices, other) = (dir.path().join("voices"), dir.path().join("other"));
        fs::create_dir_all(&voices).unwrap();
        config_in(&other, "voice.json");
        let sneaky = voices.join("..").join("other").join("voice.json");

        assert!(vetted_config(&sneaky, &roots_of(&[&voices])).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_a_root_cannot_point_outside_it() {
        let dir = tempfile::tempdir().unwrap();
        let (voices, other) = (dir.path().join("voices"), dir.path().join("other"));
        fs::create_dir_all(&voices).unwrap();
        let target = config_in(&other, "voice.json");
        let link = voices.join("voice.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(vetted_config(&link, &roots_of(&[&voices])).is_err());
    }

    #[test]
    fn any_of_several_roots_allows_a_config() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir_all(&first).unwrap();
        let config = config_in(&second, "voice.json");

        assert!(vetted_config(&config, &roots_of(&[&first, &second])).is_ok());
    }

    #[test]
    fn a_root_that_is_not_a_directory_fails_instead_of_opening_loading() {
        let dir = tempfile::tempdir().unwrap();
        let file = config_in(dir.path(), "file.json");
        let missing = dir.path().join("missing");
        for bad in [file, missing] {
            let error = VoiceRoots::from_lookup(|_| bad.to_str().map(str::to_owned)).unwrap_err();
            assert!(error.contains(VOICE_ROOTS_VAR), "{error}");
        }
        let only_separators = std::env::join_paths(["", ""]).unwrap();
        let error =
            VoiceRoots::from_lookup(|_| only_separators.to_str().map(str::to_owned)).unwrap_err();
        assert!(error.contains("no directory"), "{error}");
    }

    #[test]
    fn a_directory_is_not_a_config_file() {
        let dir = tempfile::tempdir().unwrap();

        let error = vetted_config(dir.path(), &VoiceRoots::default()).unwrap_err();

        assert!(error.contains("regular file"), "{error}");
    }

    #[test]
    fn a_config_over_the_size_cap_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.json");
        fs::write(&path, vec![b' '; MAX_CONFIG_BYTES as usize + 1]).unwrap();
        let exactly_at_cap = dir.path().join("cap.json");
        fs::write(&exactly_at_cap, vec![b' '; MAX_CONFIG_BYTES as usize]).unwrap();

        let error = vetted_config(&path, &VoiceRoots::default()).unwrap_err();

        assert!(error.contains("byte limit"), "{error}");
        assert!(vetted_config(&exactly_at_cap, &VoiceRoots::default()).is_ok());
    }

    #[test]
    fn a_missing_path_is_refused() {
        let error = vetted_config(Path::new("/does/not/exist.json"), &VoiceRoots::default());

        assert!(error.is_err());
    }
}
