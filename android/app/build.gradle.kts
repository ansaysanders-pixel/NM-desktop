import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val targetAbis: List<String> = (findProperty("nmAbis") as? String)
    ?.split(',')
    ?.map { it.trim() }
    ?.filter { it.isNotEmpty() }
    ?.takeIf { it.isNotEmpty() }
    ?: listOf("arm64-v8a")

val releaseStorePath = (findProperty("nmReleaseStore") as? String)?.takeIf { it.isNotBlank() }
val releaseStoreFile = releaseStorePath?.let { File(it) }?.takeIf { it.isFile }

android {
    namespace = "com.nmdesktop.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.nmdesktop.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 5
        versionName = "1.1.2"
        ndk {
            abiFilters += targetAbis
        }
    }

    signingConfigs {
        if (releaseStoreFile != null) {
            create("release") {
                storeFile = releaseStoreFile
                storePassword = (findProperty("nmReleasePass") as? String) ?: "nmdesktop2026"
                keyAlias = (findProperty("nmReleaseAlias") as? String) ?: "nmdesktop"
                keyPassword = (findProperty("nmReleasePass") as? String) ?: "nmdesktop2026"
                enableV1Signing = true
                enableV2Signing = true
                enableV3Signing = true
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            isShrinkResources = false
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
        debug {
            isMinifyEnabled = false
        }
    }

    sourceSets.getByName("main").jniLibs.srcDir(layout.buildDirectory.dir("generated/nm/jniLibs"))
    buildFeatures { compose = true }
    lint {
        checkReleaseBuilds = false
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

val verifyNativeCore by tasks.registering {
    doLast {
        for (abi in targetAbis) {
            check(layout.buildDirectory.file("generated/nm/jniLibs/$abi/libnm_core_net_probe.so").get().asFile.isFile) {
                "Missing native library for $abi. Build the Android Rust core first via android/build.ps1."
            }
        }
    }
}
tasks.named("preBuild").configure { dependsOn(verifyNativeCore) }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.activity:activity-compose:1.10.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("org.rustls:rustls-platform-verifier:0.2.0")
}
