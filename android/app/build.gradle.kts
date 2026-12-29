plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.ksp)
    alias(libs.plugins.room)
}

android {
    namespace = "doppio.android"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "doppio.android"
        minSdk = 35
        targetSdk = 37
        versionCode = 4
        versionName = "0.4"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    // What the server and the web app are tested with too, so all three count text the same way.
    sourceSets.getByName("androidTest").assets.directories.add("../../crates/doppio-ingest/tests/fixtures/bodies")
    // How the tables of earlier versions were, to update from.
    sourceSets.getByName("androidTest").assets.directories.add("schemas")

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

/** Builds the page that shows articles, from `reader` and the web app's own anchor code and styles. */
abstract class ReaderPage @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:InputFiles @get:PathSensitive(PathSensitivity.NAME_ONLY) abstract val licenses: ConfigurableFileCollection
    @get:Internal abstract val vite: RegularFileProperty
    @get:Internal abstract val reader: DirectoryProperty
    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction
    fun build() {
        val command = vite.get().asFile
        check(command.exists()) { "The web app's tools are missing. Run `npm ci` in web/ first." }
        val folder = out.dir("reader").get().asFile
        val from = reader.get().asFile
        exec.exec {
            environment("VITE_CONFIG_NATIVE_IGNORE_WARNING", "true")
            commandLine(command.path, "build", "--config", from.resolve("vite.config.mts").path, "--outDir", folder.path, "--logLevel", "error")
        }
        from.resolve("index.html").copyTo(folder.resolve("index.html"), overwrite = true)
        val notices = out.dir("licenses").get().asFile
        licenses.forEach { it.copyTo(notices.resolve(it.name), overwrite = true) }
    }
}

val readerPage = tasks.register<ReaderPage>("readerPage") {
    val web = rootProject.layout.projectDirectory.dir("../web")
    licenses.from("../../LICENSE", "../../licenses/Literata-OFL.txt", "../../licenses/SchibstedGrotesk-OFL.txt")
    reader = rootProject.layout.projectDirectory.dir("reader")
    vite = web.file("node_modules/.bin/vite")
    sources.from(
        reader,
        web.file("src/reader/anchor.ts"),
        web.file("src/reader/find.ts"),
        web.file("src/reader/quotes.ts"),
        web.file("src/lib/highlight.ts"),
        web.file("src/styles/tokens.css"),
        web.file("src/styles/prose.css"),
        web.file("package-lock.json"),
    )
}

androidComponents.onVariants { it.sources.assets?.addGeneratedSourceDirectory(readerPage, ReaderPage::out) }

// The web app follows the same cases.
for (name in listOf("review", "note")) {
    val cases = rootProject.layout.projectDirectory.file("../web/src/lib/$name-cases.json")
    tasks.withType<Test>().configureEach {
        inputs.file(cases).withPathSensitivity(PathSensitivity.NONE)
        systemProperty("$name.cases", cases.asFile.path)
    }
}

room3 {
    schemaDirectory("$projectDir/schemas")
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.androidx.core)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.viewmodel.navigation3)
    implementation(libs.androidx.lifecycle.process)
    implementation(libs.compose.ui)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.adaptive)
    implementation(libs.adaptive.layout)
    implementation(libs.adaptive.navigation3)
    implementation(libs.navigation3.runtime)
    implementation(libs.navigation3.ui)
    implementation(libs.room.runtime)
    ksp(libs.room.compiler)
    implementation(libs.work.runtime)
    implementation(libs.webkit)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.okhttp)
    implementation(libs.coil.compose)

    testImplementation(libs.junit)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.junit)
    androidTestImplementation(libs.androidx.test.uiautomator)
    androidTestImplementation(libs.compose.ui.test.junit4)
    debugImplementation(libs.compose.ui.test.manifest)
}
