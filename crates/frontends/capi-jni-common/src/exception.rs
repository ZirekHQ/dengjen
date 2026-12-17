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
    use std::io::ErrorKind;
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

    fn compile_stub(dir: &Path) -> bool {
        let source = dir.join("DengjenException.java");
        std::fs::write(&source, THROWING_DENGJEN_EXCEPTION).unwrap();
        match Command::new(javac())
            .arg("-d")
            .arg(dir)
            .arg(source)
            .status()
        {
            Ok(status) => {
                assert!(status.success(), "javac failed: {status}");
                true
            }
            Err(e)
                if e.kind() == ErrorKind::NotFound && std::env::var_os("JAVA_HOME").is_none() =>
            {
                false
            }
            Err(e) => panic!("cannot run javac: {e}"),
        }
    }

    #[test]
    fn throws_runtime_exception_when_dengjen_exception_constructor_throws() {
        let dir = std::env::temp_dir().join(format!("dengjen-jni-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        if !compile_stub(&dir) {
            println!("skipping: no JDK");
            return;
        }
        let classpath = format!("-Djava.class.path={}", dir.display());
        let args = InitArgsBuilder::new().option(classpath).build().unwrap();
        let vm = JavaVM::new(args).unwrap();
        let failure = Failure {
            code: 23,
            message: "voice failed".into(),
        };
        let thrown = vm
            .attach_current_thread(|env| -> jni::errors::Result<String> {
                throw(env, &failure);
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
            })
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(thrown, "java.lang.RuntimeException: voice failed");
    }
}
