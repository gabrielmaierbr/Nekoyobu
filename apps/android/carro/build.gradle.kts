// Um carro de mentira, só para as provas: pede ao app a lista que o Android Auto pediria. Não vai para ninguém.
plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.gabrielmaierbr.nekoyobu.prova"
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }
    defaultConfig {
        applicationId = "io.github.gabrielmaierbr.nekoyobu.prova"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "1"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
