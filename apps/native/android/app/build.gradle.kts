plugins {
    id("com.android.application")
}

// Local release builds can be signed with UwUMail's key. CI builds unsigned and signs in a separate
// step (android.yml), so the key is never around while third-party build code runs.
val keystorePath: String? = System.getenv("UWUMAIL_ANDROID_KEYSTORE")

// The Google Play build (Rust side without `self-update`): no updater, so no installing of
// packages either. docs/play-store.md.
val playBuild = System.getenv("UWUMAIL_ANDROID_PLAY") == "1"

android {
    // The current AndroidX libraries want API 37 to compile against; behaviour follows targetSdk.
    compileSdk = 37
    namespace = "app.uwumail"
    defaultConfig {
        // The same id as the Tauri app, so the native app replaces it as an update.
        applicationId = "app.uwumail"
        minSdk = 29
        targetSdk = 36
        // From the version alone (scripts/play.mjs version-code, docs/play-store.md).
        versionCode = (System.getenv("UWUMAIL_ANDROID_VERSION_CODE") ?: "1").toInt()
        versionName = System.getenv("UWUMAIL_ANDROID_VERSION_NAME") ?: "0.0.0"
        buildConfigField("boolean", "SELF_UPDATE", (!playBuild).toString())
        manifestPlaceholders["usesCleartextTraffic"] = "false"
    }
    if (playBuild) {
        sourceSets.getByName("release").manifest.srcFile("src/play/AndroidManifest.xml")
    }
    signingConfigs {
        if (keystorePath != null) {
            create("release") {
                storeFile = file(keystorePath)
                storePassword = System.getenv("UWUMAIL_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("UWUMAIL_ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("UWUMAIL_ANDROID_KEY_PASSWORD")
                storeType = "pkcs12"
            }
        }
    }
    buildTypes {
        getByName("debug") {
            // Next to an installed UwUMail instead of over it.
            applicationIdSuffix = ".dev"
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
        }
        getByName("release") {
            isMinifyEnabled = true
            if (keystorePath != null) signingConfig = signingConfigs.getByName("release")
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    packaging {
        // The library is stripped by scripts/android.sh already.
        jniLibs.keepDebugSymbols.add("**/*.so")
        // NativeActivity loads the library from the APK's folder on disk.
        jniLibs.useLegacyPackaging = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        buildConfig = true
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.16.0")
    // UnifiedPush: registration with the distributor, Web Push keys and decryption (RFC 8291).
    // The same version as the Tauri app's.
    implementation("org.unifiedpush.android:connector:3.0.10")
    // Text in mail pictures (PictureText.kt), from Google Play services; off without them.
    implementation("com.google.android.gms:play-services-mlkit-text-recognition:19.0.1")
}

// The connector brings Tink for Java with the full Protobuf; Tink's Android build of the same
// version is made for R8.
configurations.configureEach {
    val tink = "com.google.crypto.tink:tink-android:1.17.0"
    resolutionStrategy {
        force(tink)
        dependencySubstitution {
            substitute(module("com.google.crypto.tink:tink")).using(module(tink))
        }
    }
}
