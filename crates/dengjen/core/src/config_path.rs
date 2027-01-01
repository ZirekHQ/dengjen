use crate::{DengjenError, DengjenResult};
use dengjen_core::{ConfinedFolder, ResolveWithinError};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Joins `relative` onto `base_dir`, rejecting values that would leave it.
///
/// Absolute paths, drive prefixes and `..` components are refused, and so is a path that leaves
/// `base_dir` through a symlink or that cannot be inspected. The check holds at the time of the
/// call only.
pub fn resolve_within(base_dir: &Path, field: &str, relative: &str) -> DengjenResult<PathBuf> {
    dengjen_core::resolve_within(base_dir, relative)
        .map_err(|error| rejection(field, relative, error))
}

/// The folder that `relative` names inside `folder`, refused as [`resolve_within`] refuses it.
///
/// Reads through the returned folder repeat the check, also when a folder on the way was replaced.
pub fn subfolder_within(
    folder: &ConfinedFolder,
    field: &str,
    relative: &str,
) -> DengjenResult<ConfinedFolder> {
    resolve_within(&folder.path(), field, relative)?;
    folder
        .subfolder(relative)
        .map_err(|error| rejection(field, relative, ResolveWithinError::Escapes(error)))
}

/// The path of the config file `config_name` directly inside `folder`.
///
/// # Errors
///
/// Returns [`InvalidConfiguration`](DengjenError::InvalidConfiguration) if `config_name` is not a
/// single file name.
pub fn config_path_in(folder: &ConfinedFolder, config_name: &str) -> DengjenResult<PathBuf> {
    if Path::new(config_name).file_name() != Some(OsStr::new(config_name)) {
        return Err(DengjenError::InvalidConfiguration(format!(
            "the config name must be a single file name, got `{config_name}`"
        )));
    }
    Ok(folder.path().join(config_name))
}

fn rejection(field: &str, relative: &str, error: ResolveWithinError) -> DengjenError {
    match error {
        ResolveWithinError::Escapes(_) => DengjenError::InvalidConfiguration(format!(
            "`{field}` must be a relative path inside the voice directory, also after following symlinks, got `{relative}`"
        )),
        ResolveWithinError::Unresolvable { source, .. } => {
            DengjenError::InvalidConfiguration(format!(
                "`{field}` path `{relative}` cannot be resolved in the voice directory"
            ))
            .with_source(source)
        }
        other => {
            DengjenError::InvalidConfiguration(format!("`{field}` path `{relative}` was refused"))
                .with_source(other)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_relative_paths_resolve_under_the_base_directory() {
        let resolved = resolve_within(Path::new("/voices/a"), "model_path", "onnx/model.onnx");
        assert_eq!(resolved.unwrap(), Path::new("/voices/a/onnx/model.onnx"));
    }

    #[test]
    fn current_directory_components_are_allowed() {
        assert!(resolve_within(Path::new("/v"), "model_path", "./model.onnx").is_ok());
    }

    #[test]
    fn parent_directory_components_are_rejected() {
        for value in ["../model.onnx", "a/../../model.onnx", ".."] {
            let result = resolve_within(Path::new("/v"), "model_path", value);
            assert!(
                matches!(result, Err(DengjenError::InvalidConfiguration(_))),
                "{value}"
            );
        }
    }

    #[test]
    fn absolute_and_empty_paths_are_rejected() {
        for value in ["/etc/passwd", ""] {
            let result = resolve_within(Path::new("/v"), "model_path", value);
            assert!(
                matches!(result, Err(DengjenError::InvalidConfiguration(_))),
                "{value}"
            );
        }
    }

    #[test]
    fn an_escaping_path_names_the_field_and_the_symlink_rule() {
        let error = resolve_within(Path::new("/v"), "model_path", "../m.onnx").unwrap_err();
        assert!(
            matches!(error, DengjenError::InvalidConfiguration(message) if message
            == "`model_path` must be a relative path inside the voice directory, also after following symlinks, got `../m.onnx`")
        );
    }

    #[test]
    fn a_subfolder_is_refused_like_a_path() {
        let voice = ConfinedFolder::new("/v");
        for value in ["../g2pw", "/g2pw", ""] {
            let expected = resolve_within(Path::new("/v"), "model_dir", value).unwrap_err();
            let error = subfolder_within(&voice, "model_dir", value).unwrap_err();
            assert_eq!(error.message(), expected.message(), "{value}");
        }
        let folder = subfolder_within(&voice, "model_dir", "g2pw").unwrap();
        assert_eq!(folder.path(), Path::new("/v").join("g2pw"));
    }

    #[test]
    fn a_config_name_is_one_file_name() {
        let voice = ConfinedFolder::new("/v");
        let path = config_path_in(&voice, "voice.onnx.json").unwrap();
        assert_eq!(path, Path::new("/v").join("voice.onnx.json"));
        for name in [
            "a/voice.json",
            "a/",
            "./voice.json",
            "/voice.json",
            "..",
            ".",
        ] {
            let error = config_path_in(&voice, name).unwrap_err();
            assert_eq!(
                error.message(),
                format!("the config name must be a single file name, got `{name}`")
            );
        }
        assert!(config_path_in(&voice, "").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn an_uninspectable_path_keeps_its_cause_out_of_the_message() {
        let file = std::env::current_exe().unwrap();
        let name = file.file_name().unwrap().to_str().unwrap();
        let relative = format!("{name}/model.onnx");
        let error = resolve_within(file.parent().unwrap(), "model_path", &relative).unwrap_err();
        assert!(matches!(
            error.kind(),
            DengjenError::InvalidConfiguration(_)
        ));
        assert_eq!(
            error.message(),
            format!("`model_path` path `{relative}` cannot be resolved in the voice directory")
        );
        let cause = std::error::Error::source(&error).expect("a cause");
        let cause = cause
            .downcast_ref::<std::io::Error>()
            .expect("an io::Error");
        assert_eq!(cause.kind(), std::io::ErrorKind::NotADirectory);
    }
}
