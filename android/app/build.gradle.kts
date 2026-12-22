plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

android {
    namespace = "com.qzyrium.vpn"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.qzyrium.vpn"
        minSdk = 24
        targetSdk = 35
        versionCode = 8
        versionName = "0.4.2"

        vectorDrawables {
            useSupportLibrary = true
        }
    }

    val requestedAbis = (findProperty("targetAbis") as? String)
        ?.split(",")
        ?.map { it.trim() }
        ?.filter { it.isNotEmpty() }
        ?.takeIf { it.isNotEmpty() }
        ?: listOf("arm64-v8a", "armeabi-v7a", "x86_64")

    splits {
        abi {
            isEnable = true
            reset()
            include(*requestedAbis.toTypedArray())
            isUniversalApk = requestedAbis.size > 1
        }
    }

    signingConfigs {
        create("release") {
            enableV2Signing = true
            enableV3Signing = true
            val keystorePath = System.getenv("ANDROID_KEYSTORE_PATH")
            if (!keystorePath.isNullOrBlank() && file(keystorePath).exists()) {
                storeFile = file(keystorePath)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            val keystorePath = System.getenv("ANDROID_KEYSTORE_PATH")
            val keystorePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            val keyAliasEnv = System.getenv("ANDROID_KEY_ALIAS")
            val keyPasswordEnv = System.getenv("ANDROID_KEY_PASSWORD")
            val hasReleaseKey = !keystorePath.isNullOrBlank() &&
                file(keystorePath).exists() &&
                !keystorePassword.isNullOrBlank() &&
                !keyAliasEnv.isNullOrBlank() &&
                !keyPasswordEnv.isNullOrBlank()
            val isCi = System.getenv("CI").equals("true", ignoreCase = true)
            if (hasReleaseKey) {
                signingConfig = signingConfigs.getByName("release")
            } else if (isCi) {
                val requestedRelease = gradle.startParameter.taskNames.any {
                    it.contains("release", ignoreCase = true)
                }
                if (requestedRelease) {
                    throw org.gradle.api.GradleException(
                        "Release build in CI requires valid ANDROID_KEYSTORE_PATH and signing credentials. " +
                            "Refusing to fall back to debug signing.",
                    )
                }
                signingConfig = null
            } else {
                logger.warn(
                    "WARNING: ANDROID_KEYSTORE_PATH or signing credentials missing/invalid; " +
                        "falling back to debug signing for local release build.",
                )
                signingConfig = signingConfigs.getByName("debug")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            applicationIdSuffix = ".debug"
            isDebuggable = true
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }

    packaging {
        // Required on Android 10+ so libmihomo.so is extracted with exec bit into nativeLibraryDir.
        jniLibs {
            useLegacyPackaging = true
        }
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(composeBom)

    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")

    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")

    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")

    // Pure open-source CameraX + ZXing QR scanner (zero Google Play Services required)
    implementation("androidx.camera:camera-camera2:1.4.1")
    implementation("androidx.camera:camera-lifecycle:1.4.1")
    implementation("androidx.camera:camera-view:1.4.1")
    implementation("com.google.zxing:core:3.5.3")

    debugImplementation("androidx.compose.ui:ui-tooling")
    testImplementation("junit:junit:4.13.2")
}

tasks.configureEach {
    val isReleasePackagingTask = name.contains("Release", ignoreCase = true) && (
        name.startsWith("assemble") ||
            name.startsWith("bundle") ||
            name.startsWith("package")
        )
    if (isReleasePackagingTask) {
        doFirst {
            val isCi = System.getenv("CI").equals("true", ignoreCase = true)
            val keystorePath = System.getenv("ANDROID_KEYSTORE_PATH")
            val hasReleaseKey = !keystorePath.isNullOrBlank() &&
                file(keystorePath).exists() &&
                !System.getenv("ANDROID_KEYSTORE_PASSWORD").isNullOrBlank() &&
                !System.getenv("ANDROID_KEY_ALIAS").isNullOrBlank() &&
                !System.getenv("ANDROID_KEY_PASSWORD").isNullOrBlank()
            if (isCi && !hasReleaseKey) {
                throw org.gradle.api.GradleException(
                    "Release build in CI requires valid ANDROID_KEYSTORE_PATH and signing credentials. " +
                        "Refusing to produce unsigned or debug-signed release artifacts.",
                )
            }
        }
    }
}
