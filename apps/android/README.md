# Nekoyobu no Android

As telas, em Kotlin. Tudo o mais é o mesmo programa do computador, em Rust: `crates/mobile` é a ponte, e `Native.call` a única porta.

Compila sem o Android Studio, como o fluxo `Android` do GitHub faz. Com o SDK, o NDK, o Gradle, o Rust e o [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk), na pasta do repositório:

```sh
rustup target add aarch64-linux-android
cargo ndk -t arm64-v8a -P 29 -o target/android/jniLibs build --release -p nekoyobu-mobile
gradle -p apps/android assembleRelease
```

Sai em `apps/android/app/build/outputs/apk`, sem assinatura. O Android só atualiza um app assinado com a mesma chave, e a do projeto não fica aqui.
