plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.hooman.hbook"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.hooman.hbook"
        minSdk = 26
        targetSdk = 35
        versionCode = 4
        versionName = "1.1.0"

        // JNI library configuration
        ndk {
            abiFilters.addAll(listOf("arm64-v8a", "armeabi-v7a", "x86", "x86_64"))
        }
    }

    // JNI libraries are picked up from the default `src/main/jniLibs` directory.
    // Packaging options for native libraries
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    val releaseKeystorePath = System.getenv("HBOOK_KEYSTORE_FILE")
    signingConfigs {
        if (releaseKeystorePath != null && releaseKeystorePath.isNotBlank() && file(releaseKeystorePath).exists()) {
            create("release") {
                storeFile = file(releaseKeystorePath)
                storePassword = System.getenv("HBOOK_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("HBOOK_KEY_ALIAS") ?: "hbook"
                keyPassword = System.getenv("HBOOK_KEY_PASSWORD") ?: System.getenv("HBOOK_KEYSTORE_PASSWORD")
                storeType = "PKCS12"
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfigs.findByName("release")?.let { signingConfig = it }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
}