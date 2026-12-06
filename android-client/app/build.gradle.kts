val hasGoogleServicesJson = rootProject.file("app/google-services.json").exists()

plugins {
    alias(libs.plugins.android.application)
}

if (hasGoogleServicesJson) {
    apply(plugin = "com.google.gms.google-services")
    apply(plugin = "com.google.firebase.crashlytics")
}

fun getPropertyOrEnv(propertyName: String, envName: String = propertyName): String? {
    return if (project.hasProperty(propertyName)) {
        project.property(propertyName) as String
    } else {
        System.getenv(envName)
    }
}

fun firstSet(vararg names: String): String? {
    for (name in names) {
        val value = getPropertyOrEnv(name)?.takeIf { it.isNotBlank() }
        if (value != null) {
            return value
        }
    }
    return null
}

android {
    signingConfigs {
        create("release") {
            // NETBIRD_UPLOAD_* stays first so the vendored release workflow is unchanged.
            val storeFilePath = firstSet("NETBIRD_UPLOAD_STORE_FILE", "ANDROID_KEYSTORE_FILE")
            val storePassword = firstSet("NETBIRD_UPLOAD_STORE_PASSWORD", "ANDROID_KEYSTORE_PASSWORD")
            val keyAlias = firstSet("NETBIRD_UPLOAD_KEY_ALIAS", "ANDROID_KEY_ALIAS")
            val keyPassword = firstSet("NETBIRD_UPLOAD_KEY_PASSWORD", "ANDROID_KEY_PASSWORD")

            if (storeFilePath != null) {
                if (storePassword == null || keyAlias == null || keyPassword == null) {
                    error("Release keystore is set but the store password, key alias, or key password is missing")
                }
                this.storeFile = file(storeFilePath)
                this.storePassword = storePassword
                this.keyAlias = keyAlias
                this.keyPassword = keyPassword
            }
        }
    }

    namespace = "io.netbird.client"
    compileSdk = rootProject.extra["compileSdkVersion"] as Int

    defaultConfig {
        applicationId = getPropertyOrEnv("NETBIRD_APPLICATION_ID")?.takeIf { it.isNotBlank() } ?: "io.netbird.client"
        minSdk = rootProject.extra["minSdkVersion"] as Int
        targetSdk = rootProject.extra["targetSdkVersion"] as Int
        versionCode = rootProject.extra["appVersionCode"] as Int
        versionName = rootProject.extra["appVersionName"] as String

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        testInstrumentationRunnerArguments["timeout_msec"] = "3600000"
    }

    buildTypes {
        getByName("release") {
            signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    buildFeatures {
        viewBinding = true
    }
}

dependencies {
    implementation(project(":tool"))
    implementation(project(":gomobile"))
    implementation(libs.appcompat)
    implementation(libs.material)
    implementation(libs.constraintlayout)
    implementation(libs.lifecycle.livedata.ktx)
    implementation(libs.lifecycle.viewmodel.ktx)
    implementation(libs.navigation.fragment)
    implementation(libs.navigation.ui)
    testImplementation(libs.junit)
    androidTestImplementation(libs.ext.junit)
    androidTestImplementation(libs.espresso.core)
    androidTestImplementation(libs.uiautomator)
    androidTestImplementation(libs.test.rules)
    implementation(libs.browser)  // Added for CustomTabsIntent
    implementation(libs.zxing)

    if (hasGoogleServicesJson) {
        implementation(platform(libs.firebase.bom))
        implementation(libs.firebase.crashlytics)
        implementation(libs.firebase.analytics)
    }
}
