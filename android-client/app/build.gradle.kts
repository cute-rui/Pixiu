// The Android plugin adds a `java` extension, which shadows the java package.
import java.util.concurrent.TimeUnit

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

fun pixiuGitRoot(start: File): File? {
    var dir: File? = start
    while (dir != null) {
        if (File(dir, ".git").exists()) {
            return dir
        }
        dir = dir.parentFile
    }
    return null
}

fun pixiuGit(root: File, vararg args: String): String? {
    return try {
        val command = mutableListOf("git", "-C", root.absolutePath, *args)
        val process = ProcessBuilder(command)
            .redirectError(ProcessBuilder.Redirect.DISCARD)
            .start()
        val text = process.inputStream.bufferedReader().use { it.readText() }.trim()
        val finished = process.waitFor(5, TimeUnit.SECONDS)
        if (!finished) {
            process.destroyForcibly()
            null
        } else if (process.exitValue() == 0 && text.isNotEmpty()) {
            text
        } else {
            null
        }
    } catch (e: Exception) {
        null
    }
}

val pixiuGitRootDir = pixiuGitRoot(rootProject.projectDir)
val pixiuGitSha = (pixiuGitRootDir?.let { pixiuGit(it, "rev-parse", "HEAD") }
    ?: System.getenv("GITHUB_SHA"))
    ?.trim()
    ?.lowercase()
    ?.takeIf { it.matches(Regex("^[0-9a-f]{7,40}$")) }
    ?: ""
val pixiuGitCommitUnix = pixiuGitRootDir?.let {
    pixiuGit(it, "show", "-s", "--format=%ct", "HEAD")
}?.toLongOrNull() ?: 0L

android {
    signingConfigs {
        create("release") {
            // ABI splits have shipped with only a v2 signature. Installers that
            // look for a JAR certificate then report that the package has none.
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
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
        // Desktop bundle id is io.github.cute-rui.pixiu. Android rejects '-' in a
        // package name (FrameworkParsingPackageUtils.validateName), so the
        // installable id keeps those segments and replaces the hyphen.
        applicationId = getPropertyOrEnv("NETBIRD_APPLICATION_ID")?.takeIf { it.isNotBlank() }
            ?: "io.github.cute_rui.pixiu"
        minSdk = rootProject.extra["minSdkVersion"] as Int
        targetSdk = rootProject.extra["targetSdkVersion"] as Int
        versionCode = rootProject.extra["appVersionCode"] as Int
        versionName = rootProject.extra["appVersionName"] as String
        buildConfigField("String", "PIXIU_GIT_SHA", "\"$pixiuGitSha\"")
        buildConfigField("long", "PIXIU_GIT_COMMIT_UNIX", "${pixiuGitCommitUnix}L")

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        testInstrumentationRunnerArguments["timeout_msec"] = "3600000"
    }

    // assembleRelease (what CI runs) emits one APK per ABI and no universal APK.
    // gomobile's default targets are these four, and NDK r23 already builds them.
    // abiFilters are left unset: they override splits and collapse back to one APK.
    // Debug is unchanged so assembleDebug still writes app-debug.apk.
    val splitReleaseApks = gradle.startParameter.taskNames.any { it.contains("Release") }
    splits {
        abi {
            isEnable = splitReleaseApks
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64", "x86")
            isUniversalApk = false
        }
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
        buildConfig = true
    }

    // Store the native library compressed in the APK. targetSdk 36 otherwise
    // ships it uncompressed and 16 KB aligned, which makes the download about
    // as large as the .so. Compressed libraries are extracted on install and
    // are not subject to the 16 KB page check.
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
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
