use crate::{DengjenError, DengjenResult};
use dengjen_core::ResolveWithinError;
use std::path::{Path, PathBuf};

/// Joins `relative` onto `base_dir`, rejecting values that would leave it.
///
/// Absolute paths, drive prefixes and `..` components are refused, and so is a path that leaves
/// `base_dir` through a symlink or that cannot be inspected. The check holds at the time of the
/// call only.
pub fn resolve_within(base_dir: &Path, field: &str, relative: &str) -> DengjenResult<PathBuf> {
    dengjen_core::resolve_within(base_dir, relative)
        .map_err(|error| DengjenError::InvalidConfiguration(rejection(field, relative, &error)))
}

fn rejection(field: &str, relative: &str, error: &ResolveWithinError) -> String {
    match error {
        ResolveWithinError::Escapes(_) => format!(
            "`{field}` must be a relative path inside the voice directory, also after following symlinks, got `{relative}`"
        ),
        ResolveWithinError::Unresolvable { source, .. } => {
            format!("`{field}` path `{relative}` cannot be resolved in the voice directory: {source}")
        }
        other => format!("`{field}` path `{relative}` was refused: {other}"),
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

    #[cfg(unix)]
    #[test]
    fn an_uninspectable_path_reports_its_cause() {
        let file = std::env::current_exe().unwrap();
        let name = file.file_name().unwrap().to_str().unwrap();
        let relative = format!("{name}/model.onnx");
        let error = resolve_within(file.parent().unwrap(), "model_path", &relative).unwrap_err();
        let prefix =
            format!("`model_path` path `{relative}` cannot be resolved in the voice directory: ");
        assert!(matches!(error, DengjenError::InvalidConfiguration(message)
            if message.starts_with(&prefix) && message.len() > prefix.len()));
    }
}
