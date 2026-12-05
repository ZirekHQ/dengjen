use super::*;

pub(super) fn init_ort_environment() -> DengjenResult<()> {
    #[cfg(feature = "ort-dylib")]
    let _config_guard = ORT_CONFIG_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    INIT_ORT_ENVIRONMENT
        .get_or_init(commit_ort_environment)
        .clone()
        .map_err(DengjenError::OperationError)
}

fn commit_ort_environment() -> Result<(), String> {
    #[cfg(all(target_os = "android", feature = "nnapi"))]
    let execution_providers = vec![
        ort::ep::NNAPI::default().build(),
        ort::ep::CPU::default().build(),
    ];
    #[cfg(target_os = "ios")]
    let execution_providers = vec![
        ort::ep::CoreML::default().build(),
        ort::ep::CPU::default().build(),
    ];
    #[cfg(not(any(all(target_os = "android", feature = "nnapi"), target_os = "ios")))]
    let execution_providers = vec![ort::ep::CPU::default().build()];

    let environment = ort_environment_builder()?
        .with_name("dengjen")
        .with_execution_providers(execution_providers)
        .build()
        .map_err(|error| error.to_string())?;
    dengjen_tts_core::install_environment(environment).map_err(|error| error.to_string())
}

#[cfg(feature = "ort-dylib")]
fn ort_environment_builder() -> Result<ort::environment::EnvironmentBuilder, String> {
    match ORT_DYLIB_PATH.get() {
        Some(path) => ort::init_from(path).map_err(|error| {
            format!(
                "Failed to load onnxruntime from `{}`: {error}",
                path.display()
            )
        }),
        None => Ok(ort::init()),
    }
}

#[cfg(not(feature = "ort-dylib"))]
fn ort_environment_builder() -> Result<ort::environment::EnvironmentBuilder, String> {
    Ok(ort::init())
}

#[cfg(feature = "ort-dylib")]
pub(super) fn set_ort_dylib_path(path: Option<String>) -> DengjenFFIResult<()> {
    let path = path
        .map(PathBuf::from)
        .ok_or_else(|| DengjenFFIError::null_pointer("path_ptr"))?;
    let _config_guard = ORT_CONFIG_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(current) = ORT_DYLIB_PATH.get() {
        return if *current == path {
            Ok(())
        } else {
            Err(DengjenFFIError::with_code(
                error_codes::OPERATION_ERROR,
                format!(
                    "the onnxruntime path is already set to `{}`",
                    current.display()
                ),
            ))
        };
    }
    if INIT_ORT_ENVIRONMENT.get().is_some() {
        return Err(DengjenFFIError::with_code(
            error_codes::OPERATION_ERROR,
            "onnxruntime is already initialized; set its path before loading a voice",
        ));
    }
    ORT_DYLIB_PATH.set(path).map_err(|_| {
        DengjenFFIError::with_code(
            error_codes::OPERATION_ERROR,
            "the onnxruntime path is already set",
        )
    })
}
