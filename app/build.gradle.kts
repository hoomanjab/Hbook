plugins { id("com.android.application"); id("org.jetbrains.kotlin.android") }

android {
    namespace = "com.hooman.hbook"
    compileSdk = 35
    defaultConfig {
        applicationId = "com.hooman.hbook"
        minSdk = 26
        targetSdk = 35
        versionCode = 2
        versionName = "0.2.0"
    }
}


dependencies { implementation("androidx.core:core-ktx:1.15.0") }
