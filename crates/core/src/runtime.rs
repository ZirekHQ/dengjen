//! The process-wide ONNX Runtime environment and its one initializer (RULE-167).

use crate::locks::lock_ignoring_poison;
use ort::environment::{Environment, EnvironmentBuilder};
use ort::ep::ExecutionProviderDispatch;
use ort::session::builder::{AutoDevicePolicy, SessionBuilder};
use ort::session::Session;
use std::fmt;
#[cfg(feature = "ort-dylib")]
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

const DEFAULT_ENVIRONMENT_NAME: &str = "dengjen";
const ALREADY_INITIALIZED: &str = "the onnxruntime environment is already initialized";
#[cfg(feature = "ort-dylib")]
const LIBRARY_PATH_VARIABLE: &str = "ORT_DYLIB_PATH";

struct Installed {
    environment: Environment,
    session_providers: Vec<ExecutionProviderDispatch>,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();
static ENVIRONMENT_INIT: Mutex<()> = Mutex::new(());

fn environment_guard() -> MutexGuard<'static, ()> {
    lock_ignoring_poison(&ENVIRONMENT_INIT)
}

/// ONNX Runtime execution providers enabled by the `cuda`, `directml` and
/// `coreml` features, in that priority order.
///
/// Empty when no GPU feature is enabled, which leaves ONNX Runtime on its CPU
/// provider.
pub fn execution_providers() -> Vec<ExecutionProviderDispatch> {
    [
        #[cfg(feature = "cuda")]
        ort::ep::CUDA::default().build(),
        #[cfg(feature = "directml")]
        ort::ep::DirectML::default().build(),
        #[cfg(feature = "coreml")]
        ort::ep::CoreML::default().build(),
    ]
    .into_iter()
    .collect()
}

/// How [`initialize`] builds the process-wide environment.
pub struct RuntimeSetup {
    name: String,
    providers: Vec<ExecutionProviderDispatch>,
    #[cfg(feature = "ort-dylib")]
    library: Option<PathBuf>,
}

impl RuntimeSetup {
    /// A setup with the environment name `name` and [`execution_providers`].
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            providers: execution_providers(),
            #[cfg(feature = "ort-dylib")]
            library: None,
        }
    }

    /// Replaces the execution providers, in priority order. [`session_builder`] registers the
    /// same ones.
    pub fn with_providers(self, providers: Vec<ExecutionProviderDispatch>) -> Self {
        Self { providers, ..self }
    }

    /// Loads ONNX Runtime from the shared library at `path` instead of the default one.
    #[cfg(feature = "ort-dylib")]
    pub fn with_library(self, path: PathBuf) -> Self {
        Self {
            library: Some(path),
            ..self
        }
    }

    #[cfg(feature = "ort-dylib")]
    fn builder(&self) -> Result<EnvironmentBuilder, RuntimeSetupError> {
        let path = self.library.clone().unwrap_or_else(default_library);
        ort::init_from(&path).map_err(|source| RuntimeSetupError::LoadLibrary { path, source })
    }

    #[cfg(not(feature = "ort-dylib"))]
    fn builder(&self) -> Result<EnvironmentBuilder, RuntimeSetupError> {
        Ok(ort::init())
    }

    fn build(self) -> Result<Installed, RuntimeSetupError> {
        let environment = self
            .builder()?
            .with_name(self.name)
            .with_execution_providers(&self.providers)
            .build()
            .map_err(RuntimeSetupError::Build)?;
        Ok(Installed {
            environment,
            session_providers: self.providers,
        })
    }
}

/// The library ONNX Runtime itself would load: `ORT_DYLIB_PATH` when set and not empty,
/// otherwise the platform's `onnxruntime` library name. Loading it through
/// `ort::init_from` reports a missing library as an error instead of a panic.
#[cfg(feature = "ort-dylib")]
fn default_library() -> PathBuf {
    std::env::var_os(LIBRARY_PATH_VARIABLE)
        .filter(|path| !path.is_empty())
        .map_or_else(
            || {
                let (prefix, suffix) = (std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
                PathBuf::from(format!("{prefix}onnxruntime{suffix}"))
            },
            PathBuf::from,
        )
}

/// Why [`initialize`], [`environment`] or [`session_builder`] failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum RuntimeSetupError {
    /// An environment is already in place; it is never replaced.
    AlreadyInitialized,
    /// The ONNX Runtime shared library could not be loaded.
    #[cfg(feature = "ort-dylib")]
    LoadLibrary {
        path: PathBuf,
        source: ort::LoadDynamicError,
    },
    /// ONNX Runtime refused to build the environment.
    Build(ort::Error),
    /// ONNX Runtime refused to create or configure a session builder.
    Session(ort::Error),
}

impl fmt::Display for RuntimeSetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInitialized => f.write_str(ALREADY_INITIALIZED),
            #[cfg(feature = "ort-dylib")]
            Self::LoadLibrary { path, source } => write!(
                f,
                "failed to load onnxruntime from `{}`: {source}",
                path.display()
            ),
            Self::Build(source) => {
                write!(f, "failed to build the onnxruntime environment: {source}")
            }
            Self::Session(source) => {
                write!(
                    f,
                    "failed to set up an onnxruntime session builder: {source}"
                )
            }
        }
    }
}

impl std::error::Error for RuntimeSetupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadyInitialized => None,
            #[cfg(feature = "ort-dylib")]
            Self::LoadLibrary { source, .. } => Some(source),
            Self::Build(source) | Self::Session(source) => Some(source),
        }
    }
}

/// Lets callers that return `ort::Result` propagate a setup failure with `?`.
impl From<RuntimeSetupError> for ort::Error {
    fn from(error: RuntimeSetupError) -> Self {
        match error {
            RuntimeSetupError::Build(source) | RuntimeSetupError::Session(source) => source,
            other => ort::Error::new(other.to_string()),
        }
    }
}

/// Builds the environment that `setup` describes and makes it the process-wide one.
///
/// Building and installing hold one lock, so no other initializer and no lazy
/// [`environment`] call can install an environment in between. Fails with
/// [`RuntimeSetupError::AlreadyInitialized`] when one is already in place, and with the
/// load or build error when ONNX Runtime refuses the setup.
pub fn initialize(setup: RuntimeSetup) -> Result<(), RuntimeSetupError> {
    let _guard = environment_guard();
    if INSTALLED.get().is_some() {
        return Err(RuntimeSetupError::AlreadyInitialized);
    }
    INSTALLED
        .set(setup.build()?)
        .map_err(|_| RuntimeSetupError::AlreadyInitialized)
}

/// The process-wide ONNX Runtime environment, created with
/// [`execution_providers`] on first use unless [`initialize`] or
/// [`install_environment`] ran first. A failed creation is retried on the next call.
pub fn environment() -> Result<&'static Environment, RuntimeSetupError> {
    installed().map(|installed| &installed.environment)
}

fn installed() -> Result<&'static Installed, RuntimeSetupError> {
    if let Some(installed) = INSTALLED.get() {
        return Ok(installed);
    }
    let _guard = environment_guard();
    if let Some(installed) = INSTALLED.get() {
        return Ok(installed);
    }
    let created = RuntimeSetup::new(DEFAULT_ENVIRONMENT_NAME).build()?;
    Ok(INSTALLED.get_or_init(|| created))
}

/// A session builder on the process-wide environment, with the automatic device policy set to
/// prefer the CPU.
///
/// It registers the providers given to [`initialize`], or [`execution_providers`] when the
/// environment came from [`install_environment`] or was created on first use.
pub fn session_builder() -> Result<SessionBuilder, RuntimeSetupError> {
    configured_session_builder(installed()?).map_err(RuntimeSetupError::Session)
}

fn configured_session_builder(installed: &Installed) -> ort::Result<SessionBuilder> {
    let builder = Session::builder(&installed.environment)?
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        .with_execution_providers(&installed.session_providers)?;
    Ok(builder)
}

/// Makes `environment` the process-wide one. Fails when one is already in place.
///
/// Prefer [`initialize`], which builds and installs under one lock.
pub fn install_environment(environment: Environment) -> ort::Result<()> {
    let _guard = environment_guard();
    INSTALLED
        .set(Installed {
            environment,
            session_providers: execution_providers(),
        })
        .map_err(|_| ort::Error::new(ALREADY_INITIALIZED))
}

#[cfg(test)]
mod tests {
    use super::{execution_providers, initialize, installed, RuntimeSetup};

    #[test]
    fn rule167_sessions_register_the_providers_given_to_initialize() {
        let chosen = vec![ort::ep::CPU::default().build(); execution_providers().len() + 1];
        let expected = chosen.len();
        initialize(RuntimeSetup::new("chosen").with_providers(chosen)).unwrap();
        assert_eq!(installed().unwrap().session_providers.len(), expected);
    }
}
