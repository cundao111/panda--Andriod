plugins {
    id("com.android.application") version "8.9.2"
    id("org.jetbrains.kotlin.android") version "2.1.20"
}
android {
    namespace = "io.flowmap.app"
    compileSdk = 35
    defaultConfig {
        applicationId = "io.flowmap.app"
        minSdk = 24
        targetSdk = 35
        versionCode = 2
        versionName = "0.2.0"
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a") }
    }
    buildFeatures { aidl = true }
    packaging { jniLibs { useLegacyPackaging = true } }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    signingConfigs {
        if (System.getenv("FLOWMAP_KEYSTORE") != null) {
            create("upload") {
                storeFile = file(System.getenv("FLOWMAP_KEYSTORE"))
                storePassword = System.getenv("FLOWMAP_STORE_PASS")
                keyAlias = System.getenv("FLOWMAP_KEY_ALIAS")
                keyPassword = System.getenv("FLOWMAP_KEY_PASS")
            }
        }
    }
    buildTypes {
        release { signingConfig = signingConfigs.findByName("upload") }
    }
}
dependencies {
    implementation("com.github.MuntashirAkon:libadb-android:3.1.1")
    implementation("org.conscrypt:conscrypt-android:2.5.3")
    implementation("dev.rikka.shizuku:api:13.1.5")
    implementation("dev.rikka.shizuku:provider:13.1.5")
}
