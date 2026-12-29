//! The process-wide ONNX Runtime environment and its one initializer (RULE-167).

use crate::locks::lock_ignoring_poison;
use ort::environment::{Environment, EnvironmentBuilder};
use ort::ep::ExecutionProviderDispatch;
use ort::session::builder::{AutoDevicePolicy, SessionBuilder};
use ort::session::Session;
use std::fmt;
#[cfg(feature = "ort-dylib")]
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

const DEFAULT_ENVIRONMENT_NAME: &str = "dengjen";
const ALREADY_INITIALIZED: &str = "the onnxruntime environment is already initialized";
#[cfg(feature = "ort-dylib")]
const LIBRARY_PATH_VARIABLE: &str = "ORT_DYLIB_PATH";

struct Installed {
    environment: Environment,
    session_providers: Vec<ExecutionProviderDispatch>,
    environment_has_session_providers: bool,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();
static ENVIRONMENT_INIT: Mutex<()> = Mutex::new(());
#[cfg(feature = "ort-dylib")]
static LOADED_LIBRARY: OnceLock<PathBuf> = OnceLock::new();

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
    ///
    /// A process loads one library. [`initialize`] refuses a `path` that names another file than
    /// the one an earlier setup loaded. It cannot detect a library loaded by calling `ort`
    /// directly or by converting a [`RuntimeSetupError`] to an [`ort::Error`].
    #[cfg(feature = "ort-dylib")]
    pub fn with_library(self, path: PathBuf) -> Self {
        Self {
            library: Some(path),
            ..self
        }
    }

    #[cfg(feature = "ort-dylib")]
    fn builder(&self) -> Result<EnvironmentBuilder, RuntimeSetupError> {
        let loaded = LOADED_LIBRARY.get().map(PathBuf::as_path);
        let path = library_to_load(self.library.as_deref(), loaded)?;
        match ort::init_from(&path) {
            Ok(builder) => {
                record_library(&LOADED_LIBRARY, &path);
                Ok(builder)
            }
            Err(source) => Err(RuntimeSetupError::LoadLibrary { path, source }),
        }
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
            environment_has_session_providers: true,
        })
    }
}

#[cfg(feature = "ort-dylib")]
fn record_library(loaded: &OnceLock<PathBuf>, path: &Path) {
    loaded.get_or_init(|| library_file(path));
}

#[cfg(feature = "ort-dylib")]
fn library_to_load(
    requested: Option<&Path>,
    loaded: Option<&Path>,
) -> Result<PathBuf, RuntimeSetupError> {
    match (requested, loaded) {
        (Some(requested), Some(loaded)) if !same_library(requested, loaded) => {
            Err(RuntimeSetupError::LibraryAlreadyLoaded {
                loaded: loaded.to_path_buf(),
                requested: requested.to_path_buf(),
            })
        }
        (_, Some(path)) | (Some(path), None) => Ok(path.to_path_buf()),
        (None, None) => Ok(default_library()),
    }
}

#[cfg(feature = "ort-dylib")]
fn same_library(one: &Path, other: &Path) -> bool {
    library_file(one) == library_file(other)
}

/// The file that `path` names now, with links and relative parts resolved when it exists. A bare
/// name that is not beside the executable stays as it is, because the system loader searches
/// for it.
#[cfg(feature = "ort-dylib")]
fn library_file(path: &Path) -> PathBuf {
    let path = located(path);
    let bare = path.parent() == Some(Path::new(""));
    let resolved = (!bare).then(|| std::fs::canonicalize(&path).ok());
    resolved.flatten().unwrap_or(path)
}

/// Where `ort` looks for `path`: a relative one beside the executable when it exists there.
/// Otherwise `path` stays as it is.
#[cfg(feature = "ort-dylib")]
fn located(path: &Path) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|executable| Some(executable.parent()?.join(path)))
        .filter(|beside| beside.exists())
        .unwrap_or_else(|| path.to_path_buf())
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
    /// An earlier setup loaded another shared library, which stays loaded for the process.
    #[cfg(feature = "ort-dylib")]
    LibraryAlreadyLoaded { loaded: PathBuf, requested: PathBuf },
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
            #[cfg(feature = "ort-dylib")]
            Self::LibraryAlreadyLoaded { loaded, requested } => write!(
                f,
                "cannot load onnxruntime from `{}`: the process already loaded it from `{}`",
                requested.display(),
                loaded.display()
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
            #[cfg(feature = "ort-dylib")]
            Self::LibraryAlreadyLoaded { .. } => None,
            Self::Build(source) | Self::Session(source) => Some(source),
        }
    }
}

/// Lets callers that return `ort::Result` propagate a setup failure with `?`.
///
/// # Panics
///
/// With `ort-dylib`, converting a variant other than `Build` and `Session` needs a loaded ONNX
/// Runtime library, because `ort` uses it to create an [`ort::Error`]. When none is loaded, the
/// conversion loads the default one, and panics when that fails. The process keeps that library:
/// a later `initialize` with another one succeeds without loading it. `initialize` can return
/// `LoadLibrary` with no library loaded, so handle that variant before converting.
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
/// [`RuntimeSetupError::AlreadyInitialized`] when one is already in place, with
/// `LibraryAlreadyLoaded` when `setup` names another library than the loaded one, and with the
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
/// prefer the CPU. The session's own idle threads sleep instead of spinning. When an environment
/// given to [`install_environment`] has a global thread pool, sessions use that pool and its spin
/// setting instead.
///
/// It registers the providers given to [`initialize`], or [`execution_providers`] when the
/// environment came from [`install_environment`] or was created on first use.
pub fn session_builder() -> Result<SessionBuilder, RuntimeSetupError> {
    configured_session_builder(installed()?).map_err(RuntimeSetupError::Session)
}

fn configured_session_builder(installed: &Installed) -> ort::Result<SessionBuilder> {
    let builder = Session::builder(&installed.environment)?
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        .with_execution_providers(&installed.session_providers)?
        .with_intra_op_spinning(false)?
        .with_inter_op_spinning(false)?;
    if installed.environment_has_session_providers {
        return Ok(builder.with_no_environment_execution_providers()?);
    }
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
            environment_has_session_providers: false,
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

    #[cfg(feature = "ort-dylib")]
    mod library {
        use crate::runtime::{default_library, library_to_load, record_library, RuntimeSetupError};
        use std::path::Path;
        use std::sync::OnceLock;

        #[test]
        fn rule167_a_second_library_is_refused() {
            let (loaded, requested) = (Path::new("/a/ort.so"), Path::new("/b/ort.so"));
            let error = library_to_load(Some(requested), Some(loaded)).unwrap_err();
            assert!(matches!(
                &error,
                RuntimeSetupError::LibraryAlreadyLoaded { loaded: l, requested: r }
                    if l == loaded && r == requested
            ));
            assert_eq!(
                error.to_string(),
                "cannot load onnxruntime from `/b/ort.so`: the process already loaded it from `/a/ort.so`"
            );
        }

        #[test]
        fn rule167_the_loaded_library_is_kept_when_none_is_requested() {
            let loaded = Path::new("/a/ort.so");
            assert_eq!(library_to_load(None, Some(loaded)).unwrap(), loaded);
            assert_eq!(library_to_load(Some(loaded), Some(loaded)).unwrap(), loaded);
        }

        #[test]
        fn rule167_another_name_for_the_loaded_library_is_accepted() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("ort.so"), b"").unwrap();
            std::fs::create_dir(dir.path().join("sub")).unwrap();
            let loaded = dir.path().join("ort.so");
            let alias = dir.path().join("sub").join("..").join("ort.so");
            assert_eq!(
                library_to_load(Some(&alias), Some(&loaded)).unwrap(),
                loaded
            );
        }

        #[test]
        fn rule167_a_relative_name_is_not_looked_up_in_the_current_directory() {
            let in_current_dir = std::env::current_dir().unwrap().join("Cargo.toml");
            assert!(in_current_dir.is_file());
            let result = library_to_load(Some(&in_current_dir), Some(Path::new("Cargo.toml")));
            assert!(matches!(
                result,
                Err(RuntimeSetupError::LibraryAlreadyLoaded { .. })
            ));
        }

        #[test]
        fn rule167_a_relative_path_with_a_directory_is_looked_up_in_the_current_directory() {
            let in_current_dir = std::env::current_dir().unwrap().join("Cargo.toml");
            let loaded = Path::new("./Cargo.toml");
            assert_eq!(
                library_to_load(Some(&in_current_dir), Some(loaded)).unwrap(),
                loaded
            );
        }

        #[cfg(unix)]
        #[test]
        fn rule167_the_loaded_library_is_the_file_a_link_named_at_load_time() {
            use std::os::unix::fs::symlink;
            let dir = tempfile::tempdir().unwrap();
            let [old, new, link] = ["old.so", "new.so", "ort.so"].map(|name| dir.path().join(name));
            std::fs::write(&old, b"").unwrap();
            std::fs::write(&new, b"").unwrap();
            symlink(&old, &link).unwrap();
            let recorded = OnceLock::new();
            record_library(&recorded, &link);
            let loaded = recorded.get().unwrap();
            std::fs::remove_file(&link).unwrap();
            symlink(&new, &link).unwrap();
            assert_eq!(library_to_load(Some(&old), Some(loaded)).unwrap(), *loaded);
            for requested in [&new, &link] {
                assert!(matches!(
                    library_to_load(Some(requested), Some(loaded)),
                    Err(RuntimeSetupError::LibraryAlreadyLoaded { .. })
                ));
            }
        }

        #[test]
        fn rule167_a_relative_name_is_looked_up_beside_the_executable() {
            let executable = std::env::current_exe().unwrap();
            let name = Path::new(executable.file_name().unwrap());
            assert_eq!(
                library_to_load(Some(&executable), Some(name)).unwrap(),
                name
            );
        }

        #[test]
        fn rule167_the_first_load_takes_the_requested_or_the_default_library() {
            let requested = Path::new("/b/ort.so");
            assert_eq!(library_to_load(Some(requested), None).unwrap(), requested);
            assert_eq!(library_to_load(None, None).unwrap(), default_library());
        }
    }
}
