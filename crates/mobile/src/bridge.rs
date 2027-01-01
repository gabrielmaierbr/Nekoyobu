//! As portas entre o Kotlin e o Rust: um texto vai e outro volta. As imagens, grandes demais para um texto, têm as
//! delas.
#![allow(unsafe_code)] // O nome da função é o que o Android procura, e o lugar na tela vem dele.

use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::sys::{jboolean, jlong};
use ndk::native_window::NativeWindow;
use nekoyobu_network::{Feed, PeerId};

use crate::paint::Window;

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

/// `Native.surface`: onde desenhar a tela ou a câmera de alguém.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_gabrielmaierbr_nekoyobu_Native_surface<'local>(
    env: EnvUnowned<'local>,
    _: JClass<'local>,
    person: jlong,
    is_camera: jboolean,
    surface: JObject<'local>,
    on: jboolean,
) {
    // SAFETY: os dois acabam de vir do Android, nesta mesma chamada.
    let window =
        unsafe { NativeWindow::from_surface(env.as_raw().cast(), surface.as_raw().cast()) };
    let Some((window, person)) = window.zip(u32::try_from(person).ok()) else { return };
    let feed = if is_camera { Feed::Camera } else { Feed::Screen };
    crate::SCREENS.set_window((feed, PeerId(person)), Window(window), on);
}

/// `Native.frame`: um quadro da minha câmera.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_gabrielmaierbr_nekoyobu_Native_frame<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    data: JByteArray<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        crate::SCREENS.send(&env.convert_byte_array(&data)?);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

/// `Native.rest`: espera algo chegar pela rede, até tantos milésimos. Não segura o app enquanto isso.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_gabrielmaierbr_nekoyobu_Native_rest<'local>(
    _: EnvUnowned<'local>,
    _: JClass<'local>,
    limit: jlong,
) -> jboolean {
    let limit = std::time::Duration::from_millis(u64::try_from(limit).unwrap_or(0));
    nekoyobu_clock::await_stir(limit)
}

/// `Native.news`: onde está a descrição da versão mais nova.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_gabrielmaierbr_nekoyobu_Native_news<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<_> { env.new_string(crate::renewal::news()) })
        .resolve::<ThrowRuntimeExAndDefault>()
}
