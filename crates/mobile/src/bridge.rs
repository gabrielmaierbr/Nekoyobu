//! A única porta entre o Kotlin e o Rust: um texto vai e outro volta.
#![allow(unsafe_code)] // O nome da função é o que o Android procura.

use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JString};

/// `Native.call`, em `apps/android`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_gabrielmaierbr_nekoyobu_Native_call<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    words: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let words = words.try_to_string(env)?;
        env.new_string(crate::call(&words))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
