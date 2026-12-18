import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Release signing lives outside the repository (tools/release/android.ps1 says where). Without it a
// release build is left unsigned and cannot be installed, which is the safe way to fail.
val signing = Properties().apply {
    val path = System.getenv("YOZMA_ANDROID_SIGNING") ?: "D:/DevTools/yozma-data/android/keystore.properties"
    val file = File(path)
    if (file.exists()) file.inputStream().use { load(it) }
}

// The release script passes -PyozmaVersion=0.1.0; versionCode follows it (0.1.0 -> 10000, 1.2.3 -> 1020300), as in tools/release/android.ps1.
val yozmaVersion = (findProperty("yozmaVersion") as String?) ?: "0.0.1"
val yozmaCode = yozmaVersion.split('.').map { it.toInt() }.let { (major, minor, patch) -> major * 1_000_000 + minor * 10_000 + patch * 100 }.coerceAtLeast(1)

android {
    namespace = "app.yozma"
    compileSdk = 35

    defaultConfig {
        applicationId = "app.yozma"
        minSdk = 26
        targetSdk = 35
        versionCode = yozmaCode
        versionName = yozmaVersion
    }

    signingConfigs {
        if (signing.containsKey("storeFile")) {
            create("release") {
                storeFile = file(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            versionNameSuffix = "-sinov"
            // A test build sits beside the copy from the site instead of replacing it: it is signed
            // with another key, so Android would not install it over that copy anyway.
            applicationIdSuffix = ".sinov"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
    }

    // Written by rust.ps1: the Rust core for each ABI and its Kotlin bindings.
    sourceSets["main"].java.srcDir("build/generated/uniffi/kotlin")
    sourceSets["main"].jniLibs.srcDir("build/generated/uniffi/jniLibs")

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

dependencies {
    // UniFFI's Kotlin bindings call the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.17.0@aar")

    // The screens. Yozma draws its own look; Material 3 is there only for its switch.
    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.9.3")
    // Sign-in opens in a Custom Tab: Google refuses web views, and the tab returns to the app.
    implementation("androidx.browser:browser:1.8.0")

    testImplementation("junit:junit:4.13.2")
}
