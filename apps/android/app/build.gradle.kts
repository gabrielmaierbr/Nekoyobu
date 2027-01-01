plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val root = rootDir.resolve("../..")

/** A mesma versão do computador. */
val release = Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"")
    .find(root.resolve("apps/desktop/Cargo.toml").readText())!!
    .groupValues.drop(1).map(String::toInt)

/** As licenças vão dentro do app, como vão ao lado do programa no computador. */
val licenses = layout.buildDirectory.dir("licenses")
val bringLicenses = tasks.register<Copy>("bringLicenses") {
    from(root.resolve("LICENSE"), root.resolve("THIRD-PARTY-LICENSES.txt"))
    into(licenses)
}
tasks.named("preBuild") { dependsOn(bringLicenses) }

android {
    namespace = "io.github.gabrielmaierbr.nekoyobu"
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }

    defaultConfig {
        applicationId = "io.github.gabrielmaierbr.nekoyobu"
        minSdk = 29
        targetSdk = 36
        versionCode = release[0] * 1_000_000 + release[1] * 1_000 + release[2]
        versionName = release.joinToString(".")
    }

    // Um app para cada tipo de aparelho: o dos celulares, e o do simulado, que é só para as provas.
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    buildFeatures {
        compose = true
    }

    sourceSets["main"].apply {
        // Feito pelo cargo-ndk, antes. A letra é a mesma do computador.
        jniLibs.directories.add(root.resolve("target/android/jniLibs").path)
        assets.directories.add(root.resolve("assets/fonts/figtree").path)
        assets.directories.add(licenses.get().asFile.path)
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.1")
    // A câmera, e quem lê os quadradinhos: nada passa pelo Google.
    implementation("androidx.camera:camera-camera2:1.7.0")
    implementation("androidx.camera:camera-lifecycle:1.7.0")
    implementation("androidx.camera:camera-view:1.7.0")
    implementation("com.google.zxing:core:3.6.0")
    // A chamada no carro, com o Android Auto.
    implementation("androidx.core:core-telecom:1.1.0")
}
