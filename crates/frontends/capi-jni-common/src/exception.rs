use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JString, JThrowable, JValue};
use jni::strings::JNIString;
use jni::{jni_sig, jni_str, Env, EnvUnowned};

use crate::guard::{guarded, jni_failure, Failure};

pub fn throw(env: &mut Env, failure: &Failure) {
    if env.exception_check() {
        return;
    }
    let built = env.new_string(&failure.message).and_then(|msg| {
        env.new_object(
            jni_str!("io/github/zirekhq/dengjen/android/DengjenException"),
            jni_sig!("(ILjava/lang/String;)V"),
            &[JValue::Int(failure.code), JValue::Object(&msg)],
        )
    });
    match built.and_then(|obj| env.cast_local::<JThrowable>(obj)) {
        Ok(throwable) => {
            let _ = env.throw(throwable);
        }
        Err(_) => {
            // Drops the constructor's exception: JNI forbids `FindClass` while one is pending.
            env.exception_clear();
            let _ = env.throw_new(
                jni_str!("java/lang/RuntimeException"),
                JNIString::from(failure.message.as_str()),
            );
        }
    }
}

pub fn run<T: Default>(
    unowned: &mut EnvUnowned,
    f: impl FnOnce(&mut Env) -> Result<T, Failure>,
) -> T {
    unowned
        .with_env(|env| -> jni::errors::Result<T> {
            Ok(match guarded(|| f(env)) {
                Ok(value) => value,
                Err(failure) => {
                    throw(env, &failure);
                    T::default()
                }
            })
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

pub fn java_string(env: &mut Env, s: &JString) -> Result<String, Failure> {
    s.try_to_string(env).map_err(jni_failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jni::{InitArgsBuilder, JavaVM};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const THROWING_DENGJEN_EXCEPTION: &str = r#"
        package io.github.zirekhq.dengjen.android;
        public final class DengjenException extends RuntimeException {
            public DengjenException(int code, String message) {
                throw new IllegalStateException("constructor failed");
            }
        }
    "#;

    fn javac() -> PathBuf {
        std::env::var_os("JAVA_HOME").map_or_else(
            || PathBuf::from("javac"),
            |home| Path::new(&home).join("bin").join("javac"),
        )
    }

    fn jdk_available() -> bool {
        match Command::new(javac()).arg("-version").status() {
            Ok(status) if status.success() => true,
            outcome => {
                let configured = std::env::var_os("JAVA_HOME").is_some();
                assert!(!configured, "javac is unusable: {outcome:?}");
                false
            }
        }
    }

    fn compile_stub(dir: &Path) {
        let source = dir.join("DengjenException.java");
        std::fs::write(&source, THROWING_DENGJEN_EXCEPTION).unwrap();
        let status = Command::new(javac())
            .arg("-d")
            .arg(dir)
            .arg(source)
            .status()
            .unwrap();
        assert!(status.success(), "javac failed: {status}");
    }

    fn start_jvm(classpath: &Path) -> JavaVM {
        let option = format!("-Djava.class.path={}", classpath.display());
        let args = InitArgsBuilder::new().option(option).build().unwrap();
        JavaVM::new(args).unwrap()
    }

    fn take_exception_text(env: &mut Env) -> jni::errors::Result<String> {
        let pending = env.exception_occurred().expect("no pending exception");
        env.exception_clear();
        let text = env
            .call_method(
                &pending,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(text)?.try_to_string(env)
    }

    fn thrown_text(classpath: &Path, failure: &Failure) -> String {
        start_jvm(classpath)
            .attach_current_thread(|env| {
                throw(env, failure);
                take_exception_text(env)
            })
            .unwrap()
    }

    #[test]
    fn throws_runtime_exception_when_dengjen_exception_constructor_throws() {
        if !jdk_available() {
            println!("skipping: no JDK");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        compile_stub(dir.path());
        let failure = Failure {
            code: 23,
            message: "voice failed".into(),
        };
        let thrown = thrown_text(dir.path(), &failure);
        assert_eq!(thrown, "java.lang.RuntimeException: voice failed");
    }
}
