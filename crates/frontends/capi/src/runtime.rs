//! The process-wide ONNX Runtime environment: set up once, on the first voice load, and a
//! failure is permanent.

use crate::errors::FfiError;
use dengjen_core::{RuntimeSetup, RuntimeSetupError};
use std::sync::OnceLock;

static OUTCOME: OnceLock<Result<(), String>> = OnceLock::new();

/// Sets the environment up on the first call; every call returns the first call's outcome.
pub(crate) fn initialize() -> Result<(), FfiError> {
    let _config = library::lock_config();
    OUTCOME
        .get_or_init(|| dengjen_core::initialize(setup()).map_err(|error| describe(&error)))
        .clone()
        .map_err(FfiError::Operation)
}

fn setup() -> RuntimeSetup {
    library::apply(RuntimeSetup::new("dengjen").with_providers(providers()))
}

#[cfg(all(target_os = "android", feature = "nnapi"))]
fn providers() -> Vec<ort::ep::ExecutionProviderDispatch> {
    vec![
        ort::ep::NNAPI::default().build(),
        ort::ep::CPU::default().build(),
    ]
}

#[cfg(target_os = "ios")]
fn providers() -> Vec<ort::ep::ExecutionProviderDispatch> {
    vec![
        ort::ep::CoreML::default().build(),
        ort::ep::CPU::default().build(),
    ]
}

#[cfg(not(any(all(target_os = "android", feature = "nnapi"), target_os = "ios")))]
fn providers() -> Vec<ort::ep::ExecutionProviderDispatch> {
    let mut providers = dengjen_core::execution_providers();
    providers.push(ort::ep::CPU::default().build());
    providers
}

fn describe(error: &RuntimeSetupError) -> String {
    match error {
        #[cfg(feature = "ort-dylib")]
        RuntimeSetupError::LoadLibrary { path, source } => format!(
            "Failed to load onnxruntime from `{}`: {source}",
            path.display()
        ),
        RuntimeSetupError::Build(source) => source.to_string(),
        other => other.to_string(),
    }
}

/// Which ONNX Runtime library to load, for builds with the `ort-dylib` feature.
#[cfg(feature = "ort-dylib")]
mod library {
    use super::OUTCOME;
    use crate::errors::FfiError;
    use dengjen_core::{lock_ignoring_poison, RuntimeSetup};
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard, OnceLock};

    static PATH: OnceLock<PathBuf> = OnceLock::new();

    /// Serializes setting the path against initialization, so a reported success always means
    /// the path was in place before onnxruntime was loaded.
    static CONFIG: Mutex<()> = Mutex::new(());

    pub(super) fn lock_config() -> Option<MutexGuard<'static, ()>> {
        Some(lock_ignoring_poison(&CONFIG))
    }

    pub(super) fn apply(setup: RuntimeSetup) -> RuntimeSetup {
        match PATH.get() {
            Some(path) => setup.with_library(path.clone()),
            None => setup,
        }
    }

    /// Sets the library to load. Setting the same path again succeeds; any other change, or a
    /// first setting after initialization, fails.
    pub(crate) fn set_path(path: &str) -> Result<(), FfiError> {
        let path = PathBuf::from(path);
        let _config = lock_ignoring_poison(&CONFIG);
        if let Some(current) = PATH.get() {
            return if *current == path {
                Ok(())
            } else {
                Err(FfiError::Operation(format!(
                    "the onnxruntime path is already set to `{}`",
                    current.display()
                )))
            };
        }
        if OUTCOME.get().is_some() {
            return Err(FfiError::Operation(
                "onnxruntime is already initialized; set its path before loading a voice"
                    .to_string(),
            ));
        }
        PATH.set(path)
            .map_err(|_| FfiError::Operation("the onnxruntime path is already set".to_string()))
    }
}

#[cfg(not(feature = "ort-dylib"))]
mod library {
    use dengjen_core::RuntimeSetup;

    pub(super) fn lock_config() -> Option<()> {
        None
    }

    pub(super) fn apply(setup: RuntimeSetup) -> RuntimeSetup {
        setup
    }
}

#[cfg(feature = "ort-dylib")]
pub(crate) use library::set_path as set_library_path;

#[cfg(all(
    test,
    not(any(all(target_os = "android", feature = "nnapi"), target_os = "ios"))
))]
mod tests {
    #[test]
    fn desktop_registers_the_feature_selected_providers_and_the_cpu() {
        let feature_selected = dengjen_core::execution_providers().len();

        assert_eq!(super::providers().len(), feature_selected + 1);
    }
}
